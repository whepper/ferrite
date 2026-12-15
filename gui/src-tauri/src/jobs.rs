//! Background conversion job, structured events, and cooperative
//! file-boundary cancellation.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;

use aac_convert::batch::{execute_plan_with_options_events_cancel, CANCELED_CATEGORY};
use aac_convert::progress::ProgressEvent;
use aac_convert::{convert_file_with_options, ConvertOptions};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::model::ResolvedGuiSettings;
use crate::planner::{PlanEntry, PlanResponse, PlanStatus, SourceKind};

/// Event name used for every job update sent to the webview.
pub const JOB_EVENT: &str = "job-event";

/// Active conversion registered by the Tauri backend.
#[derive(Debug)]
pub struct ActiveJob {
    pub id: String,
    pub cancel: Arc<AtomicBool>,
}

/// Process-wide job slot: the POC runs one conversion at a time so settings
/// and output roots never race between overlapping jobs.
#[derive(Debug, Default)]
pub struct JobRegistry {
    pub active: Mutex<Option<ActiveJob>>,
    pub next_id: Mutex<u64>,
}

impl JobRegistry {
    pub fn next_job_id(&self) -> String {
        let mut next = self.next_id.lock().unwrap_or_else(|err| err.into_inner());
        *next += 1;
        format!("job-{next}")
    }

    /// Request cancellation if `job_id` is the active job. Returns whether a
    /// matching active job was found.
    pub fn cancel(&self, job_id: &str) -> bool {
        let guard = self.active.lock().unwrap_or_else(|err| err.into_inner());
        match guard.as_ref() {
            Some(job) if job.id == job_id => {
                job.cancel.store(true, Ordering::SeqCst);
                true
            }
            _ => false,
        }
    }

    pub(crate) fn release(&self, job_id: &str) {
        let mut guard = self.active.lock().unwrap_or_else(|err| err.into_inner());
        if guard.as_ref().is_some_and(|job| job.id == job_id) {
            guard.take();
        }
    }
}

/// Progress phases shown in the action bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Preparing,
    Encoding,
}

/// Terminal state of one queue row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FileResultStatus {
    Converted,
    Skipped,
    Failed,
    Canceled,
}

/// Terminal state of a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Completed,
    Canceled,
    Failed,
}

/// Log severity. The frontend applies the user's log-detail setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Info,
    Detail,
    Error,
}

/// Structured job updates emitted on [`JOB_EVENT`].
#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum JobEvent {
    Stage {
        job_id: String,
        stage: Stage,
        message: String,
        completed: Option<usize>,
        total: Option<usize>,
    },
    FileStarted {
        job_id: String,
        entry_id: String,
    },
    FileFinished {
        job_id: String,
        entry_id: String,
        status: FileResultStatus,
        message: Option<String>,
        output_bytes: Option<u64>,
    },
    Finished {
        job_id: String,
        status: JobStatus,
        converted: usize,
        skipped: usize,
        failed: usize,
        canceled: usize,
        output_paths: Vec<String>,
        duration_ms: u64,
        error: Option<String>,
    },
    Log {
        job_id: String,
        level: LogLevel,
        message: String,
    },
}

struct ActiveGuard<'a> {
    registry: &'a JobRegistry,
    job_id: &'a str,
}

impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) {
        self.registry.release(self.job_id);
    }
}

fn emit(app: &AppHandle, event: &JobEvent) {
    let _ = app.emit(JOB_EVENT, event);
}

fn log(app: &AppHandle, job_id: &str, level: LogLevel, message: impl Into<String>) {
    emit(
        app,
        &JobEvent::Log {
            job_id: job_id.to_string(),
            level,
            message: message.into(),
        },
    );
}

fn stage(
    app: &AppHandle,
    job_id: &str,
    stage: Stage,
    message: impl Into<String>,
    completed: Option<usize>,
    total: Option<usize>,
) {
    emit(
        app,
        &JobEvent::Stage {
            job_id: job_id.to_string(),
            stage,
            message: message.into(),
            completed,
            total,
        },
    );
}

fn file_started(app: &AppHandle, job_id: &str, entry_id: &str) {
    emit(
        app,
        &JobEvent::FileStarted {
            job_id: job_id.to_string(),
            entry_id: entry_id.to_string(),
        },
    );
}

fn file_finished(
    app: &AppHandle,
    job_id: &str,
    entry_id: &str,
    status: FileResultStatus,
    message: Option<String>,
    output_bytes: Option<u64>,
) {
    emit(
        app,
        &JobEvent::FileFinished {
            job_id: job_id.to_string(),
            entry_id: entry_id.to_string(),
            status,
            message,
            output_bytes,
        },
    );
}

fn display(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}

fn emit_warnings(app: &AppHandle, job_id: &str, warnings: &[String]) {
    for warning in warnings {
        log(app, job_id, LogLevel::Info, format!("Warning: {warning}"));
    }
}

/// Last-resort terminal event if the job thread panics. Without this the UI
/// would stay in its running state forever because no `Finished` event would
/// ever arrive.
pub(crate) fn emit_unexpected_failure(app: &AppHandle, job_id: &str) {
    let message = "The conversion worker stopped unexpectedly.";
    log(app, job_id, LogLevel::Error, message);
    emit(
        app,
        &JobEvent::Finished {
            job_id: job_id.to_string(),
            status: JobStatus::Failed,
            converted: 0,
            skipped: 0,
            failed: 0,
            canceled: 0,
            output_paths: Vec::new(),
            duration_ms: 0,
            error: Some(message.to_string()),
        },
    );
}

/// Result of one standalone file converted by the GUI worker pool.
#[derive(Debug)]
struct FileSuccess {
    output_bytes: u64,
    encoded_frames: u64,
    warnings: Vec<String>,
}

/// Events delivered on the calling thread by [`convert_file_entries`].
#[derive(Debug)]
enum FileBatchEvent {
    Started {
        index: usize,
    },
    Finished {
        index: usize,
        result: Result<FileSuccess, String>,
    },
}

/// Convert a run of standalone queued files on at most `jobs` worker threads.
///
/// Events are emitted on the calling thread in completion order. The caller
/// owns all UI/counter state, matching the batch executor's renderer-agnostic
/// contract. Cancellation is checked before each file starts; files already
/// converting finish normally and unstarted files produce no event (the job
/// summary reports them as canceled).
fn convert_file_entries<F>(
    entries: &[&PlanEntry],
    options: ConvertOptions,
    jobs: usize,
    cancel: &AtomicBool,
    mut on_event: F,
) where
    F: FnMut(FileBatchEvent),
{
    if entries.is_empty() || cancel.load(Ordering::Relaxed) {
        return;
    }
    let workers = jobs.max(1).min(entries.len());
    let next = AtomicUsize::new(0);
    let (sender, receiver) = mpsc::channel::<FileBatchEvent>();
    std::thread::scope(|scope| {
        for worker in 0..workers {
            let sender = sender.clone();
            let next = &next;
            let spawn = std::thread::Builder::new()
                .name(format!("ferrite-file-{worker}"))
                .spawn_scoped(scope, move || loop {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let index = next.fetch_add(1, Ordering::AcqRel);
                    if index >= entries.len() {
                        break;
                    }
                    let entry = entries[index];
                    if sender.send(FileBatchEvent::Started { index }).is_err() {
                        break;
                    }
                    let result = convert_file_with_options(&entry.input, &entry.output, &options)
                        .map(|(summary, diagnostics, _covers)| FileSuccess {
                            output_bytes: summary.output_bytes,
                            encoded_frames: summary.encoded_frames,
                            warnings: diagnostics.warnings,
                        })
                        .map_err(|err| err.to_string());
                    if sender
                        .send(FileBatchEvent::Finished { index, result })
                        .is_err()
                    {
                        break;
                    }
                });
            // If the OS refuses a worker thread, the remaining workers (or the
            // final missing-result guard in run_job) still complete the job.
            let _ = spawn;
        }
        drop(sender);
        for event in receiver {
            on_event(event);
        }
    });
}

/// Run one planned job synchronously on its worker thread. Emits every state
/// transition through [`JOB_EVENT`] and always releases the registry slot when
/// it returns.
pub fn run_job(
    app: &AppHandle,
    registry: &JobRegistry,
    job_id: &str,
    plan: &PlanResponse,
    resolved: &ResolvedGuiSettings,
    cancel: &AtomicBool,
) {
    let _guard = ActiveGuard { registry, job_id };
    let started = Instant::now();
    let total = plan.entries.len();
    let mut converted = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    let mut terminal: HashSet<String> = HashSet::new();
    let mut output_paths: Vec<String> = Vec::new();
    let mut fatal_error: Option<String> = None;

    let lookup: HashMap<(usize, String), &PlanEntry> = plan
        .entries
        .iter()
        .filter(|entry| entry.status != PlanStatus::Blocked)
        .map(|entry| ((entry.source_index, entry.relative_input.clone()), entry))
        .collect();

    log(
        app,
        job_id,
        LogLevel::Info,
        format!("Starting conversion of {total} queued file(s)"),
    );

    let mut source_index = 0usize;
    'sources: while source_index < plan.sources.len() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let source = &plan.sources[source_index];
        if source.error.is_some() {
            source_index += 1;
            continue;
        }
        match source.kind {
            SourceKind::File => {
                // Consecutive standalone files share one bounded worker pool.
                // Folder sources keep using the converter's own batch pool.
                let run_start = source_index;
                while source_index < plan.sources.len()
                    && plan.sources[source_index].kind == SourceKind::File
                    && plan.sources[source_index].error.is_none()
                {
                    source_index += 1;
                }
                let mut skipped_entries: Vec<&PlanEntry> = Vec::new();
                let mut planned_entries: Vec<&PlanEntry> = Vec::new();
                for index in run_start..source_index {
                    if let Some(entry) = plan
                        .entries
                        .iter()
                        .find(|entry| entry.source_index == index)
                    {
                        match entry.status {
                            PlanStatus::Skipped => skipped_entries.push(entry),
                            PlanStatus::Planned => planned_entries.push(entry),
                            PlanStatus::Blocked => {}
                        }
                    }
                }
                for entry in skipped_entries {
                    file_finished(
                        app,
                        job_id,
                        &entry.id,
                        FileResultStatus::Skipped,
                        Some("Already exists — skipped.".to_string()),
                        None,
                    );
                    terminal.insert(entry.id.clone());
                    skipped += 1;
                }
                if planned_entries.is_empty() {
                    continue;
                }
                let options = resolved.convert_options();
                let stage_message = if planned_entries.len() == 1 {
                    format!("Encoding {}", planned_entries[0].name)
                } else {
                    "Encoding files".to_string()
                };
                stage(
                    app,
                    job_id,
                    Stage::Encoding,
                    stage_message,
                    None,
                    Some(planned_entries.len()),
                );
                convert_file_entries(&planned_entries, options, resolved.jobs, cancel, |event| {
                    match event {
                        FileBatchEvent::Started { index } => {
                            let entry = planned_entries[index];
                            file_started(app, job_id, &entry.id);
                        }
                        FileBatchEvent::Finished { index, result } => {
                            let entry = planned_entries[index];
                            match result {
                                Ok(success) => {
                                    file_finished(
                                        app,
                                        job_id,
                                        &entry.id,
                                        FileResultStatus::Converted,
                                        None,
                                        Some(success.output_bytes),
                                    );
                                    terminal.insert(entry.id.clone());
                                    converted += 1;
                                    output_paths.push(display(&entry.output));
                                    emit_warnings(app, job_id, &success.warnings);
                                    log(
                                        app,
                                        job_id,
                                        LogLevel::Detail,
                                        format!(
                                            "Converted {} → {} ({} bytes, {} frames)",
                                            display(&entry.input),
                                            display(&entry.output),
                                            success.output_bytes,
                                            success.encoded_frames
                                        ),
                                    );
                                }
                                Err(message) => {
                                    file_finished(
                                        app,
                                        job_id,
                                        &entry.id,
                                        FileResultStatus::Failed,
                                        Some(message.clone()),
                                        None,
                                    );
                                    terminal.insert(entry.id.clone());
                                    failed += 1;
                                    log(
                                        app,
                                        job_id,
                                        LogLevel::Error,
                                        format!("Failed {}: {message}", entry.name),
                                    );
                                }
                            }
                        }
                    }
                });
                continue;
            }
            SourceKind::Folder => {
                let Some(batch_plan) = plan.batch_plans.get(source_index).and_then(Option::as_ref)
                else {
                    continue;
                };
                let options = resolved.batch_options();
                let format = resolved.format;
                let result = execute_plan_with_options_events_cancel(
                    batch_plan,
                    format,
                    &options,
                    || cancel.load(Ordering::Relaxed),
                    |event| match event {
                        ProgressEvent::BatchStarted { files, albums } => {
                            log(
                                app,
                                job_id,
                                LogLevel::Detail,
                                format!(
                                    "Batch {}: {files} file(s) across {albums} album(s)",
                                    source.name
                                ),
                            );
                        }
                        ProgressEvent::PreparationStarted { files, albums, .. } => {
                            stage(
                                app,
                                job_id,
                                Stage::Preparing,
                                "Selecting album artwork",
                                Some(0),
                                Some(albums.max(1)),
                            );
                            log(
                                app,
                                job_id,
                                LogLevel::Detail,
                                format!("Preparing {files} file(s) across {albums} album(s)"),
                            );
                        }
                        ProgressEvent::ArtworkStarted {
                            album,
                            albums,
                            directory,
                        } => {
                            stage(
                                app,
                                job_id,
                                Stage::Preparing,
                                "Selecting album artwork",
                                Some(album.saturating_sub(1)),
                                Some(albums),
                            );
                            log(
                                app,
                                job_id,
                                LogLevel::Detail,
                                format!("Artwork: album {album}/{albums} {}", display(&directory)),
                            );
                        }
                        ProgressEvent::ArtworkFinished {
                            album,
                            albums,
                            completed_albums,
                            ..
                        } => {
                            stage(
                                app,
                                job_id,
                                Stage::Preparing,
                                "Selecting album artwork",
                                Some(completed_albums),
                                Some(albums.max(album)),
                            );
                        }
                        ProgressEvent::LoudnessFinished {
                            completed, total, ..
                        } => {
                            stage(
                                app,
                                job_id,
                                Stage::Preparing,
                                "Analyzing loudness",
                                Some(completed),
                                Some(total),
                            );
                        }
                        ProgressEvent::PreparationFinished {
                            failed: prep_failed,
                            skipped: prep_skipped,
                            ..
                        } => {
                            log(
                                app,
                                job_id,
                                LogLevel::Detail,
                                format!(
                                    "Preparation finished ({prep_failed} failed, {prep_skipped} skipped)"
                                ),
                            );
                        }
                        ProgressEvent::EncodingStarted {
                            total: encoding_total,
                        } => {
                            stage(
                                app,
                                job_id,
                                Stage::Encoding,
                                "Encoding files",
                                None,
                                Some(encoding_total),
                            );
                        }
                        ProgressEvent::FileStarted(item) => {
                            let key = (
                                source_index,
                                item.relative_input.to_string_lossy().into_owned(),
                            );
                            match lookup.get(&key) {
                                Some(entry) => file_started(app, job_id, &entry.id),
                                None => log(
                                    app,
                                    job_id,
                                    LogLevel::Detail,
                                    format!("Encoding {}", item.relative_input.to_string_lossy()),
                                ),
                            }
                        }
                        ProgressEvent::FileConverted { item, tags } => {
                            let key = (
                                source_index,
                                item.relative_input.to_string_lossy().into_owned(),
                            );
                            if let Some(entry) = lookup.get(&key) {
                                file_finished(
                                    app,
                                    job_id,
                                    &entry.id,
                                    FileResultStatus::Converted,
                                    None,
                                    None,
                                );
                                if terminal.insert(entry.id.clone()) {
                                    converted += 1;
                                    output_paths.push(display(&entry.output));
                                }
                                emit_warnings(app, job_id, &tags.warnings);
                                log(
                                    app,
                                    job_id,
                                    LogLevel::Detail,
                                    format!(
                                        "Converted {} → {}",
                                        display(&entry.input),
                                        display(&entry.output)
                                    ),
                                );
                            }
                        }
                        ProgressEvent::FileSkipped(item) => {
                            let key = (
                                source_index,
                                item.relative_input.to_string_lossy().into_owned(),
                            );
                            if let Some(entry) = lookup.get(&key) {
                                file_finished(
                                    app,
                                    job_id,
                                    &entry.id,
                                    FileResultStatus::Skipped,
                                    Some("Already exists — skipped.".to_string()),
                                    None,
                                );
                                if terminal.insert(entry.id.clone()) {
                                    skipped += 1;
                                }
                            }
                        }
                        ProgressEvent::FileFailed {
                            item,
                            category,
                            message,
                        } => {
                            let key = (
                                source_index,
                                item.relative_input.to_string_lossy().into_owned(),
                            );
                            if let Some(entry) = lookup.get(&key) {
                                if category == CANCELED_CATEGORY {
                                    file_finished(
                                        app,
                                        job_id,
                                        &entry.id,
                                        FileResultStatus::Canceled,
                                        None,
                                        None,
                                    );
                                    terminal.insert(entry.id.clone());
                                } else {
                                    file_finished(
                                        app,
                                        job_id,
                                        &entry.id,
                                        FileResultStatus::Failed,
                                        Some(message.clone()),
                                        None,
                                    );
                                    if terminal.insert(entry.id.clone()) {
                                        failed += 1;
                                    }
                                    log(
                                        app,
                                        job_id,
                                        LogLevel::Error,
                                        format!("Failed {}: {message}", entry.name),
                                    );
                                }
                            }
                        }
                        ProgressEvent::FilePlanned(_) => {}
                        _ => {}
                    },
                );
                match result {
                    Ok(execution) => {
                        log(
                            app,
                            job_id,
                            LogLevel::Detail,
                            format!(
                                "Batch {} finished: {} converted, {} skipped, {} failed",
                                source.name,
                                execution.outcome.summary.converted,
                                execution.outcome.summary.skipped,
                                execution.outcome.summary.failed
                            ),
                        );
                    }
                    Err(err) => {
                        let message = err.to_string();
                        log(
                            app,
                            job_id,
                            LogLevel::Error,
                            format!("Batch {} could not run: {message}", source.name),
                        );
                        fatal_error = Some(message);
                        break 'sources;
                    }
                }
            }
        }
        source_index += 1;
    }

    // A fatal batch error stops the job; every row that never reached a state
    // is reported as failed with the same explanation.
    if let Some(message) = fatal_error.clone() {
        for entry in &plan.entries {
            if !terminal.contains(&entry.id) {
                file_finished(
                    app,
                    job_id,
                    &entry.id,
                    FileResultStatus::Failed,
                    Some(message.clone()),
                    None,
                );
                terminal.insert(entry.id.clone());
                failed += 1;
            }
        }
    }

    let accounted = converted + skipped + failed;
    let mut canceled = total.saturating_sub(accounted);
    let was_canceled = cancel.load(Ordering::Relaxed) && canceled > 0;
    // A completed, non-canceled job should account for every row. If a row was
    // somehow never reported, surface it as failed instead of silently losing
    // it from the summary.
    if !was_canceled && fatal_error.is_none() && canceled > 0 {
        for entry in &plan.entries {
            if !terminal.contains(&entry.id) {
                file_finished(
                    app,
                    job_id,
                    &entry.id,
                    FileResultStatus::Failed,
                    Some("The converter did not report a result for this file.".to_string()),
                    None,
                );
                failed += 1;
            }
        }
        canceled = 0;
    }
    let status = if fatal_error.is_some() {
        JobStatus::Failed
    } else if was_canceled {
        JobStatus::Canceled
    } else {
        JobStatus::Completed
    };
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    log(
        app,
        job_id,
        LogLevel::Info,
        match status {
            JobStatus::Completed => format!(
                "Finished: {converted} converted, {skipped} skipped, {failed} failed ({duration_ms} ms)"
            ),
            JobStatus::Canceled => format!(
                "Canceled: {converted} converted, {skipped} skipped, {failed} failed, {canceled} not started"
            ),
            JobStatus::Failed => format!(
                "Stopped with an error: {converted} converted, {failed} failed ({duration_ms} ms)"
            ),
        },
    );
    emit(
        app,
        &JobEvent::Finished {
            job_id: job_id.to_string(),
            status,
            converted,
            skipped,
            failed,
            canceled,
            output_paths,
            duration_ms,
            error: fatal_error,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::model::GuiSettings;

    fn scratch(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ferrite-gui-jobs-{name}-{nonce}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../rust/convert/tests/fixtures")
            .join(name)
    }

    fn entry(index: usize, input: PathBuf, output: PathBuf) -> PlanEntry {
        let name = input.file_name().unwrap().to_string_lossy().into_owned();
        PlanEntry {
            id: format!("0:{index}:{name}"),
            source_index: index,
            name: name.clone(),
            directory: String::new(),
            relative_input: name.clone(),
            relative_output: output.file_name().unwrap().to_string_lossy().into_owned(),
            output_path: output.to_string_lossy().into_owned(),
            status: PlanStatus::Planned,
            message: None,
            input,
            output,
        }
    }

    #[test]
    fn standalone_worker_pool_converts_every_queued_file() {
        let root = scratch("pool");
        let outputs = root.join("out");
        fs::create_dir_all(&outputs).unwrap();
        let entries = vec![
            entry(0, fixture("stereo-48k-16.flac"), outputs.join("one.m4a")),
            entry(1, fixture("mono-441k-16.flac"), outputs.join("two.m4a")),
            entry(2, fixture("stereo-48k-24.flac"), outputs.join("three.m4a")),
        ];
        let refs: Vec<&PlanEntry> = entries.iter().collect();
        let options = GuiSettings::default().resolve().unwrap().convert_options();
        let cancel = AtomicBool::new(false);
        let mut started = HashSet::new();
        let mut started_events = 0usize;
        let mut finished = 0usize;

        convert_file_entries(&refs, options, 2, &cancel, |event| match event {
            FileBatchEvent::Started { index } => {
                assert!(started.insert(index), "duplicate start for entry {index}");
                started_events += 1;
            }
            FileBatchEvent::Finished { index, result } => {
                assert!(
                    started.contains(&index),
                    "finished before start for {index}"
                );
                let success = result.expect("fixture conversion should succeed");
                assert!(success.output_bytes > 0);
                assert!(success.encoded_frames > 0);
                finished += 1;
            }
        });

        assert_eq!(started_events, 3);
        assert_eq!(finished, 3);
        for entry in &entries {
            let bytes = fs::metadata(&entry.output).unwrap().len();
            assert!(
                bytes > 0,
                "{} should have been written",
                entry.output.display()
            );
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn standalone_worker_pool_does_not_start_when_already_canceled() {
        let root = scratch("canceled");
        let outputs = root.join("out");
        fs::create_dir_all(&outputs).unwrap();
        let entries = vec![
            entry(0, fixture("stereo-48k-16.flac"), outputs.join("one.m4a")),
            entry(1, fixture("mono-441k-16.flac"), outputs.join("two.m4a")),
        ];
        let refs: Vec<&PlanEntry> = entries.iter().collect();
        let options = GuiSettings::default().resolve().unwrap().convert_options();
        let cancel = AtomicBool::new(true);
        let mut events = 0usize;

        convert_file_entries(&refs, options, 2, &cancel, |_| events += 1);

        assert_eq!(events, 0);
        for entry in &entries {
            assert!(!entry.output.exists());
        }
        let _ = fs::remove_dir_all(root);
    }
}

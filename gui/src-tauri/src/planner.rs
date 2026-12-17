//! Source discovery and destination planning for GUI queues.
//!
//! Each queued folder uses the converter's own batch planner, so recursion,
//! extension admission, relative mapping, and collision rules match the CLI.
//! Standalone files use the batch naming rule and the single-file converter at
//! execution time. This module performs no conversion and writes nothing except
//! planning metadata.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use aac_convert::batch::{
    is_supported_input, plan_batch, probe_planned_input, standalone_output_path, BatchPlan,
    PlannedInput,
};
use serde::Serialize;

use crate::model::{GuiSettings, ResolvedGuiSettings};

/// Plan state of one queue row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanStatus {
    /// Will be converted.
    Planned,
    /// Already present and `skip_existing` is enabled.
    Skipped,
    /// Must be resolved before conversion can start.
    Blocked,
}

/// What kind of source the user added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    /// One standalone file.
    File,
    /// A directory tree.
    Folder,
}

/// One source group in the queue.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanSource {
    pub index: usize,
    pub path: String,
    pub name: String,
    pub kind: SourceKind,
    pub planned: usize,
    pub skipped: usize,
    pub blocked: usize,
    pub error: Option<String>,
}

/// One convertible (or blocked) row in the queue.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanEntry {
    pub id: String,
    pub source_index: usize,
    pub name: String,
    pub directory: String,
    pub relative_input: String,
    pub relative_output: String,
    pub output_path: String,
    pub status: PlanStatus,
    pub message: Option<String>,
    #[serde(skip)]
    pub input: PathBuf,
    #[serde(skip)]
    pub output: PathBuf,
}

/// One skipped tree entry, shown in Plan Details.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanIgnored {
    pub source_index: usize,
    pub path: String,
    pub reason: String,
}

/// Queue-level plan tallies.
#[derive(Debug, Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanCounts {
    pub total: usize,
    pub planned: usize,
    pub skipped: usize,
    pub blocked: usize,
    pub ignored: usize,
}

/// Serializable plan returned to the UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanResponse {
    pub sources: Vec<PlanSource>,
    pub entries: Vec<PlanEntry>,
    pub ignored: Vec<PlanIgnored>,
    pub counts: PlanCounts,
    pub blocking: bool,
    pub destination_path: String,
    #[serde(skip)]
    pub batch_plans: Vec<Option<BatchPlan>>,
}

impl PlanResponse {
    /// Stable row id shared with conversion progress events.
    pub fn entry_id(source_index: usize, relative_input: &Path) -> String {
        format!("{source_index}:{}", relative_input.to_string_lossy())
    }
}

fn display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn absolutize(path: &Path) -> Result<PathBuf, String> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        let cwd =
            std::env::current_dir().map_err(|err| format!("cannot resolve destination: {err}"))?;
        Ok(cwd.join(path))
    }
}

/// Validate settings, inspect every source, and build a deterministic plan.
/// Planning never writes to the destination.
pub fn build_plan(
    sources: &[String],
    destination: &str,
    settings: &GuiSettings,
) -> Result<PlanResponse, String> {
    let resolved = settings.resolve()?;
    build_resolved_plan(sources, destination, &resolved)
}

/// Planning with settings the caller has already resolved.
pub fn build_resolved_plan(
    sources: &[String],
    destination: &str,
    settings: &ResolvedGuiSettings,
) -> Result<PlanResponse, String> {
    if destination.trim().is_empty() {
        return Err("Choose a destination folder first.".to_string());
    }
    let destination_abs = absolutize(Path::new(destination))?;
    let mut plan_sources = Vec::with_capacity(sources.len());
    let mut entries: Vec<PlanEntry> = Vec::new();
    let mut ignored: Vec<PlanIgnored> = Vec::new();
    let mut batch_plans: Vec<Option<BatchPlan>> = vec![None; sources.len()];

    for (index, raw_source) in sources.iter().enumerate() {
        let raw_path = Path::new(raw_source);
        let fallback_name = raw_path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| raw_source.clone());
        let mut source = PlanSource {
            index,
            path: raw_source.clone(),
            name: fallback_name,
            kind: SourceKind::File,
            planned: 0,
            skipped: 0,
            blocked: 0,
            error: None,
        };

        let canonical = match fs::canonicalize(raw_path) {
            Ok(path) => path,
            Err(_) => {
                source.error = Some("This location no longer exists.".to_string());
                plan_sources.push(source);
                continue;
            }
        };
        let metadata = match fs::metadata(&canonical) {
            Ok(metadata) => metadata,
            Err(err) => {
                source.error = Some(format!("Could not inspect this location: {err}"));
                plan_sources.push(source);
                continue;
            }
        };
        if let Some(name) = canonical.file_name() {
            source.name = name.to_string_lossy().into_owned();
        }

        if metadata.is_dir() {
            source.kind = SourceKind::Folder;
            match plan_batch(
                &canonical,
                &destination_abs,
                settings.format,
                settings.recursive,
            ) {
                Ok(batch) => {
                    let mut source_entries = Vec::with_capacity(batch.entries.len());
                    for entry in &batch.entries {
                        let (mut status, mut message) =
                            if fs::symlink_metadata(&entry.output).is_ok() {
                                if settings.skip_existing {
                                    (
                                        PlanStatus::Skipped,
                                        Some("Already exists — will be skipped.".to_string()),
                                    )
                                } else {
                                    (
                                        PlanStatus::Blocked,
                                        Some("Output already exists. Enable Skip existing or choose another destination.".to_string()),
                                    )
                                }
                            } else {
                                (PlanStatus::Planned, None)
                            };
                        // Same header probe as CLI --dry-run: report planned
                        // resampling and block inputs conversion would reject
                        // (e.g. an unsupported sample rate under the selected
                        // resampling policy) instead of failing mid-queue.
                        if status == PlanStatus::Planned {
                            match probe_planned_input(&entry.input, settings.encoding.resample)
                            {
                                PlannedInput::Unsupported {
                                    message: reason, ..
                                } => {
                                    status = PlanStatus::Blocked;
                                    message = Some(reason);
                                }
                                PlannedInput::Resample {
                                    source_rate,
                                    target_rate,
                                } => {
                                    message = Some(format!(
                                        "Will be resampled: {source_rate} Hz \u{2192} {target_rate} Hz."
                                    ));
                                }
                                _ => {}
                            }
                        }
                        let directory = entry
                            .relative_input
                            .parent()
                            .map(display)
                            .unwrap_or_default();
                        source_entries.push(PlanEntry {
                            id: PlanResponse::entry_id(index, &entry.relative_input),
                            source_index: index,
                            name: entry
                                .input
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                            directory,
                            relative_input: display(&entry.relative_input),
                            relative_output: display(&entry.relative_output),
                            output_path: display(&entry.output),
                            status,
                            message,
                            input: entry.input.clone(),
                            output: entry.output.clone(),
                        });
                    }
                    for failure in &batch.discovery_failures {
                        let relative = display(&failure.relative);
                        let directory = failure.relative.parent().map(display).unwrap_or_default();
                        let name = failure
                            .relative
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| relative.clone());
                        source_entries.push(PlanEntry {
                            id: format!("{index}:failure:{relative}"),
                            source_index: index,
                            name,
                            directory,
                            relative_input: relative,
                            relative_output: String::new(),
                            output_path: String::new(),
                            status: PlanStatus::Blocked,
                            message: Some(failure.message.clone()),
                            input: canonical.join(&failure.relative),
                            output: PathBuf::new(),
                        });
                    }
                    for item in &batch.ignored {
                        ignored.push(PlanIgnored {
                            source_index: index,
                            path: display(&item.relative),
                            reason: item
                                .reason
                                .unwrap_or("not a supported audio file")
                                .to_string(),
                        });
                    }
                    entries.extend(source_entries);
                    batch_plans[index] = Some(batch);
                }
                Err(err) => {
                    source.error = Some(err.to_string());
                }
            }
        } else if metadata.is_file() {
            source.kind = SourceKind::File;
            if !is_supported_input(&canonical) {
                source.error = Some(
                    "Unsupported file type. Choose FLAC, WAV, AIFF, ALAC, or M4A files."
                        .to_string(),
                );
            } else {
                // Name the output after the path the user picked, so a symlink
                // keeps its visible file name; the canonical path is still
                // what the converter opens.
                let relative_input = raw_path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .or_else(|| {
                        canonical
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                    })
                    .unwrap_or_else(|| source.name.clone());
                let output = standalone_output_path(
                    Path::new(&relative_input),
                    &destination_abs,
                    settings.format,
                );
                let relative_output = output
                    .strip_prefix(&destination_abs)
                    .map(display)
                    .unwrap_or_else(|_| relative_input.clone());
                let (mut status, mut message) = if fs::symlink_metadata(&output).is_ok() {
                    if settings.skip_existing {
                        (
                            PlanStatus::Skipped,
                            Some("Already exists — will be skipped.".to_string()),
                        )
                    } else {
                        (
                            PlanStatus::Blocked,
                            Some("Output already exists. Enable Skip existing or choose another destination.".to_string()),
                        )
                    }
                } else {
                    (PlanStatus::Planned, None)
                };
                // Standalone files duplicate the folder planning above;
                // apply the same shared probe here.
                if status == PlanStatus::Planned {
                    match probe_planned_input(&canonical, settings.encoding.resample) {
                        PlannedInput::Unsupported { message: reason, .. } => {
                            status = PlanStatus::Blocked;
                            message = Some(reason);
                        }
                        PlannedInput::Resample {
                            source_rate,
                            target_rate,
                        } => {
                            message = Some(format!(
                                "Will be resampled: {source_rate} Hz \u{2192} {target_rate} Hz."
                            ));
                        }
                        _ => {}
                    }
                }
                entries.push(PlanEntry {
                    id: PlanResponse::entry_id(index, Path::new(&relative_input)),
                    source_index: index,
                    name: relative_input.clone(),
                    directory: String::new(),
                    relative_input,
                    relative_output,
                    output_path: display(&output),
                    status,
                    message,
                    input: canonical.clone(),
                    output,
                });
            }
        } else {
            source.error =
                Some("This location is neither a regular file nor a folder.".to_string());
        }
        plan_sources.push(source);
    }

    // Collisions can only arise across sources (within one folder the batch
    // planner already refuses duplicates). Mark every participant blocked.
    let mut by_output: BTreeMap<PathBuf, Vec<usize>> = BTreeMap::new();
    for (position, entry) in entries.iter().enumerate() {
        if !entry.output.as_os_str().is_empty() {
            by_output
                .entry(entry.output.clone())
                .or_default()
                .push(position);
        }
    }
    for positions in by_output.values().filter(|positions| positions.len() > 1) {
        let names: Vec<String> = positions
            .iter()
            .map(|&position| {
                format!(
                    "{} ({})",
                    entries[position].name, entries[position].relative_input
                )
            })
            .collect();
        for &position in positions {
            let entry = &mut entries[position];
            entry.status = PlanStatus::Blocked;
            entry.message = Some(format!(
                "Output path conflicts with another queued file: {}",
                names.join(", ")
            ));
        }
    }

    // Per-source and queue-wide tallies.
    let mut source_lookup: HashMap<usize, usize> = HashMap::new();
    for (position, source) in plan_sources.iter().enumerate() {
        source_lookup.insert(source.index, position);
    }
    for entry in &entries {
        if let Some(&position) = source_lookup.get(&entry.source_index) {
            match entry.status {
                PlanStatus::Planned => plan_sources[position].planned += 1,
                PlanStatus::Skipped => plan_sources[position].skipped += 1,
                PlanStatus::Blocked => plan_sources[position].blocked += 1,
            }
        }
    }
    let counts = PlanCounts {
        total: entries.len(),
        planned: entries
            .iter()
            .filter(|entry| entry.status == PlanStatus::Planned)
            .count(),
        skipped: entries
            .iter()
            .filter(|entry| entry.status == PlanStatus::Skipped)
            .count(),
        blocked: entries
            .iter()
            .filter(|entry| entry.status == PlanStatus::Blocked)
            .count(),
        ignored: ignored.len(),
    };
    let any_source_error = plan_sources.iter().any(|source| source.error.is_some());
    let blocking = any_source_error
        || counts.blocked > 0
        || (!sources.is_empty() && counts.planned + counts.skipped == 0);

    Ok(PlanResponse {
        sources: plan_sources,
        entries,
        ignored,
        counts,
        blocking,
        destination_path: display(&destination_abs),
        batch_plans,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FormatDto, GuiSettings};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ferrite-gui-plan-{name}-{nonce}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../rust/convert/tests/fixtures")
            .join(name)
    }

    #[test]
    fn file_source_uses_batch_name_and_m4a_default() {
        let root = scratch("file");
        let dest = root.join("out");
        let input = fixture("stereo-48k-16.flac");
        let plan = build_plan(
            &[input.to_string_lossy().into_owned()],
            &dest.to_string_lossy(),
            &GuiSettings::default(),
        )
        .unwrap();
        assert_eq!(plan.counts.planned, 1);
        assert!(!plan.blocking);
        let entry = &plan.entries[0];
        assert_eq!(entry.relative_output, "stereo-48k-16.m4a");
        assert_eq!(entry.output, dest.join("stereo-48k-16.m4a"));
        assert_eq!(entry.status, PlanStatus::Planned);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn folder_source_mirrors_tree_and_adts_uses_aac_extension() {
        let root = scratch("folder");
        let input = root.join("Music");
        let album = input.join("Album");
        fs::create_dir_all(&album).unwrap();
        fs::copy(fixture("stereo-48k-16.flac"), album.join("One.flac")).unwrap();
        fs::copy(fixture("mono-441k-16.flac"), album.join("Two.flac")).unwrap();
        fs::write(album.join("notes.txt"), "not audio").unwrap();
        let dest = root.join("Converted");
        let settings = GuiSettings {
            format: FormatDto::Adts,
            ..GuiSettings::default()
        };
        let plan = build_plan(
            &[input.to_string_lossy().into_owned()],
            &dest.to_string_lossy(),
            &settings,
        )
        .unwrap();
        assert_eq!(plan.counts.planned, 2);
        assert_eq!(plan.counts.ignored, 1);
        assert!(plan.entries.iter().any(|entry| {
            entry.relative_output == "Album/One.aac" && entry.directory == "Album"
        }));
        assert!(!plan.blocking);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn existing_destination_blocks_unless_skip_existing_is_on() {
        let root = scratch("existing");
        let dest = root.join("out");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("stereo-48k-16.m4a"), b"already here").unwrap();
        let input = fixture("stereo-48k-16.flac");
        let sources = vec![input.to_string_lossy().into_owned()];
        let plan = build_plan(&sources, &dest.to_string_lossy(), &GuiSettings::default()).unwrap();
        assert!(plan.blocking);
        assert_eq!(plan.entries[0].status, PlanStatus::Blocked);

        let skip = GuiSettings {
            skip_existing: true,
            ..GuiSettings::default()
        };
        let plan = build_plan(&sources, &dest.to_string_lossy(), &skip).unwrap();
        assert!(!plan.blocking);
        assert_eq!(plan.entries[0].status, PlanStatus::Skipped);
        assert_eq!(plan.counts.planned, 0);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn two_same_named_files_from_different_folders_collide() {
        let root = scratch("duplicate");
        let a = root.join("A");
        let b = root.join("B");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        fs::copy(fixture("stereo-48k-16.flac"), a.join("track.flac")).unwrap();
        fs::copy(fixture("mono-441k-16.flac"), b.join("track.flac")).unwrap();
        let dest = root.join("out");
        let sources = vec![
            a.join("track.flac").to_string_lossy().into_owned(),
            b.join("track.flac").to_string_lossy().into_owned(),
        ];
        let plan = build_plan(&sources, &dest.to_string_lossy(), &GuiSettings::default()).unwrap();
        assert!(plan.blocking);
        assert_eq!(plan.counts.blocked, 2);
        assert!(plan.entries.iter().all(|entry| entry
            .message
            .as_deref()
            .unwrap_or_default()
            .contains("conflicts")));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn unsupported_and_missing_sources_report_errors() {
        let missing = "/definitely/not/a/real/ferrite/path";
        let bad = fixture("../../Cargo.toml");
        let plan = build_plan(
            &[missing.to_string(), bad.to_string_lossy().into_owned()],
            "/tmp/ferrite-gui-unused",
            &GuiSettings::default(),
        )
        .unwrap();
        assert!(plan.blocking);
        assert_eq!(plan.counts.total, 0);
        assert_eq!(plan.sources.len(), 2);
        assert!(plan.sources.iter().all(|source| source.error.is_some()));
    }

    #[test]
    fn empty_destination_is_rejected() {
        assert!(build_plan(&[], "   ", &GuiSettings::default()).is_err());
    }
}

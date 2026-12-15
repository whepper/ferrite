//! Tauri desktop shell for the Ferrite AAC converter GUI.
//!
//! The shell contains no codec or conversion logic. It resolves settings
//! through `aac-convert`'s shared settings module, plans sources with the
//! converter's batch planner, runs conversion jobs on a background thread, and
//! persists validated preferences.

mod jobs;
mod model;
mod planner;
mod prefs;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use aac_convert::batch::default_jobs;
use tauri::{AppHandle, Manager, State};

use crate::jobs::{emit_unexpected_failure, run_job, ActiveJob, JobRegistry};
use crate::model::GuiSettings;
use crate::planner::{build_plan, build_resolved_plan, PlanResponse};
use crate::prefs::{load_preferences, save_preferences as persist_preferences};

/// Startup payload for the frontend.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Bootstrap {
    settings: GuiSettings,
    defaults: GuiSettings,
    destination: Option<String>,
    default_jobs: u32,
    version: String,
    warning: Option<String>,
}

fn config_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map_err(|err| format!("could not locate the app configuration directory: {err}"))
}

#[tauri::command]
fn bootstrap(app: AppHandle) -> Bootstrap {
    let defaults = GuiSettings::default();
    let default_jobs = u32::try_from(default_jobs()).unwrap_or(u32::MAX);
    let version = app.package_info().version.to_string();
    match config_dir(&app) {
        Ok(dir) => {
            let loaded = load_preferences(&dir);
            if loaded.recovered_from_invalid {
                // Replace the unusable file with shared defaults so the next
                // launch starts clean; the current session still shows the
                // warning once.
                let _ = persist_preferences(&dir, &loaded.settings, loaded.destination.as_deref());
            }
            Bootstrap {
                settings: loaded.settings,
                defaults,
                destination: loaded.destination,
                default_jobs,
                version,
                warning: loaded.warning,
            }
        }
        Err(err) => Bootstrap {
            settings: defaults.clone(),
            defaults,
            destination: None,
            default_jobs,
            version,
            warning: Some(format!("{err}; CLI defaults are in use for this session.")),
        },
    }
}

#[tauri::command]
fn save_preferences(
    app: AppHandle,
    settings: GuiSettings,
    destination: Option<String>,
) -> Result<(), String> {
    let dir = config_dir(&app)?;
    persist_preferences(&dir, &settings, destination.as_deref())
}

#[tauri::command]
async fn plan_sources(
    sources: Vec<String>,
    destination: String,
    settings: GuiSettings,
) -> Result<PlanResponse, String> {
    tauri::async_runtime::spawn_blocking(move || build_plan(&sources, &destination, &settings))
        .await
        .map_err(|err| format!("Planning failed: {err}"))?
}

#[tauri::command]
async fn start_job(
    app: AppHandle,
    registry: State<'_, Arc<JobRegistry>>,
    sources: Vec<String>,
    destination: String,
    settings: GuiSettings,
) -> Result<String, String> {
    let registry = Arc::clone(registry.inner());
    let built = tauri::async_runtime::spawn_blocking(move || {
        let resolved = settings.resolve()?;
        let plan = build_resolved_plan(&sources, &destination, &resolved)?;
        Ok::<_, String>((plan, resolved))
    })
    .await
    .map_err(|err| format!("Could not prepare the conversion: {err}"))??;

    let (plan, resolved) = built;
    if plan.blocking {
        return Err("Resolve the plan issues before converting.".to_string());
    }
    if plan.counts.planned == 0 {
        return Err(
            "There is nothing to convert. Everything is skipped or the queue is empty.".to_string(),
        );
    }

    let job_id = registry.next_job_id();
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut active = registry
            .active
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        if active.is_some() {
            return Err("A conversion is already running.".to_string());
        }
        *active = Some(ActiveJob {
            id: job_id.clone(),
            cancel: Arc::clone(&cancel),
        });
    }

    let worker_registry = Arc::clone(&registry);
    let worker_job_id = job_id.clone();
    let worker_app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("ferrite-conversion".to_string())
        .spawn(move || {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_job(
                    &worker_app,
                    &worker_registry,
                    &worker_job_id,
                    &plan,
                    &resolved,
                    &cancel,
                );
            }));
            if outcome.is_err() {
                worker_registry.release(&worker_job_id);
                emit_unexpected_failure(&worker_app, &worker_job_id);
            }
        });
    if let Err(err) = spawned {
        registry.release(&job_id);
        return Err(format!("Could not start the conversion worker: {err}"));
    }
    Ok(job_id)
}

#[tauri::command]
fn cancel_job(registry: State<'_, Arc<JobRegistry>>, job_id: String) -> bool {
    registry.cancel(&job_id)
}

/// Reveal one or more outputs in Finder. Directories open in Finder; files
/// are selected in their enclosing window. macOS-only for the POC.
#[tauri::command]
fn reveal_paths(paths: Vec<String>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        let existing: Vec<&String> = paths
            .iter()
            .filter(|path| Path::new(path).exists())
            .collect();
        if existing.is_empty() {
            return Err("The output location no longer exists.".to_string());
        }
        for path in existing {
            let is_dir = Path::new(path).is_dir();
            let mut command = Command::new("open");
            if !is_dir {
                command.arg("-R");
            }
            let status = command
                .arg(path)
                .status()
                .map_err(|err| format!("could not open Finder: {err}"))?;
            if !status.success() {
                return Err("Finder could not reveal the output.".to_string());
            }
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = paths;
        Err("Reveal in Finder is currently available on macOS only.".to_string())
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Arc::new(JobRegistry::default()))
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            save_preferences,
            plan_sources,
            start_job,
            cancel_job,
            reveal_paths
        ])
        .run(tauri::generate_context!())
        .expect("error while running Ferrite");
}

#[cfg(test)]
mod tests {
    use crate::prefs::PREFERENCES_FILE;

    #[test]
    fn preferences_file_name_is_stable() {
        assert_eq!(PREFERENCES_FILE, "preferences.json");
    }
}

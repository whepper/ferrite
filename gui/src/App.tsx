import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import { AudioLines, LoaderCircle } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { ActionBar } from "./components/ActionBar";
import { SettingsPanel } from "./components/SettingsPanel";
import {
  ActivityLogSheet,
  MessageSheet,
  PlanDetailsSheet,
  QuitConfirmSheet,
} from "./components/Sheets";
import { SourcesPane } from "./components/SourcesPane";
import { errorMessage, planInputsKey } from "./lib";
import type {
  Bootstrap,
  FinishedState,
  GuiSettings,
  JobEvent,
  JobPhase,
  LogDetail,
  LogEntry,
  LogLevel,
  PlanResponse,
  RowResult,
  StageState,
} from "./types";

function toPaths(selected: string | string[] | null): string[] {
  if (selected == null) return [];
  return Array.isArray(selected) ? selected : [selected];
}

const INPUT_FILTERS = [
  {
    name: "Supported audio",
    extensions: ["flac", "wav", "aiff", "aif", "m4a", "alac"],
  },
];

export default function App() {
  const [settings, setSettings] = useState<GuiSettings | null>(null);
  const [defaults, setDefaults] = useState<GuiSettings | null>(null);
  const [defaultJobs, setDefaultJobs] = useState(1);
  const [version, setVersion] = useState("");
  const [bootError, setBootError] = useState<string | null>(null);

  const [destination, setDestination] = useState<string | null>(null);
  const [sources, setSources] = useState<string[]>([]);
  const [plan, setPlan] = useState<PlanResponse | null>(null);
  const [planning, setPlanning] = useState(false);
  const [planError, setPlanError] = useState<string | null>(null);
  const [planRevision, setPlanRevision] = useState(0);

  const [jobPhase, setJobPhase] = useState<JobPhase>("idle");
  const [stage, setStage] = useState<StageState | null>(null);
  const [rowResults, setRowResults] = useState<Record<string, RowResult>>({});
  const [finished, setFinished] = useState<FinishedState | null>(null);
  const [frozenResults, setFrozenResults] = useState(false);
  const [cancelRequested, setCancelRequested] = useState(false);

  const [, bumpLogsVersion] = useState(0);
  const [dragActive, setDragActive] = useState(false);
  const [logOpen, setLogOpen] = useState(false);
  const [planOpen, setPlanOpen] = useState(false);
  const [quitOpen, setQuitOpen] = useState(false);
  const [quitStopping, setQuitStopping] = useState(false);
  const [messageSheet, setMessageSheet] = useState<{ title: string; message: string } | null>(
    null,
  );
  const [toast, setToast] = useState<string | null>(null);

  const phaseRef = useRef<JobPhase>("idle");
  const jobIdRef = useRef<string | null>(null);
  const sourcesRef = useRef<string[]>([]);
  const planRef = useRef<PlanResponse | null>(null);
  const settingsRef = useRef<GuiSettings | null>(null);
  const destinationRef = useRef<string | null>(null);
  const frozenRef = useRef(false);
  const quitAfterCancelRef = useRef(false);
  const logIdRef = useRef(0);
  const logsRef = useRef<LogEntry[]>([]);
  const logOpenRef = useRef(false);
  const toastTimerRef = useRef<number | null>(null);
  const planRequestRef = useRef(0);
  const addPathsRef = useRef<(paths: string[]) => void>(() => {});
  // Progress events arrive per file (Started + Finished). Buffer row updates
  // into one animation-frame commit so a large batch does not re-render the
  // queue once or twice per file.
  const pendingRowUpdatesRef = useRef<Record<string, RowResult>>({});
  const rowFlushRef = useRef<number | null>(null);

  planRef.current = plan;
  settingsRef.current = settings;
  destinationRef.current = destination;
  frozenRef.current = frozenResults;
  logOpenRef.current = logOpen;

  const planningKey = settings ? planInputsKey(settings) : "";

  const changePhase = useCallback((next: JobPhase) => {
    phaseRef.current = next;
    setJobPhase(next);
  }, []);

  const showToast = useCallback((message: string) => {
    setToast(message);
    if (toastTimerRef.current !== null) window.clearTimeout(toastTimerRef.current);
    toastTimerRef.current = window.setTimeout(() => setToast(null), 3400);
  }, []);

  useEffect(() => {
    return () => {
      if (toastTimerRef.current !== null) window.clearTimeout(toastTimerRef.current);
    };
  }, []);

  // Logs live in a ref so ordinary job logging never re-renders the whole app.
  // The sheet subscribes by bumping a version counter only while it is open.
  const appendLog = useCallback((level: LogLevel, message: string) => {
    const next = [
      ...logsRef.current,
      { id: logIdRef.current++, at: Date.now(), level, message },
    ];
    logsRef.current = next.length > 2000 ? next.slice(next.length - 2000) : next;
    if (logOpenRef.current) bumpLogsVersion((version) => version + 1);
  }, []);

  // Load persisted settings and defaults from the Rust backend.
  useEffect(() => {
    let cancelled = false;
    invoke<Bootstrap>("bootstrap")
      .then((boot) => {
        if (cancelled) return;
        setSettings(boot.settings);
        setDefaults(boot.defaults);
        setDefaultJobs(boot.defaultJobs);
        setVersion(boot.version);
        setDestination(boot.destination);
        destinationRef.current = boot.destination;
        if (boot.warning) {
          appendLog("error", boot.warning);
          setMessageSheet({ title: "Saved settings were replaced", message: boot.warning });
        }
      })
      .catch((error) => {
        if (!cancelled) setBootError(errorMessage(error));
      });
    return () => {
      cancelled = true;
    };
  }, [appendLog]);

  // Persist every accepted settings or destination change, debounced.
  useEffect(() => {
    if (!settings || !defaults) return;
    const timer = window.setTimeout(() => {
      invoke("save_preferences", { settings, destination }).catch((error) => {
        const message = errorMessage(error);
        appendLog("error", `Could not save preferences: ${message}`);
        showToast("Couldn’t save your settings.");
      });
    }, 280);
    return () => window.clearTimeout(timer);
  }, [settings, destination, defaults, appendLog, showToast]);

  const applySources = useCallback((next: string[]) => {
    sourcesRef.current = next;
    setSources(next);
  }, []);

  const cancelPendingRowFlush = useCallback(() => {
    if (rowFlushRef.current !== null) {
      window.cancelAnimationFrame(rowFlushRef.current);
      rowFlushRef.current = null;
    }
    pendingRowUpdatesRef.current = {};
  }, []);

  useEffect(() => cancelPendingRowFlush, [cancelPendingRowFlush]);

  const clearResultView = useCallback(() => {
    const wasFinished = phaseRef.current === "finished";
    cancelPendingRowFlush();
    setFrozenResults(false);
    frozenRef.current = false;
    cancelPendingRowFlush();
    setFinished(null);
    setRowResults({});
    setStage(null);
    setCancelRequested(false);
    if (wasFinished) {
      changePhase("idle");
      // Results are frozen after a run so they stay visible. Once an edit
      // clears them, rebuild the plan to reflect the new state (for example
      // that the just-created outputs now exist).
      setPlanRevision((revision) => revision + 1);
    }
  }, [cancelPendingRowFlush, changePhase]);

  // Re-plan only when the inputs, destination, or a planning-relevant setting
  // changes. Quality/engine/perceptual/dither/resample/log changes do not
  // affect file mapping, so they must not trigger filesystem scans.
  useEffect(() => {
    const requestId = ++planRequestRef.current;
    if (!settings || !destination || sources.length === 0) {
      setPlan(null);
      setPlanning(false);
      setPlanError(null);
      return;
    }
    if (frozenResults || jobPhase === "starting" || jobPhase === "running") {
      return;
    }
    setPlanning(true);
    const timer = window.setTimeout(() => {
      const currentSettings = settingsRef.current;
      if (!currentSettings) return;
      invoke<PlanResponse>("plan_sources", {
        sources,
        destination,
        settings: currentSettings,
      })
        .then((next) => {
          if (requestId !== planRequestRef.current) return;
          setPlan(next);
          setPlanError(null);
          setPlanning(false);
        })
        .catch((error) => {
          if (requestId !== planRequestRef.current) return;
          const message = errorMessage(error);
          setPlan(null);
          setPlanError(message);
          setPlanning(false);
          appendLog("error", `Planning failed: ${message}`);
        });
    }, 140);
    return () => window.clearTimeout(timer);
    // `planningKey` intentionally stands in for the settings object: only
    // format, recursion, and skip-existing alter the planned rows.
  }, [
    sources,
    destination,
    planningKey,
    planRevision,
    frozenResults,
    jobPhase,
    appendLog,
  ]);

  // Accept job events from the backend, including events that race ahead of
  // the start_job invoke response (the first event latches the job id).
  useEffect(() => {
    let disposed = false;
    let unlisten: UnlistenFn | undefined;

    const queueRowUpdate = (entryId: string, result: RowResult) => {
      pendingRowUpdatesRef.current[entryId] = result;
      if (rowFlushRef.current !== null) return;
      rowFlushRef.current = window.requestAnimationFrame(() => {
        rowFlushRef.current = null;
        const pending = pendingRowUpdatesRef.current;
        pendingRowUpdatesRef.current = {};
        if (Object.keys(pending).length === 0) return;
        setRowResults((previous) => ({ ...previous, ...pending }));
      });
    };

    listen<JobEvent>("job-event", (event) => {
      const payload = event.payload;
      if (!payload || typeof payload !== "object") return;
      const active = jobIdRef.current;
      if (active !== null) {
        if (payload.jobId !== active) return;
      } else if (phaseRef.current !== "starting") {
        return;
      } else {
        jobIdRef.current = payload.jobId;
      }

      switch (payload.type) {
        case "stage":
          setStage({
            stage: payload.stage,
            message: payload.message,
            completed: payload.completed,
            total: payload.total,
          });
          break;
        case "fileStarted":
          queueRowUpdate(payload.entryId, {
            state: "encoding",
            message: null,
            outputBytes: null,
          });
          break;
        case "fileFinished":
          queueRowUpdate(payload.entryId, {
            state: payload.status,
            message: payload.message,
            outputBytes: payload.outputBytes,
          });
          break;
        case "log":
          appendLog(payload.level, payload.message);
          break;
        case "finished": {
          // Commit any buffered row updates together with the final state so
          // no queued frame can overwrite the finished overlay afterwards.
          const pending = pendingRowUpdatesRef.current;
          pendingRowUpdatesRef.current = {};
          if (rowFlushRef.current !== null) {
            window.cancelAnimationFrame(rowFlushRef.current);
            rowFlushRef.current = null;
          }
          setRowResults((previous) => {
            const next = { ...previous, ...pending };
            for (const entry of planRef.current?.entries ?? []) {
              if (next[entry.id]) continue;
              if (payload.status === "canceled") {
                next[entry.id] = { state: "canceled", message: null, outputBytes: null };
              } else if (payload.status === "failed") {
                next[entry.id] = {
                  state: "failed",
                  message: payload.error ?? "Conversion stopped.",
                  outputBytes: null,
                };
              } else if (entry.status === "skipped") {
                next[entry.id] = {
                  state: "skipped",
                  message: "Already exists — skipped.",
                  outputBytes: null,
                };
              }
            }
            return next;
          });
          setFinished({
            jobId: payload.jobId,
            status: payload.status,
            converted: payload.converted,
            skipped: payload.skipped,
            failed: payload.failed,
            canceled: payload.canceled,
            outputPaths: payload.outputPaths,
            durationMs: payload.durationMs,
            error: payload.error,
            destination: destinationRef.current,
          });
          setStage(null);
          setCancelRequested(false);
          setQuitOpen(false);
          setFrozenResults(true);
          frozenRef.current = true;
          changePhase("finished");
          jobIdRef.current = null;
          if (quitAfterCancelRef.current) {
            quitAfterCancelRef.current = false;
            void getCurrentWindow().destroy();
          }
          break;
        }
        default:
          break;
      }
    })
      .then((off) => {
        if (disposed) off();
        else unlisten = off;
      })
      .catch((error) => {
        appendLog("error", `Could not listen for job events: ${errorMessage(error)}`);
      });
    return () => {
      disposed = true;
      unlisten?.();
      cancelPendingRowFlush();
    };
  }, [appendLog, cancelPendingRowFlush, changePhase]);

  // Window close during a running conversion asks before stopping.
  useEffect(() => {
    let disposed = false;
    let unlisten: UnlistenFn | undefined;
    getCurrentWindow()
      .onCloseRequested((event) => {
        if (phaseRef.current === "starting" || phaseRef.current === "running") {
          event.preventDefault();
          setQuitStopping(false);
          setQuitOpen(true);
        }
      })
      .then((off) => {
        if (disposed) off();
        else unlisten = off;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const addPaths = useCallback(
    (paths: string[]) => {
      if (phaseRef.current === "starting" || phaseRef.current === "running") return;
      const cleaned = paths.map((path) => path.trim()).filter(Boolean);
      if (cleaned.length === 0) return;
      const current = sourcesRef.current;
      const existing = new Set(current);
      const additions: string[] = [];
      for (const path of cleaned) {
        if (existing.has(path)) continue;
        existing.add(path);
        additions.push(path);
      }
      const duplicates = cleaned.length - additions.length;
      if (duplicates > 0) {
        showToast(
          duplicates === 1
            ? "That item is already in the queue."
            : `${duplicates} items were already in the queue.`,
        );
      }
      if (additions.length === 0) return;
      if (frozenRef.current) clearResultView();
      applySources([...current, ...additions]);
    },
    [applySources, clearResultView, showToast],
  );
  addPathsRef.current = addPaths;

  // Native file drag-and-drop from Finder.
  useEffect(() => {
    let disposed = false;
    let unlisten: UnlistenFn | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        const locked = phaseRef.current === "starting" || phaseRef.current === "running";
        switch (event.payload.type) {
          case "enter":
          case "over":
            if (!locked) setDragActive(true);
            break;
          case "leave":
            setDragActive(false);
            break;
          case "drop":
            setDragActive(false);
            if (!locked) addPathsRef.current(event.payload.paths);
            break;
          default:
            break;
        }
      })
      .then((off) => {
        if (disposed) off();
        else unlisten = off;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const pickFiles = useCallback(async () => {
    if (phaseRef.current === "starting" || phaseRef.current === "running") return;
    try {
      const selected = await open({
        multiple: true,
        title: "Add audio files",
        filters: INPUT_FILTERS,
      });
      addPaths(toPaths(selected));
    } catch (error) {
      showToast(errorMessage(error));
    }
  }, [addPaths, showToast]);

  const pickFolders = useCallback(async () => {
    if (phaseRef.current === "starting" || phaseRef.current === "running") return;
    try {
      const selected = await open({
        directory: true,
        multiple: true,
        title: "Add folders",
      });
      addPaths(toPaths(selected));
    } catch (error) {
      showToast(errorMessage(error));
    }
  }, [addPaths, showToast]);

  const pickDestination = useCallback(async () => {
    if (phaseRef.current === "starting" || phaseRef.current === "running") return;
    try {
      const selected = await open({
        directory: true,
        multiple: false,
        title: "Choose destination folder",
      });
      const next = toPaths(selected)[0];
      if (!next) return;
      if (frozenRef.current) clearResultView();
      setDestination(next);
    } catch (error) {
      showToast(errorMessage(error));
    }
  }, [clearResultView, showToast]);

  const removeSource = useCallback(
    (index: number) => {
      if (phaseRef.current === "starting" || phaseRef.current === "running") return;
      const next = sourcesRef.current.filter((_, position) => position !== index);
      if (frozenRef.current) clearResultView();
      applySources(next);
    },
    [applySources, clearResultView],
  );

  const updateSettings = useCallback(
    (patch: Partial<GuiSettings>) => {
      if (phaseRef.current === "starting" || phaseRef.current === "running") return;
      if (frozenRef.current) clearResultView();
      setSettings((previous) => (previous ? { ...previous, ...patch } : previous));
    },
    [clearResultView],
  );

  const updateLogDetail = useCallback((logDetail: LogDetail) => {
    setSettings((previous) => (previous ? { ...previous, logDetail } : previous));
  }, []);

  const resetSettings = useCallback(() => {
    if (!defaults) return;
    if (phaseRef.current === "starting" || phaseRef.current === "running") return;
    if (frozenRef.current) clearResultView();
    setSettings({ ...defaults });
    appendLog("detail", "Conversion settings reset to CLI defaults.");
    showToast("Conversion settings reset to defaults.");
  }, [appendLog, clearResultView, defaults, showToast]);

  const openLog = useCallback(() => {
    logOpenRef.current = true;
    bumpLogsVersion((version) => version + 1);
    setLogOpen(true);
  }, []);

  const closeLog = useCallback(() => {
    logOpenRef.current = false;
    setLogOpen(false);
  }, []);

  const openPlanDetails = useCallback(() => setPlanOpen(true), []);

  const startConversion = async () => {
    const currentSettings = settings;
    const currentPlan = plan;
    const currentDestination = destination;
    if (
      !currentSettings ||
      !currentPlan ||
      !currentDestination ||
      currentPlan.blocking ||
      currentPlan.counts.planned === 0 ||
      phaseRef.current === "starting" ||
      phaseRef.current === "running"
    ) {
      return;
    }
    cancelPendingRowFlush();
    setFinished(null);
    setRowResults({});
    setStage(null);
    setCancelRequested(false);
    setFrozenResults(false);
    frozenRef.current = false;
    jobIdRef.current = null;
    setPlanOpen(false);
    changePhase("starting");
    try {
      const id = await invoke<string>("start_job", {
        sources: sourcesRef.current,
        destination: currentDestination,
        settings: currentSettings,
      });
      // Events from a very fast job may already have advanced or finished the
      // phase while the invoke response was in flight.
      const phaseNow = phaseRef.current as string;
      if (phaseNow === "starting") {
        if (jobIdRef.current === null) jobIdRef.current = id;
        changePhase("running");
      }
      if (quitAfterCancelRef.current && jobIdRef.current) {
        void invoke<boolean>("cancel_job", { jobId: jobIdRef.current }).catch(() => {});
      }
    } catch (error) {
      const message = errorMessage(error);
      appendLog("error", `Could not start conversion: ${message}`);
      setStage(null);
      changePhase("idle");
      if (quitAfterCancelRef.current) {
        quitAfterCancelRef.current = false;
        void getCurrentWindow().destroy();
        return;
      }
      showToast(message);
    }
  };

  const cancelConversion = async () => {
    const id = jobIdRef.current;
    if (!id || cancelRequested) return;
    setCancelRequested(true);
    try {
      const accepted = await invoke<boolean>("cancel_job", { jobId: id });
      if (!accepted) {
        setCancelRequested(false);
        showToast("The conversion had already finished.");
      }
    } catch (error) {
      setCancelRequested(false);
      showToast(errorMessage(error));
    }
  };

  const keepConverting = () => {
    quitAfterCancelRef.current = false;
    setQuitOpen(false);
    setQuitStopping(false);
  };

  const stopAndQuit = () => {
    quitAfterCancelRef.current = true;
    setQuitStopping(true);
    const id = jobIdRef.current;
    const active = phaseRef.current === "starting" || phaseRef.current === "running";
    if (id) {
      void invoke<boolean>("cancel_job", { jobId: id }).catch(() => {});
    }
    if (!active || !id) {
      // If the job finished in the meantime, leave immediately. When a job is
      // still starting without an id, the finished event will close the window.
      if (phaseRef.current !== "starting") {
        quitAfterCancelRef.current = false;
        void getCurrentWindow().destroy();
      }
    }
  };

  const reveal = async (paths: string[]) => {
    if (paths.length === 0) return;
    let targets = paths;
    if (paths.length > 1) {
      targets = [finished?.destination ?? paths[0]];
    }
    try {
      await invoke("reveal_paths", { paths: targets });
    } catch (error) {
      showToast(errorMessage(error));
    }
  };

  const clearList = () => {
    if (phaseRef.current === "starting" || phaseRef.current === "running") return;
    clearResultView();
    applySources([]);
    setPlan(null);
    setPlanError(null);
    setPlanning(false);
  };

  if (bootError) {
    return (
      <div className="boot-screen">
        <div className="boot-card">
          <h1>Ferrite could not start</h1>
          <p>{bootError}</p>
          <button type="button" className="btn btn-primary" onClick={() => window.location.reload()}>
            Try Again
          </button>
        </div>
      </div>
    );
  }

  if (!settings || !defaults) {
    return (
      <div className="boot-screen">
        <div className="boot-loading">
          <LoaderCircle size={20} className="is-spinning" aria-hidden="true" />
          <span>Loading Ferrite…</span>
        </div>
      </div>
    );
  }

  const locked = jobPhase === "starting" || jobPhase === "running";
  const jobFinished = jobPhase === "finished";

  return (
    <div className="app">
      <header className="topbar" data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region>
          <span className="brand-mark" data-tauri-drag-region aria-hidden="true">
            <AudioLines size={14} strokeWidth={2.5} />
          </span>
          <span className="brand-name" data-tauri-drag-region>
            Ferrite
          </span>
          <span className="brand-divider" data-tauri-drag-region aria-hidden="true" />
          <span className="brand-tagline" data-tauri-drag-region>
            AAC Converter
          </span>
        </div>
        <div className="topbar-meta" data-tauri-drag-region>
          <span data-tauri-drag-region>v{version}</span>
        </div>
      </header>

      <div className="workspace">
        <SourcesPane
          sources={sources}
          destination={destination}
          plan={plan}
          planning={planning}
          planError={planError}
          locked={locked}
          jobActive={locked}
          jobFinished={jobFinished}
          rowResults={rowResults}
          dragActive={dragActive}
          onAddFiles={pickFiles}
          onAddFolder={pickFolders}
          onChooseDestination={pickDestination}
          onRemoveSource={removeSource}
          onOpenPlanDetails={openPlanDetails}
        />
        <SettingsPanel
          settings={settings}
          defaults={defaults}
          defaultJobs={defaultJobs}
          disabled={locked}
          onChange={updateSettings}
          onReset={resetSettings}
        />
      </div>

      <ActionBar
        plan={plan}
        planError={planError}
        planning={planning}
        hasSources={sources.length > 0}
        destination={destination}
        settings={settings}
        jobPhase={jobPhase}
        stage={stage}
        cancelRequested={cancelRequested}
        rowResults={rowResults}
        finished={finished}
        onConvert={() => void startConversion()}
        onCancel={() => void cancelConversion()}
        onOpenLog={openLog}
        onOpenPlan={openPlanDetails}
        onReveal={(paths) => void reveal(paths)}
        onClear={clearList}
      />

      {logOpen ? (
        <ActivityLogSheet
          logs={logsRef.current}
          detail={settings.logDetail}
          onChangeDetail={updateLogDetail}
          onClose={closeLog}
        />
      ) : null}

      {planOpen && plan ? (
        <PlanDetailsSheet plan={plan} onClose={() => setPlanOpen(false)} />
      ) : null}

      {quitOpen ? (
        <QuitConfirmSheet
          stopping={quitStopping}
          onKeep={keepConverting}
          onStopAndQuit={stopAndQuit}
        />
      ) : null}

      {messageSheet ? (
        <MessageSheet
          title={messageSheet.title}
          message={messageSheet.message}
          onClose={() => setMessageSheet(null)}
        />
      ) : null}

      {toast ? (
        <div className="toast" role="status" aria-live="polite">
          {toast}
        </div>
      ) : null}
    </div>
  );
}

import {
  AlertCircle,
  AlertTriangle,
  CheckCircle2,
  ListChecks,
  LoaderCircle,
  ScrollText,
  Square,
  XCircle,
} from "lucide-react";
import { describeSettings, summarizePlan } from "../lib";
import type {
  FinishedState,
  GuiSettings,
  JobPhase,
  PlanResponse,
  RowResult,
  StageState,
} from "../types";

interface ActionBarProps {
  plan: PlanResponse | null;
  planError: string | null;
  planning: boolean;
  hasSources: boolean;
  destination: string | null;
  settings: GuiSettings;
  jobPhase: JobPhase;
  stage: StageState | null;
  cancelRequested: boolean;
  rowResults: Record<string, RowResult>;
  finished: FinishedState | null;
  onConvert: () => void;
  onCancel: () => void;
  onOpenLog: () => void;
  onOpenPlan: () => void;
  onReveal: (paths: string[]) => void;
  onClear: () => void;
}

function formatDuration(ms: number): string {
  if (ms < 1000) return `${ms} ms`;
  const seconds = ms / 1000;
  if (seconds < 60) return `${seconds.toFixed(1)} s`;
  const minutes = Math.floor(seconds / 60);
  return `${minutes} min ${Math.round(seconds - minutes * 60)} s`;
}

function convertBlockReason(
  plan: PlanResponse | null,
  planning: boolean,
  planError: string | null,
  hasSources: boolean,
  destination: string | null,
): string | null {
  if (planError) return "The plan could not be updated.";
  if (!hasSources) return "Add audio files or folders first.";
  if (!destination) return "Choose a destination folder first.";
  if (planning || (!plan && hasSources)) return "The plan is still updating.";
  if (!plan) return "No plan is available.";
  if (plan.blocking) return "Resolve the highlighted plan issues first.";
  if (plan.counts.planned === 0) return "There is nothing to convert.";
  return null;
}

export function ActionBar({
  plan,
  planError,
  planning,
  hasSources,
  destination,
  settings,
  jobPhase,
  stage,
  cancelRequested,
  rowResults,
  finished,
  onConvert,
  onCancel,
  onOpenLog,
  onOpenPlan,
  onReveal,
  onClear,
}: ActionBarProps) {
  const running = jobPhase === "starting" || jobPhase === "running";
  const idle = jobPhase === "idle";
  const finishedPhase = jobPhase === "finished" && finished !== null;

  const rows = plan?.entries ?? [];
  const total = rows.length;
  const done = rows.filter((entry) => {
    const result = rowResults[entry.id];
    if (result) {
      return ["converted", "skipped", "failed", "canceled"].includes(result.state);
    }
    return entry.status === "skipped" || entry.status === "blocked";
  }).length;

  const summary = summarizePlan(plan, planning, planError);
  const blockReason = convertBlockReason(plan, planning, planError, hasSources, destination);

  let progressIndeterminate = false;
  let progressRatio = 0;
  if (running) {
    if (stage?.stage === "preparing") {
      if (stage.completed != null && stage.total != null && stage.total > 0) {
        progressRatio = Math.min(1, Math.max(0, stage.completed / stage.total));
      } else {
        progressIndeterminate = true;
      }
    } else if (stage?.stage === "encoding") {
      progressRatio = total > 0 ? done / total : 0;
    } else {
      progressIndeterminate = true;
    }
  }
  const progressPercent = Math.round(progressRatio * 100);
  let runningDetail = "";
  if (running) {
    if (stage?.stage === "preparing" && stage.total != null) {
      runningDetail = `${stage.completed ?? 0} of ${stage.total}`;
    } else if (stage?.stage === "encoding") {
      runningDetail = `${done} of ${total}`;
    }
    if (cancelRequested) runningDetail = runningDetail ? `${runningDetail} · stopping` : "stopping";
  }

  let idleMain = summary.text;
  let idleDetail = summary.detail;
  let idleTone = summary.tone;
  if (!hasSources && !planError) {
    idleMain = "Add audio files or folders to begin.";
    idleDetail = null;
    idleTone = "muted";
  } else if (idleTone === "neutral" && !plan?.blocking) {
    idleDetail = describeSettings(settings);
  }
  const showPlanDetails =
    plan && (plan.blocking || plan.counts.skipped > 0 || plan.ignored.length > 0);

  const finishedHasIssues = finished ? finished.failed > 0 || finished.status === "failed" : false;
  let finishedMain = "";
  let finishedDetail = "";
  if (finished) {
    const parts = [`${finished.converted} converted`];
    if (finished.skipped > 0) parts.push(`${finished.skipped} skipped`);
    if (finished.failed > 0) parts.push(`${finished.failed} failed`);
    if (finished.canceled > 0) parts.push(`${finished.canceled} canceled`);
    const prefix =
      finished.status === "canceled" ? "Canceled" : finished.status === "failed" ? "Stopped" : null;
    finishedMain = prefix ? `${prefix} — ${parts.join(" · ")}` : parts.join(" · ");
    finishedDetail = finished.error
      ? finished.error
      : finished.status === "canceled"
        ? "Completed files were kept. Remaining files were not started."
        : `Finished in ${formatDuration(finished.durationMs)}`;
  }

  return (
    <footer className="action-bar" aria-label="Conversion status and actions">
      {running ? (
        <div
          className={`action-progress ${progressIndeterminate ? "is-indeterminate" : ""}`}
          role="progressbar"
          aria-label="Conversion progress"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={progressIndeterminate ? undefined : progressPercent}
        >
          <div
            className="action-progress-fill"
            style={progressIndeterminate ? undefined : { width: `${progressPercent}%` }}
          />
        </div>
      ) : null}

      <div className="action-summary" aria-live="polite">
        {running ? (
          <>
            <div className="summary-line">
              <span className="summary-spinner" aria-hidden="true">
                <LoaderCircle size={15} className={cancelRequested ? "" : "is-spinning"} />
              </span>
              <span className="summary-main">
                {cancelRequested
                  ? stage?.stage === "preparing"
                    ? "Stopping after preparation finishes…"
                    : "Stopping after the current file…"
                  : (stage?.message ?? "Starting conversion…")}
              </span>
              {runningDetail ? <span className="summary-detail">{runningDetail}</span> : null}
            </div>
          </>
        ) : finishedPhase && finished ? (
          <>
            <div className="summary-line">
              {finishedHasIssues ? (
                <XCircle size={15} className="summary-tone-error" aria-hidden="true" />
              ) : finished.status === "canceled" ? (
                <AlertTriangle size={15} className="summary-tone-warning" aria-hidden="true" />
              ) : (
                <CheckCircle2 size={15} className="summary-tone-success" aria-hidden="true" />
              )}
              <span className={`summary-main ${finishedHasIssues ? "is-error" : ""}`}>
                {finishedMain}
              </span>
              {finishedDetail ? (
                <span className="summary-detail" title={finishedDetail}>
                  · {finishedDetail}
                </span>
              ) : null}
            </div>
          </>
        ) : (
          <div className="summary-line">
            {idleTone === "warning" ? (
              <AlertTriangle size={15} className="summary-tone-warning" aria-hidden="true" />
            ) : idleTone === "error" ? (
              <AlertCircle size={15} className="summary-tone-error" aria-hidden="true" />
            ) : planning && hasSources && destination ? (
              <LoaderCircle size={14} className="is-spinning summary-spinner" aria-hidden="true" />
            ) : null}
            <span className={`summary-main ${idleTone === "muted" ? "is-muted" : ""}`}>
              {idleMain}
            </span>
            {idleDetail ? (
              <span
                className={`summary-detail ${idleTone === "error" ? "is-error" : ""}`}
                title={idleDetail}
              >
                · {idleDetail}
              </span>
            ) : null}
            {showPlanDetails ? (
              <button type="button" className="summary-link" onClick={onOpenPlan}>
                <ListChecks size={13} strokeWidth={2} aria-hidden="true" />
                Details
              </button>
            ) : null}
          </div>
        )}
      </div>

      <div className="action-buttons">
        <button type="button" className="btn btn-secondary" onClick={onOpenLog}>
          <ScrollText size={14} strokeWidth={2} aria-hidden="true" />
          Log
        </button>

        {idle ? (
          <button
            type="button"
            className="btn btn-primary convert-button"
            onClick={onConvert}
            disabled={blockReason !== null}
            title={blockReason ?? "Start converting with these settings"}
          >
            Convert
          </button>
        ) : null}

        {running ? (
          <button
            type="button"
            className="btn btn-secondary cancel-button"
            onClick={onCancel}
            disabled={cancelRequested}
            title="Stop after the files currently being encoded"
          >
            <Square size={11} fill="currentColor" strokeWidth={0} aria-hidden="true" />
            {cancelRequested ? "Stopping…" : "Cancel"}
          </button>
        ) : null}

        {finishedPhase && finished ? (
          <>
            <button
              type="button"
              className="btn btn-secondary"
              onClick={() => onReveal(finished.outputPaths)}
              disabled={finished.outputPaths.length === 0}
              title={
                finished.outputPaths.length === 0
                  ? "No output files were produced"
                  : "Show the converted files in Finder"
              }
            >
              Show in Finder
            </button>
            <button type="button" className="btn btn-primary" onClick={onClear}>
              Clear List
            </button>
          </>
        ) : null}
      </div>
    </footer>
  );
}

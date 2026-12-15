import {
  AlertCircle,
  AlertTriangle,
  ArrowDownToLine,
  ArrowRight,
  CheckCircle2,
  ChevronDown,
  FileAudio,
  FilePlus2,
  Folder,
  FolderOpen,
  FolderPlus,
  LoaderCircle,
  MinusCircle,
  X,
  XCircle,
} from "lucide-react";
import { memo, useMemo } from "react";
import { formatBytes, rowLabel } from "../lib";
import type { PlanEntry, PlanResponse, PlanSource, RowResult } from "../types";

interface SourcesPaneProps {
  sources: string[];
  destination: string | null;
  plan: PlanResponse | null;
  planning: boolean;
  planError: string | null;
  /** Inputs and destination cannot change while a conversion is running. */
  locked: boolean;
  jobActive: boolean;
  jobFinished: boolean;
  rowResults: Record<string, RowResult>;
  dragActive: boolean;
  onAddFiles: () => void;
  onAddFolder: () => void;
  onChooseDestination: () => void;
  onRemoveSource: (index: number) => void;
  onOpenPlanDetails: () => void;
}

const AUDIO_EXTENSIONS = new Set(["flac", "wav", "aiff", "aif", "m4a", "alac"]);

function basename(path: string): string {
  const trimmed = path.replace(/\/+$/, "");
  const index = trimmed.lastIndexOf("/");
  return index >= 0 ? trimmed.slice(index + 1) || "/" : trimmed;
}

function looksLikeFile(path: string): boolean {
  const name = basename(path);
  const dot = name.lastIndexOf(".");
  return dot > 0 && AUDIO_EXTENSIONS.has(name.slice(dot + 1).toLowerCase());
}

function splitDestination(path: string): { name: string; parent: string } {
  const trimmed = path.replace(/\/+$/, "") || "/";
  const index = trimmed.lastIndexOf("/");
  if (index <= 0) return { name: trimmed, parent: "" };
  return { name: trimmed.slice(index + 1) || "/", parent: trimmed.slice(0, index) };
}

function fallbackSources(sources: string[]): PlanSource[] {
  return sources.map((path, index) => ({
    index,
    path,
    name: basename(path) || path,
    kind: looksLikeFile(path) ? "file" : "folder",
    planned: 0,
    skipped: 0,
    blocked: 0,
    error: null,
  }));
}

function StatusIcon({ state }: { state: string }) {
  switch (state) {
    case "encoding":
      return <LoaderCircle size={17} className="status-icon is-spinning status-encoding" aria-hidden="true" />;
    case "converted":
      return <CheckCircle2 size={17} className="status-icon status-converted" aria-hidden="true" />;
    case "skipped":
      return <MinusCircle size={17} className="status-icon status-skipped" aria-hidden="true" />;
    case "blocked":
      return <AlertTriangle size={17} className="status-icon status-blocked" aria-hidden="true" />;
    case "failed":
      return <XCircle size={17} className="status-icon status-failed" aria-hidden="true" />;
    case "canceled":
      return <XCircle size={17} className="status-icon status-canceled" aria-hidden="true" />;
    default:
      return <span className="status-dot" aria-hidden="true" />;
  }
}

function groupSubtitle(source: PlanSource, hasPlan: boolean, planning: boolean, hasDestination: boolean): string {
  if (!hasDestination) return source.kind === "folder" ? "Folder" : "File";
  if (!hasPlan) return planning ? "Reading folder…" : "Waiting for plan";
  if (source.error) return source.kind === "folder" ? "Folder" : "File";
  const kind = source.kind === "folder" ? "Folder" : "File";
  const parts: string[] = [];
  if (source.planned > 0) parts.push(`${source.planned} to convert`);
  if (source.skipped > 0) parts.push(`${source.skipped} skipped`);
  if (source.blocked > 0) parts.push(`${source.blocked} blocked`);
  if (parts.length === 0) parts.push("No supported audio");
  return `${kind} · ${parts.join(" · ")}`;
}


const EMPTY_ENTRIES: PlanEntry[] = [];

interface QueueRowProps {
  entry: PlanEntry;
  result: RowResult | undefined;
  jobActive: boolean;
  jobFinished: boolean;
}

/** One queue row, memoized so a progress event only re-renders its own file. */
const QueueRow = memo(function QueueRow({
  entry,
  result,
  jobActive,
  jobFinished,
}: QueueRowProps) {
  const state = result?.state ?? entry.status;
  const label = rowLabel(state, {
    jobActive,
    jobFinished,
    skippedPlan: entry.status === "skipped",
  });
  let secondary = entry.directory;
  let secondaryTone = "";
  if (result?.message) {
    secondary = result.message;
    secondaryTone = state === "failed" ? " is-error" : state === "blocked" ? " is-warning" : "";
  } else if (entry.status === "blocked" && entry.message) {
    secondary = entry.message;
    secondaryTone = " is-warning";
  } else if (entry.status === "skipped" && entry.message) {
    secondary = entry.message;
  } else if (state === "converted" && result?.outputBytes != null) {
    secondary = [formatBytes(result.outputBytes), entry.directory].filter(Boolean).join(" · ");
  }
  const output = entry.relativeOutput || "—";
  return (
    <div className={`queue-row row-grid state-${state}`} role="row">
      <div className="row-status-icon" role="cell">
        <StatusIcon state={state} />
      </div>
      <div className="row-source" role="cell" title={entry.relativeInput}>
        <div className="row-primary">{entry.name}</div>
        {secondary ? (
          <div className={`row-secondary ${secondaryTone}`} title={secondary}>
            {secondary}
          </div>
        ) : null}
      </div>
      <span className="row-arrow" aria-hidden="true">
        <ArrowRight size={13} strokeWidth={1.8} />
      </span>
      <div className="row-output" role="cell" title={entry.outputPath || entry.relativeOutput}>
        <div className="row-primary is-output">{output}</div>
      </div>
      <div className="row-state" role="cell">
        <span className={`status-text status-${state}`}>{label}</span>
      </div>
    </div>
  );
});

export const SourcesPane = memo(function SourcesPane({
  sources,
  destination,
  plan,
  planning,
  planError,
  locked,
  jobActive,
  jobFinished,
  rowResults,
  dragActive,
  onAddFiles,
  onAddFolder,
  onChooseDestination,
  onRemoveSource,
  onOpenPlanDetails,
}: SourcesPaneProps) {
  const hasSources = sources.length > 0;
  const hasDestination = Boolean(destination);
  const fallback = useMemo(() => fallbackSources(sources), [sources]);
  const groups = hasSources ? (plan?.sources ?? fallback) : [];
  const entriesBySource = useMemo(() => {
    const map = new Map<number, PlanEntry[]>();
    if (!plan) return map;
    for (const entry of plan.entries) {
      const list = map.get(entry.sourceIndex);
      if (list) list.push(entry);
      else map.set(entry.sourceIndex, [entry]);
    }
    return map;
  }, [plan]);
  const totalIssues = plan
    ? plan.counts.blocked + plan.sources.filter((source) => source.error).length
    : 0;
  const destParts = destination ? splitDestination(destination) : null;

  return (
    <section className={`sources-pane ${dragActive ? "is-dragging" : ""}`} aria-label="Sources and plan">
      <div className="sources-top">
        <div className="sources-title-row">
          <div className="sources-title">
            <h1>Sources</h1>
            {hasSources ? (
              <span className="count-pill" title="Queued files in the current plan">
                {plan ? plan.counts.total : sources.length}
              </span>
            ) : null}
            {planning && hasSources && hasDestination ? (
              <span className="updating-indicator" role="status">
                <LoaderCircle size={12} className="is-spinning" aria-hidden="true" />
                Updating plan
              </span>
            ) : null}
          </div>
          <div className="sources-actions">
            <button
              type="button"
              className="btn btn-secondary"
              onClick={onAddFiles}
              disabled={locked}
            >
              <FilePlus2 size={14} strokeWidth={2} aria-hidden="true" />
              Add Files…
            </button>
            <button
              type="button"
              className="btn btn-secondary"
              onClick={onAddFolder}
              disabled={locked}
            >
              <FolderPlus size={14} strokeWidth={2} aria-hidden="true" />
              Add Folder…
            </button>
          </div>
        </div>

        <div className="destination-row">
          <span className="destination-label" id="destination-label">
            Save to
          </span>
          <button
            type="button"
            className={`destination-button ${!destination ? "is-unset" : ""}`}
            onClick={onChooseDestination}
            disabled={locked}
            aria-labelledby="destination-label destination-value"
            title={destination ?? "Choose a destination folder"}
          >
            <Folder size={15} strokeWidth={2} aria-hidden="true" />
            {destParts ? (
              <span className="destination-value" id="destination-value">
                <span className="destination-name">{destParts.name}</span>
                {destParts.parent ? (
                  <span className="destination-parent">{destParts.parent}</span>
                ) : null}
              </span>
            ) : (
              <span className="destination-value" id="destination-value">
                <span className="destination-placeholder">Choose destination…</span>
              </span>
            )}
            <ChevronDown size={14} strokeWidth={2} className="destination-chevron" aria-hidden="true" />
          </button>
        </div>
      </div>

      {planError ? (
        <div className="banner banner-error" role="alert">
          <AlertCircle size={15} strokeWidth={2} aria-hidden="true" />
          <div className="banner-copy">
            <strong>Plan could not be updated</strong>
            <span>{planError}</span>
          </div>
        </div>
      ) : null}

      {plan && plan.blocking && !planError ? (
        <div className="banner banner-warning" role="status">
          <AlertTriangle size={15} strokeWidth={2} aria-hidden="true" />
          <div className="banner-copy">
            <strong>
              {totalIssues === 1 ? "1 item needs attention" : `${totalIssues} items need attention`}
            </strong>
            <span>Resolve the highlighted items to enable conversion.</span>
          </div>
          <button type="button" className="banner-action" onClick={onOpenPlanDetails}>
            Review
          </button>
        </div>
      ) : null}

      {hasSources && !hasDestination && !planError ? (
        <div className="banner banner-neutral" role="status">
          <Folder size={15} strokeWidth={2} aria-hidden="true" />
          <div className="banner-copy">
            <span>Choose a destination folder to see planned outputs and check for conflicts.</span>
          </div>
        </div>
      ) : null}

      {hasSources ? (
        <div className="queue-columns row-grid" role="row">
          <span aria-hidden="true" />
          <span className="column-label">Source</span>
          <span aria-hidden="true" />
          <span className="column-label">Output</span>
          <span className="column-label column-state">Status</span>
        </div>
      ) : null}

      <div className="queue-area">
        {!hasSources ? (
          <div className="empty-state">
            <div className="empty-illustration" aria-hidden="true">
              <ArrowDownToLine size={24} strokeWidth={1.8} />
            </div>
            <h2>Drop audio files or folders here</h2>
            <p>
              FLAC, WAV, AIFF, ALAC, and M4A. The same options and defaults as the{" "}
              <code>aac-convert</code> CLI.
            </p>
            <div className="empty-actions">
              <button
                type="button"
                className="btn btn-primary btn-large"
                onClick={onAddFiles}
                disabled={locked}
              >
                <FilePlus2 size={15} strokeWidth={2.1} aria-hidden="true" />
                Add Files…
              </button>
              <button
                type="button"
                className="btn btn-secondary btn-large"
                onClick={onAddFolder}
                disabled={locked}
              >
                <FolderPlus size={15} strokeWidth={2} aria-hidden="true" />
                Add Folder…
              </button>
            </div>
            <span className="empty-footnote">You can also drag files and folders from Finder</span>
          </div>
        ) : (
          <div className={`queue-scroll ${planning && hasDestination ? "is-updating" : ""}`}>
            {groups.map((group) => {
              const entries = entriesBySource.get(group.index) ?? EMPTY_ENTRIES;
              const isFolder = group.kind === "folder";
              return (
                <div className="source-group" key={`${group.index}:${group.path}`}>
                  <div className="group-header">
                    <div className="group-icon" aria-hidden="true">
                      {isFolder ? (
                        <FolderOpen size={16} strokeWidth={1.9} />
                      ) : (
                        <FileAudio size={16} strokeWidth={1.9} />
                      )}
                    </div>
                    <div className="group-copy">
                      <div className="group-title-line">
                        <span className="group-name" title={group.path}>
                          {group.name}
                        </span>
                        <span className={`group-meta ${group.blocked > 0 || group.error ? "is-warning" : ""}`}>
                          {groupSubtitle(group, Boolean(plan), planning, hasDestination)}
                        </span>
                      </div>
                      <div className="group-path" title={group.path}>
                        {group.path}
                      </div>
                    </div>
                    <button
                      type="button"
                      className="icon-button group-remove"
                      onClick={() => onRemoveSource(group.index)}
                      disabled={locked}
                      aria-label={`Remove ${group.name} from the queue`}
                      title="Remove from queue"
                    >
                      <X size={15} strokeWidth={2} aria-hidden="true" />
                    </button>
                  </div>

                  {group.error ? (
                    <div className="group-error" role="alert">
                      <AlertTriangle size={14} strokeWidth={2} aria-hidden="true" />
                      <span>{group.error}</span>
                    </div>
                  ) : null}

                  {entries.length > 0 ? (
                    <div role="rowgroup">
                      {entries.map((entry) => (
                        <QueueRow
                          key={entry.id}
                          entry={entry}
                          result={rowResults[entry.id]}
                          jobActive={jobActive}
                          jobFinished={jobFinished}
                        />
                      ))}
                    </div>
                  ) : null}
                </div>
              );
            })}
          </div>
        )}

        {dragActive ? (
          <div className="drag-overlay" aria-hidden="true">
            <div className="drag-overlay-card">
              <ArrowDownToLine size={24} strokeWidth={1.8} />
              <span>Drop to add to the queue</span>
            </div>
          </div>
        ) : null}
      </div>
    </section>
  );
});

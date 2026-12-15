import type { GuiSettings, LogDetail, LogEntry, PlanResponse } from "./types";

/** Compact description of the resolved conversion for the action bar. */
export function describeSettings(settings: GuiSettings): string {
  const format = settings.format === "m4a" ? "M4A" : "ADTS";
  const quality =
    settings.rateMode === "vbr"
      ? `VBR-${settings.vbrProfile}`
      : `${settings.bitrateKbps} kbps CBR`;
  const engine = settings.engine === "fpe" ? "FPE" : "Q31";
  return `${format} · ${quality} · ${engine}`;
}

/**
 * Settings that actually change the planned rows (file mapping, discovery, and
 * existing-output handling). Encoding-only settings must not trigger a new
 * filesystem scan when edited.
 */
export function planInputsKey(settings: GuiSettings): string {
  return `${settings.format}|${settings.recursive}|${settings.skipExisting}`;
}

/** Filter activity-log lines by the saved log-detail choice. */
export function filterLogs(logs: LogEntry[], detail: LogDetail): LogEntry[] {
  switch (detail) {
    case "detailed":
      return logs;
    case "quiet":
      return logs.filter((entry) => entry.level === "error");
    default:
      return logs.filter((entry) => entry.level !== "detail");
  }
}

/** Human file size with binary units; dashes for missing values. */
export function formatBytes(bytes: number | null | undefined): string {
  if (bytes == null || !Number.isFinite(bytes)) return "—";
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value >= 10 ? value.toFixed(0) : value.toFixed(1)} ${units[unit]}`;
}

/** Whether the checked error is a backend rejection rather than a crash. */
export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  try {
    return JSON.stringify(error);
  } catch {
    return "Something went wrong.";
  }
}

/** Human summary of a queue plan for the action bar. */
export interface PlanSummary {
  tone: "neutral" | "warning" | "error" | "muted";
  text: string;
  detail: string | null;
}

export function summarizePlan(plan: PlanResponse | null, planning: boolean, error: string | null): PlanSummary {
  if (error) return { tone: "error", text: "Plan could not be updated", detail: error };
  if (!plan) return { tone: "muted", text: planning ? "Updating plan…" : "Choose a destination folder.", detail: null };
  if (plan.blocking) {
    const issues = plan.counts.blocked + plan.sources.filter((source) => source.error).length;
    return {
      tone: "warning",
      text: issues === 1 ? "1 item needs attention" : `${issues} items need attention`,
      detail: plan.counts.planned > 0 ? `${plan.counts.planned} ready to convert` : "Conversion is paused",
    };
  }
  if (plan.counts.planned === 0 && plan.counts.skipped > 0) {
    return { tone: "muted", text: "Everything is already up to date", detail: `${plan.counts.skipped} skipped` };
  }
  const parts = [`${plan.counts.planned} ${plan.counts.planned === 1 ? "file" : "files"} to convert`];
  if (plan.counts.skipped > 0) parts.push(`${plan.counts.skipped} skipped`);
  return { tone: "neutral", text: parts.join(" · "), detail: null };
}

/** Label for one queue row in its current lifecycle state. */
export function rowLabel(
  state: string,
  options: { jobActive: boolean; jobFinished: boolean; skippedPlan: boolean },
): string {
  switch (state) {
    case "planned":
      if (options.jobFinished) return "Not started";
      return options.jobActive ? "Waiting" : "Ready";
    case "skipped":
      return "Skipped";
    case "blocked":
      return "Needs attention";
    case "encoding":
      return "Encoding…";
    case "converted":
      return "Converted";
    case "failed":
      return "Failed";
    case "canceled":
      return "Canceled";
    default:
      return state;
  }
}

/** Row state after considering the live overlay and the plan baseline. */
export function effectiveRowState(
  plannedStatus: string,
  liveState: string | undefined,
): string {
  return liveState ?? plannedStatus;
}

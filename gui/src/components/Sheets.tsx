import {
  AlertTriangle,
  CheckCircle2,
  Copy,
  FileText,
  LogOut,
  TriangleAlert,
  X,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { filterLogs } from "../lib";
import type { LogDetail, LogEntry, PlanResponse } from "../types";
import { Segmented } from "./Controls";

interface SheetProps {
  title: string;
  subtitle?: string;
  onClose: () => void;
  children: ReactNode;
  footer?: ReactNode;
  size?: "md" | "lg";
  labelledBy?: string;
}

function Sheet({ title, subtitle, onClose, children, footer, size = "md", labelledBy }: SheetProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = labelledBy ?? "sheet-title";
  useEffect(() => {
    const dialog = ref.current;
    if (dialog && !dialog.open) dialog.showModal();
    return () => {
      if (dialog?.open) dialog.close();
    };
  }, []);
  return (
    <dialog
      ref={ref}
      className={`sheet sheet-${size}`}
      aria-labelledby={titleId}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div className="sheet-panel">
        <header className="sheet-header">
          <div>
            <h2 id={titleId}>{title}</h2>
            {subtitle ? <p>{subtitle}</p> : null}
          </div>
          <button
            type="button"
            className="icon-button"
            onClick={onClose}
            aria-label="Close"
            title="Close"
          >
            <X size={16} strokeWidth={2} aria-hidden="true" />
          </button>
        </header>
        <div className="sheet-body">{children}</div>
        {footer ? <footer className="sheet-footer">{footer}</footer> : null}
      </div>
    </dialog>
  );
}

interface PlanDetailsProps {
  plan: PlanResponse;
  onClose: () => void;
}

export function PlanDetailsSheet({ plan, onClose }: PlanDetailsProps) {
  const sourceNames = new Map<number, string>();
  for (const source of plan.sources) sourceNames.set(source.index, source.name);
  const sourceErrors = plan.sources.filter((source) => source.error);
  const blocked = plan.entries.filter((entry) => entry.status === "blocked");
  const issueCount = sourceErrors.length + blocked.length;

  return (
    <Sheet
      title="Plan details"
      subtitle={`${plan.destinationPath}`}
      onClose={onClose}
      footer={
        <button type="button" className="btn btn-primary" onClick={onClose}>
          Close
        </button>
      }
    >
      {issueCount === 0 && plan.ignored.length === 0 ? (
        <div className="sheet-empty">
          <CheckCircle2 size={24} strokeWidth={1.7} aria-hidden="true" />
          <div>
            <strong>No plan issues</strong>
            <p>Every queued file is ready or intentionally skipped. No entries were ignored.</p>
          </div>
        </div>
      ) : null}

      {issueCount > 0 ? (
        <section className="detail-section" aria-label="Plan issues">
          <h3>
            Needs attention
            <span className="section-count">{issueCount}</span>
          </h3>
          <ul className="issue-list">
            {sourceErrors.map((source) => (
              <li key={`source-${source.index}`}>
                <AlertTriangle size={15} strokeWidth={2} className="issue-icon" aria-hidden="true" />
                <div>
                  <div className="issue-title">{source.name}</div>
                  <div className="issue-message">{source.error}</div>
                  <div className="issue-meta">{source.path}</div>
                </div>
              </li>
            ))}
            {blocked.map((entry) => (
              <li key={entry.id}>
                <AlertTriangle size={15} strokeWidth={2} className="issue-icon" aria-hidden="true" />
                <div>
                  <div className="issue-title">{entry.name}</div>
                  <div className="issue-message">{entry.message ?? "This entry cannot be converted."}</div>
                  <div className="issue-meta">
                    {entry.relativeInput}
                    {entry.outputPath ? ` → ${entry.outputPath}` : ""}
                  </div>
                </div>
              </li>
            ))}
          </ul>
        </section>
      ) : null}

      {plan.ignored.length > 0 ? (
        <section className="detail-section" aria-label="Ignored entries">
          <h3>
            Not included
            <span className="section-count">{plan.ignored.length}</span>
          </h3>
          <p className="detail-note">
            Entries in queued folders that are not supported inputs. They are skipped by design.
          </p>
          <ul className="ignored-list">
            {plan.ignored.map((item, index) => (
              <li key={`${item.sourceIndex}:${item.path}:${index}`}>
                <FileText size={14} strokeWidth={1.9} aria-hidden="true" />
                <div>
                  <div className="ignored-path">{item.path}</div>
                  <div className="issue-meta">
                    {sourceNames.get(item.sourceIndex) ?? "Source"} · {item.reason}
                  </div>
                </div>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </Sheet>
  );
}

interface ActivityLogProps {
  logs: LogEntry[];
  detail: LogDetail;
  onChangeDetail: (detail: LogDetail) => void;
  onClose: () => void;
}

export function ActivityLogSheet({ logs, detail, onChangeDetail, onClose }: ActivityLogProps) {
  const visible = useMemo(() => filterLogs(logs, detail), [logs, detail]);
  const [copied, setCopied] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const element = scrollRef.current;
    if (element) element.scrollTop = element.scrollHeight;
  }, [visible.length, detail]);

  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(false), 1600);
    return () => window.clearTimeout(timer);
  }, [copied]);

  const copyAll = async () => {
    const text = visible
      .map(
        (entry) =>
          `${new Date(entry.at).toLocaleTimeString()}  ${entry.level.toUpperCase()}  ${entry.message}`,
      )
      .join("\n");
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  };

  return (
    <Sheet
      title="Activity log"
      subtitle="Events from planning and conversion in this session"
      onClose={onClose}
      size="lg"
      footer={
        <button type="button" className="btn btn-primary" onClick={onClose}>
          Close
        </button>
      }
    >
      <div className="log-toolbar">
        <div className="log-detail-control">
          <span className="log-toolbar-label">Log detail</span>
          <Segmented
            ariaLabel="Log detail"
            value={detail}
            options={[
              { value: "normal", label: "Normal" },
              { value: "detailed", label: "Detailed" },
              { value: "quiet", label: "Errors only" },
            ]}
            onChange={(next) => onChangeDetail(next)}
          />
        </div>
        <button
          type="button"
          className="btn btn-secondary btn-small"
          onClick={copyAll}
          disabled={visible.length === 0}
        >
          <Copy size={13} strokeWidth={2} aria-hidden="true" />
          {copied ? "Copied" : "Copy"}
        </button>
      </div>

      <div className="log-view" ref={scrollRef} tabIndex={0} aria-label="Activity log entries">
        {visible.length === 0 ? (
          <div className="log-empty">
            {logs.length === 0
              ? "No activity yet. Planning notes and conversion events will appear here."
              : "No log entries match this detail level."}
          </div>
        ) : (
          visible.map((entry) => (
            <div className={`log-line level-${entry.level}`} key={entry.id}>
              <span className="log-time">{new Date(entry.at).toLocaleTimeString()}</span>
              <span className="log-message">{entry.message}</span>
            </div>
          ))
        )}
      </div>
    </Sheet>
  );
}

interface QuitConfirmProps {
  stopping: boolean;
  onKeep: () => void;
  onStopAndQuit: () => void;
}

export function QuitConfirmSheet({ stopping, onKeep, onStopAndQuit }: QuitConfirmProps) {
  return (
    <Sheet
      title="Conversion in progress"
      subtitle="Ferrite is still converting files."
      onClose={onKeep}
      labelledBy="quit-title"
      footer={
        <>
          <button
            type="button"
            className="btn btn-secondary"
            onClick={onStopAndQuit}
            disabled={stopping}
          >
            <LogOut size={14} strokeWidth={2} aria-hidden="true" />
            {stopping ? "Stopping…" : "Stop and Quit"}
          </button>
          <button type="button" className="btn btn-primary" onClick={onKeep} disabled={stopping}>
            Keep Converting
          </button>
        </>
      }
    >
      <div className="confirm-body">
        <div className="confirm-icon" aria-hidden="true">
          <TriangleAlert size={22} strokeWidth={1.9} />
        </div>
        <div>
          <p>
            If you quit now, Ferrite stops after the files currently being encoded. Already
            completed files stay saved; files that have not started will not be converted.
          </p>
          <p className="confirm-note">The files being written are never published half-finished.</p>
        </div>
      </div>
    </Sheet>
  );
}

interface MessageSheetProps {
  title: string;
  message: string;
  onClose: () => void;
}

export function MessageSheet({ title, message, onClose }: MessageSheetProps) {
  return (
    <Sheet
      title={title}
      onClose={onClose}
      labelledBy="message-title"
      footer={
        <button type="button" className="btn btn-primary" onClick={onClose}>
          OK
        </button>
      }
    >
      <p className="message-sheet-copy">{message}</p>
    </Sheet>
  );
}

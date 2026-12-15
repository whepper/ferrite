export type FormatDto = "m4a" | "adts";
export type RateMode = "vbr" | "bitrate";
export type Engine = "fpe" | "q31";
export type CoverArt = "embedded" | "external" | "both";
export type Dither = "tpdf" | "none";
export type Resample = "off" | "auto" | "44100" | "48000";
export type JobsMode = "auto" | "custom";
export type LogDetail = "normal" | "detailed" | "quiet";

export interface GuiSettings {
  format: FormatDto;
  rateMode: RateMode;
  vbrProfile: number;
  bitrateKbps: number;
  engine: Engine;
  usePerceptual: boolean;
  tonality: number;
  ath: boolean;
  athLref: number;
  writeTags: boolean;
  coverArt: CoverArt;
  dither: Dither;
  resample: Resample;
  recursive: boolean;
  skipExisting: boolean;
  jobsMode: JobsMode;
  jobs: number;
  logDetail: LogDetail;
}

export interface Bootstrap {
  settings: GuiSettings;
  defaults: GuiSettings;
  destination: string | null;
  defaultJobs: number;
  version: string;
  warning: string | null;
}

export type PlanStatus = "planned" | "skipped" | "blocked";
export type SourceKind = "file" | "folder";

export interface PlanSource {
  index: number;
  path: string;
  name: string;
  kind: SourceKind;
  planned: number;
  skipped: number;
  blocked: number;
  error: string | null;
}

export interface PlanEntry {
  id: string;
  sourceIndex: number;
  name: string;
  directory: string;
  relativeInput: string;
  relativeOutput: string;
  outputPath: string;
  status: PlanStatus;
  message: string | null;
}

export interface PlanIgnored {
  sourceIndex: number;
  path: string;
  reason: string;
}

export interface PlanCounts {
  total: number;
  planned: number;
  skipped: number;
  blocked: number;
  ignored: number;
}

export interface PlanResponse {
  sources: PlanSource[];
  entries: PlanEntry[];
  ignored: PlanIgnored[];
  counts: PlanCounts;
  blocking: boolean;
  destinationPath: string;
}

export type RowState =
  | "planned"
  | "encoding"
  | "converted"
  | "skipped"
  | "blocked"
  | "failed"
  | "canceled";

export interface RowResult {
  state: Exclude<RowState, "planned">;
  message: string | null;
  outputBytes: number | null;
}

export type LogLevel = "info" | "detail" | "error";

export interface LogEntry {
  id: number;
  at: number;
  level: LogLevel;
  message: string;
}

export type StageName = "preparing" | "encoding";
export type JobPhase = "idle" | "starting" | "running" | "finished";

export interface StageState {
  stage: StageName;
  message: string;
  completed: number | null;
  total: number | null;
}

export type JobEvent =
  | {
      type: "stage";
      jobId: string;
      stage: StageName;
      message: string;
      completed: number | null;
      total: number | null;
    }
  | { type: "fileStarted"; jobId: string; entryId: string }
  | {
      type: "fileFinished";
      jobId: string;
      entryId: string;
      status: "converted" | "skipped" | "failed" | "canceled";
      message: string | null;
      outputBytes: number | null;
    }
  | {
      type: "finished";
      jobId: string;
      status: "completed" | "canceled" | "failed";
      converted: number;
      skipped: number;
      failed: number;
      canceled: number;
      outputPaths: string[];
      durationMs: number;
      error: string | null;
    }
  | { type: "log"; jobId: string; level: LogLevel; message: string };

export interface FinishedState {
  jobId: string;
  status: "completed" | "canceled" | "failed";
  converted: number;
  skipped: number;
  failed: number;
  canceled: number;
  outputPaths: string[];
  durationMs: number;
  error: string | null;
  destination: string | null;
}

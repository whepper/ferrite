import { describe, expect, it } from "vitest";
import {
  describeSettings,
  filterLogs,
  formatBytes,
  planInputsKey,
  summarizePlan,
} from "./lib";
import type { GuiSettings, LogEntry, PlanResponse } from "./types";

const defaults: GuiSettings = {
  format: "m4a",
  rateMode: "vbr",
  vbrProfile: 6,
  bitrateKbps: 128,
  engine: "fpe",
  // OD-42 (2026-12-18): both perceptual models off by default (superseded
  // OD-38 fixture values: usePerceptual true, tonality 1, ath true).
  usePerceptual: false,
  tonality: 0,
  ath: false,
  athLref: 96,
  writeTags: true,
  coverArt: "embedded",
  dither: "tpdf",
  resample: "auto",
  recursive: true,
  skipExisting: false,
  jobsMode: "auto",
  jobs: 8,
  logDetail: "normal",
};

function plan(overrides: Partial<PlanResponse> = {}): PlanResponse {
  return {
    sources: [],
    entries: [],
    ignored: [],
    counts: { total: 2, planned: 2, skipped: 0, blocked: 0, ignored: 0 },
    blocking: false,
    destinationPath: "/tmp/out",
    ...overrides,
  };
}

describe("describeSettings", () => {
  it("uses compact labels for defaults and alternatives", () => {
    expect(describeSettings(defaults)).toBe("M4A · VBR-6 · FPE");
    expect(
      describeSettings({
        ...defaults,
        format: "adts",
        rateMode: "bitrate",
        bitrateKbps: 192,
        engine: "q31",
      }),
    ).toBe("ADTS · 192 kbps CBR · Q31");
  });
});

describe("planInputsKey", () => {
  it("changes only for mapping, discovery, and existing-output settings", () => {
    const base = planInputsKey(defaults);
    expect(
      planInputsKey({
        ...defaults,
        vbrProfile: 2,
        rateMode: "bitrate",
        bitrateKbps: 192,
        engine: "q31",
        usePerceptual: false,
        tonality: 0.25,
        ath: false,
        athLref: 84,
        writeTags: false,
        coverArt: "both",
        dither: "none",
        resample: "off",
        jobsMode: "custom",
        jobs: 2,
        logDetail: "detailed",
      }),
    ).toBe(base);
    expect(planInputsKey({ ...defaults, format: "adts" })).not.toBe(base);
    expect(planInputsKey({ ...defaults, recursive: false })).not.toBe(base);
    expect(planInputsKey({ ...defaults, skipExisting: true })).not.toBe(base);
  });
});

describe("filterLogs", () => {
  const logs: LogEntry[] = [
    { id: 1, at: 0, level: "detail", message: "detail" },
    { id: 2, at: 1, level: "info", message: "info" },
    { id: 3, at: 2, level: "error", message: "error" },
  ];
  it("honours normal, detailed, and quiet", () => {
    expect(filterLogs(logs, "normal").map((entry) => entry.level)).toEqual(["info", "error"]);
    expect(filterLogs(logs, "detailed")).toHaveLength(3);
    expect(filterLogs(logs, "quiet").map((entry) => entry.level)).toEqual(["error"]);
  });
});

describe("formatBytes", () => {
  it("uses binary units and handles missing values", () => {
    expect(formatBytes(null)).toBe("—");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1024)).toBe("1.0 KB");
    expect(formatBytes(12 * 1024 * 1024)).toBe("12 MB");
  });
});

describe("summarizePlan", () => {
  it("reports ready counts, blocking issues, and up-to-date queues", () => {
    expect(summarizePlan(plan(), false, null)).toMatchObject({
      tone: "neutral",
      text: "2 files to convert",
    });
    expect(summarizePlan(plan({ blocking: true, counts: { total: 2, planned: 1, skipped: 0, blocked: 1, ignored: 0 } }), false, null)).toMatchObject({
      tone: "warning",
      text: "1 item needs attention",
      detail: "1 ready to convert",
    });
    expect(summarizePlan(plan({ counts: { total: 2, planned: 0, skipped: 2, blocked: 0, ignored: 0 } }), false, null)).toMatchObject({
      tone: "muted",
      text: "Everything is already up to date",
    });
  });

  it("surfaces errors and missing plans", () => {
    expect(summarizePlan(null, false, null).text).toBe("Choose a destination folder.");
    expect(summarizePlan(null, true, null).text).toBe("Updating plan…");
    expect(summarizePlan(null, false, "boom")).toMatchObject({ tone: "error", detail: "boom" });
  });
});

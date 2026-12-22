#!/usr/bin/env python3
"""Print one trace frame with per-window pre-echo clamp details."""
import json, sys

path, frame = sys.argv[1], int(sys.argv[2])
rows = [json.loads(l) for l in open(path)]
r = rows[frame]
print("frame", frame, "seq", r["seqs"], "prev", r["prev_seqs"],
      "gain", r["gain_init"], "->", r["gain_final"],
      "npass", r["npass"], "iters", [p["iterations"] for p in r["passes"]],
      "dyn", r["used_dyn_bits"], "/", r["el_cap_bits"], r["cap_utilization_pct"], "%",
      "maxq", r["maxq_final_overall"], "crash", r["crash_max"],
      "exit", r["exit_reason"])
print("pe", "no_red", r["pe_no_red_pe"], "granted", r["pe_granted"],
      "corr", r["pe_granted_corr"], "vbr", r["vbr_thr_red"])
for w in r["preecho_windows"]:
    print(" w", w["w"], "nwin", w["nwin"], "seq", w["seq"], "short", w["short"],
          "enabled_at_control", w["enabled_at_control"], "reset_before", w["reset_before"],
          "reset_after", w["reset_after"], "clamped", w["bands_clamped"],
          "max_db", round(w["max_db"], 2), "mean_db", round(w["mean_db"], 2))

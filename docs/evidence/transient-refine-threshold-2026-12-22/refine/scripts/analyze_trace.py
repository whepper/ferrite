#!/usr/bin/env python3
"""Summarize raw JSONL frame traces into trace JSON + compact summary."""
import json, os, sys

SCR = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-refine-exp"
RAW = os.path.join(SCR, "work", "trace-raw")
OUT = os.path.join(SCR, "work", "trace")
os.makedirs(OUT, exist_ok=True)


def load(name):
    return [json.loads(l) for l in open(os.path.join(RAW, name + ".jsonl"))]


def brief(r):
    p = r["passes"][-1] if r["passes"] else {}
    return {
        "frame": r["frame"],
        "seqs": r["seqs"],
        "prev_seqs": r["prev_seqs"],
        "gain_init": r["gain_init"],
        "gain_final": r["gain_final"],
        "npass": r["npass"],
        "iterations_final": r["iterations_final"],
        "iterations_per_pass": [x["iterations"] for x in r["passes"]],
        "gains_per_pass": [x["gains"] for x in r["passes"]],
        "el_dyn": r["used_dyn_bits"],
        "el_cap_bits": r["el_cap_bits"],
        "cap_utilization_pct": r["cap_utilization_pct"],
        "total_avail": r["total_avail"],
        "total_bits": r["total_bits"],
        "el_granted": r["el_granted"],
        "maxq_final": r["maxq_final"],
        "maxq_final_overall": r["maxq_final_overall"],
        "pe_no_red_pe": r["pe_no_red_pe"],
        "pe_granted": r["pe_granted"],
        "pe_granted_corr": r["pe_granted_corr"],
        "pe_correction_m": r["pe_correction_m"],
        "pe_correction_e": r["pe_correction_e"],
        "exit_reason": r["exit_reason"],
        "crash_max": r["crash_max"],
        "preecho_windows": r["preecho_windows"],
        "vbr_thr_red": r["vbr_thr_red"],
        "qc_exit": r["qc_exit"],
    }


def main():
    all_summary = {}
    for name in ["burst", "castanet", "quiet50", "stereo"]:
        rows = load(name)
        # full trace JSON
        with open(os.path.join(OUT, name + "-trace.json"), "w") as f:
            json.dump(rows, f, indent=1)
        seq_counts = {}
        for r in rows:
            s = r["seqs"][0]
            seq_counts[str(s)] = seq_counts.get(str(s), 0) + 1
        interesting = []
        for r in rows:
            s0 = r["seqs"][0]
            is_on = False
            if name in ("burst", "quiet50"):
                is_on = 8 <= r["frame"] <= 16 or s0 != 0
            else:
                is_on = (s0 != 0 or r["npass"] > 1 or r["gain_init"] != r["gain_final"]
                         or r["crash_max"] != -1 or any(w["bands_clamped"] > 0 for w in r["preecho_windows"]))
            if is_on:
                interesting.append(brief(r))
        # aggregate stats
        n_frames = len(rows)
        npass1 = sum(1 for r in rows if r["npass"] == 1)
        capped = [r for r in rows if r["used_dyn_bits"] * 100 >= 90 * r["el_cap_bits"]]
        short_rows = [r for r in rows if r["seqs"][0] == 2]
        start_rows = [r for r in rows if r["seqs"][0] == 1]
        stop_rows = [r for r in rows if r["seqs"][0] == 3]
        short_clamp = []
        for r in short_rows:
            for w in r["preecho_windows"]:
                short_clamp.append(w["bands_clamped"])
        all_summary[name] = {
            "frames": n_frames,
            "seq_counts": seq_counts,
            "npass1_frames": npass1,
            "frames_ge_90pct_cap": [
                {"frame": r["frame"], "seq": r["seqs"][0], "used_dyn": r["used_dyn_bits"],
                 "cap": r["el_cap_bits"], "pct": r["cap_utilization_pct"],
                 "gain_init": r["gain_init"], "gain_final": r["gain_final"],
                 "iterations": [x["iterations"] for x in r["passes"]],
                 "exit_reason": r["exit_reason"]}
                for r in capped
            ],
            "start_frames": [r["frame"] for r in start_rows],
            "short_frames": [r["frame"] for r in short_rows],
            "stop_frames": [r["frame"] for r in stop_rows],
            "short_preecho_bands_clamped_min_max": [min(short_clamp), max(short_clamp)] if short_clamp else None,
            "interesting_frames": interesting,
        }
        print(f"=== {name}: frames={n_frames} seq={seq_counts} npass1={npass1} "
              f"ge90pct={len(capped)} start={len(start_rows)} short={len(short_rows)} stop={len(stop_rows)}")
        if name in ("burst", "quiet50"):
            for r in interesting:
                print(f" f={r['frame']:3d} seq={r['seqs']} prev={r['prev_seqs']} "
                      f"g={r['gain_init']}->{r['gain_final']} npass={r['npass']} "
                      f"it={r['iterations_per_pass']} el_dyn={r['el_dyn']}/{r['el_cap_bits']} "
                      f"({r['cap_utilization_pct']}%) maxq={r['maxq_final_overall']} "
                      f"pe_no_red={r['pe_no_red_pe']} gpe={r['pe_granted']} "
                      f"gpec={r['pe_granted_corr']} exit={r['exit_reason']} "
                      f"clamp={[(w['reset_before'], w['enabled_at_control'], w['reset_after'], w['bands_clamped'], round(w['max_db'],1)) for w in r['preecho_windows'][:2]]} "
                      f"vbrred={[(v['bands_reduced'], round(v['min_delta_ld'],2), round(v['mean_delta_ld'],3)) for v in r['vbr_thr_red']]}")
        else:
            for r in interesting[:40]:
                print(f" f={r['frame']:3d} seq={r['seqs']} prev={r['prev_seqs']} "
                      f"g={r['gain_init']}->{r['gain_final']} npass={r['npass']} "
                      f"it={r['iterations_per_pass']} el_dyn={r['el_dyn']}/{r['el_cap_bits']} "
                      f"({r['cap_utilization_pct']}%) maxq={r['maxq_final_overall']} "
                      f"gpe={r['pe_granted']} gpec={r['pe_granted_corr']} exit={r['exit_reason']} "
                      f"crash={r['crash_max']} clamps={[w['bands_clamped'] for w in r['preecho_windows'][:2]]} "
                      f"maxdb={[round(w['max_db'],1) for w in r['preecho_windows'][:2]]}")
            if len(interesting) > 40:
                print(f" ... ({len(interesting)} interesting frames; see trace JSON)")
        # attach top-level preecho stats for all windows
        pw_reset_disabled = sum(1 for r in rows for w in r["preecho_windows"] if not w["enabled_at_control"])
        pw_reset_after = sum(1 for r in rows for w in r["preecho_windows"] if w["reset_after"])
        pw_clamped = sum(1 for r in rows for w in r["preecho_windows"] if w["bands_clamped"] > 0)
        all_summary[name]["preecho_windows_total"] = sum(len(r["preecho_windows"]) for r in rows)
        all_summary[name]["preecho_windows_disabled_at_control"] = pw_reset_disabled
        all_summary[name]["preecho_windows_reset_after"] = pw_reset_after
        all_summary[name]["preecho_windows_with_clamps"] = pw_clamped
    with open(os.path.join(OUT, "trace-summary.json"), "w") as f:
        json.dump(all_summary, f, indent=2)
    print("wrote", os.path.join(OUT, "trace-summary.json"))


if __name__ == "__main__":
    main()

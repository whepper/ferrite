#!/usr/bin/env python3
"""Analyze trace JSONL for a tag: save full trace JSONs and print/extract
threshold and coded-band numbers for burst/castanet pre-attack frames and
all crash counts. Usage: python3 analyze_trace.py <tag>
"""
import json, os, sys

SCR = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-threshold-exp"


def load(tag, name):
    p = os.path.join(SCR, "work", "trace-" + tag, name + ".jsonl")
    if not os.path.exists(p):
        return []
    return [json.loads(l) for l in open(p)]


def frame_brief(r):
    return {
        "frame": r["frame"],
        "seqs": r["seqs"],
        "prev_seqs": r["prev_seqs"],
        "groupings": r["groupings"],
        "gain_init": r["gain_init"],
        "gain_final": r["gain_final"],
        "npass": r["npass"],
        "used_dyn_bits": r["used_dyn_bits"],
        "maxq_overall": r["maxq_overall"],
        "crash_max": r["crash_max"],
        "preecho_windows": r["preecho_windows"],
        "vbr_thr_red": r["vbr_thr_red"],
        "s4": r["s4"],
    }


def summarize_signal(tag, name):
    rows = load(tag, name)
    if not rows:
        return {"valid": False}
    crashes = [r["frame"] for r in rows if r.get("crash_max", -1) != -1]
    out = {
        "valid": True,
        "frames": len(rows),
        "crash_frames": crashes,
        "crash_frame_count": len(crashes),
        "seq_counts": {},
        "start_frames": [],
        "short_frames": [],
        "stop_frames": [],
        "payload_summary": {},
    }
    for r in rows:
        s = str(r["seqs"][0])
        out["seq_counts"][s] = out["seq_counts"].get(s, 0) + 1
        if r["seqs"][0] == 1:
            out["start_frames"].append(r["frame"])
        elif r["seqs"][0] == 2:
            out["short_frames"].append(r["frame"])
        elif r["seqs"][0] == 3:
            out["stop_frames"].append(r["frame"])
    # Attack detail: Start+Short+Stop frames around each attack; keep full
    # brief records for every Start/Short/Stop plus the 3 preceding Long frames.
    want = set()
    for f in out["start_frames"] + out["short_frames"] + out["stop_frames"]:
        want.update([f - 2, f - 1, f, f + 1])
    if name in ("burst", "quiet50"):
        want.update(range(0, min(18, len(rows))))
    out["attack_frames"] = [frame_brief(r) for r in rows if r["frame"] in want]
    # threshold/coded-band aggregate over pre-attack Long frames (silence-ish,
    # frames preceding Start by 1..3) and attack Short frames.
    short_rows = [r for r in rows if r["seqs"][0] == 2]
    start_rows = [r for r in rows if r["seqs"][0] == 1]
    long_pre = [r for r in rows if r["seqs"][0] == 0 and r["s4"] and any(r["s4"][0]["nonzero_lines"] > 0 for _ in [0])]
    def avg(vals):
        vals = [v for v in vals if v is not None]
        return sum(vals) / len(vals) if vals else None
    short_agg = []
    for r in short_rows[:12]:
        pe = r["preecho_windows"]
        v = r["vbr_thr_red"][0] if r["vbr_thr_red"] else {}
        s4 = r["s4"][0] if r["s4"] else {}
        short_agg.append({
            "frame": r["frame"],
            "groupings": r["groupings"],
            "pre_windows": [w["w"] for w in pe if w["w"] < len(pe) - 1],
            "pe_bands_clamped": [w["bands_clamped"] for w in pe],
            "pre_mean_ld": [round(w["pre_mean_ld"], 5) for w in pe],
            "post_mean_ld": [round(w["post_mean_ld"], 5) for w in pe],
            "mean_pre_ld_all": round(avg([w["pre_mean_ld"] for w in pe]), 5) if pe else None,
            "mean_post_ld_all": round(avg([w["post_mean_ld"] for w in pe]), 5) if pe else None,
            "vbr_bands_lifted": v.get("bands_lifted"),
            "vbr_bands_lowered": v.get("bands_lowered"),
            "vbr_min_snr_bound_hits": v.get("min_snr_bound_hits"),
            "vbr_pre_mean_ld": round(v.get("pre_mean_ld", 0), 5),
            "vbr_final_mean_ld": round(v.get("final_mean_ld", 0), 5),
            "coded_bands": s4.get("coded_bands"),
            "nonzero_lines": s4.get("nonzero_lines"),
            "group_coded_bands": s4.get("group_coded_bands"),
            "s4_gain": s4.get("global_gain"),
            "used_dyn_bits": r["used_dyn_bits"],
        })
    out["short_attack_aggregate"] = short_agg
    start_agg = []
    for r in start_rows[:4]:
        pe = r["preecho_windows"]
        v = r["vbr_thr_red"][0] if r["vbr_thr_red"] else {}
        s4 = r["s4"][0] if r["s4"] else {}
        start_agg.append({
            "frame": r["frame"],
            "groupings": r["groupings"],
            "pre_mean_ld": [round(w["pre_mean_ld"], 5) for w in pe],
            "post_mean_ld": [round(w["post_mean_ld"], 5) for w in pe],
            "pe_bands_clamped": [w["bands_clamped"] for w in pe],
            "vbr_final_mean_ld": round(v.get("final_mean_ld", 0), 5),
            "coded_bands": s4.get("coded_bands"),
            "nonzero_lines": s4.get("nonzero_lines"),
        })
    out["start_aggregate"] = start_agg
    return out


def main():
    tag = sys.argv[1]
    out = {"tag": tag, "signals": {}}
    os.makedirs(os.path.join(SCR, "results", "trace"), exist_ok=True)
    for name in ["burst", "castanet", "quiet50", "stereo"]:
        rows = load(tag, name)
        out["signals"][name] = summarize_signal(tag, name)
        if rows:
            with open(os.path.join(SCR, "results", "trace", "%s-%s-trace.json" % (tag, name)), "w") as f:
                json.dump([frame_brief(r) for r in rows], f)
    outp = os.path.join(SCR, "results", "trace-%s-analysis.json" % tag)
    with open(outp, "w") as f:
        json.dump(out, f, indent=2)
    print("wrote", outp)
    for name in ["burst", "castanet", "quiet50", "stereo"]:
        s = out["signals"][name]
        if not s.get("valid"):
            print(" ", name, "INVALID")
            continue
        print(" ", name, "frames", s["frames"], "crash_frames", s["crash_frames"],
              "seqs", s["seq_counts"])
        if name in ("burst", "castanet") and s["short_attack_aggregate"]:
            a = s["short_attack_aggregate"][0]
            print("   f%s preLD=%s postLD=%s clamp=%s vbr(lift/lo/hits)=%s/%s/%s finalLD=%s coded=%s groups=%s" %
                  (a["frame"], a["mean_pre_ld_all"], a["mean_post_ld_all"], a["pe_bands_clamped"],
                   a["vbr_bands_lifted"], a["vbr_bands_lowered"], a["vbr_min_snr_bound_hits"],
                   a["vbr_final_mean_ld"], a["coded_bands"], a["group_coded_bands"]))


if __name__ == "__main__":
    main()

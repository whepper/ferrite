#!/usr/bin/env python3
"""Compare variant trace JSONL against baseline for thresholds/coded bands."""
import json, os, sys

SCR = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-threshold-exp"

def load(tag, name):
    p = os.path.join(SCR, "work", "trace-" + tag, name + ".jsonl")
    if not os.path.exists(p):
        return []
    return [json.loads(l) for l in open(p)]

def main():
    tags = sys.argv[1:]
    if not tags:
        tags = ["T1-075", "T1-050", "T1-025", "T2-15", "T2-30", "T2-60", "T3-3", "T3-6"]
    for name in ["burst", "castanet", "quiet50", "stereo"]:
        base = load("baseline", name)
        base_by = {r["frame"]: r for r in base}
        for tag in tags:
            rows = load(tag, name)
            if not rows:
                continue
            diff_frames = []
            bound_frames = []
            coded_diff_frames = []
            delta_final = []
            for r in rows:
                b = base_by.get(r["frame"])
                if not b:
                    continue
                bv = b["vbr_thr_red"][0] if b["vbr_thr_red"] else {}
                rv = r["vbr_thr_red"][0] if r["vbr_thr_red"] else {}
                dl = rv.get("final_mean_ld", 0) - bv.get("final_mean_ld", 0)
                if abs(dl) > 1e-6:
                    delta_final.append(dl)
                    diff_frames.append((r["frame"], r["seqs"][0], round(dl, 5)))
                if any(v.get("min_snr_bound_hits", 0) > 0 for v in r["vbr_thr_red"]):
                    bound_frames.append((r["frame"], [v.get("min_snr_bound_hits", 0) for v in r["vbr_thr_red"]]))
                bs = b["s4"][0] if b["s4"] else {}
                rs = r["s4"][0] if r["s4"] else {}
                if (bs.get("coded_bands"), bs.get("nonzero_lines"), bs.get("group_coded_bands")) != \
                   (rs.get("coded_bands"), rs.get("nonzero_lines"), rs.get("group_coded_bands")):
                    coded_diff_frames.append((r["frame"], bs.get("coded_bands"), rs.get("coded_bands"),
                                              bs.get("nonzero_lines"), rs.get("nonzero_lines"),
                                              rs.get("group_coded_bands")))
            print("=== %s %s: frames=%d threshold-diff-frames=%d delta_final_mean_ld[min/mean/max]=%s bound_frames=%d coded-diff-frames=%d" %
                  (tag, name, len(rows), len(diff_frames),
                   (round(min(delta_final), 5), round(sum(delta_final)/len(delta_final), 5), round(max(delta_final), 5)) if delta_final else None,
                   len(bound_frames), len(coded_diff_frames)))
            if name in ("burst", "castanet"):
                # attack short frames: compare per-window thresholds and s4
                for r in rows:
                    if r["seqs"][0] != 2:
                        continue
                    b = base_by.get(r["frame"])
                    if not b:
                        continue
                    # print first short frame in first 40 and frames with clamp differences
                    if r["frame"] in ([12, 130] if name == "burst" else [24, 47, 71, 118, 329]):
                        print("  attack f%d %s" % (r["frame"], tag))
                        for wb, wr in zip(b["preecho_windows"], r["preecho_windows"]):
                            print("   w%d preLD %.5f->%.5f postLD %.5f->%.5f clamp %d/%d maxdB %.2f/%.2f" %
                                  (wb["w"], wb["pre_mean_ld"], wr["pre_mean_ld"],
                                   wb["post_mean_ld"], wr["post_mean_ld"],
                                   wb["bands_clamped"], wr["bands_clamped"],
                                   wb["max_db"], wr["max_db"]))
                        print("   vbr base", {k: b["vbr_thr_red"][0].get(k) for k in
                                              ["bands_lifted","bands_lowered","min_snr_bound_hits","pre_mean_ld","final_mean_ld","min_snr_mean"]} if b["vbr_thr_red"] else None)
                        print("   vbr var ", {k: r["vbr_thr_red"][0].get(k) for k in
                                              ["bands_lifted","bands_lowered","min_snr_bound_hits","pre_mean_ld","final_mean_ld","min_snr_mean"]} if r["vbr_thr_red"] else None)
                        print("   s4 base", b["s4"][0] if b["s4"] else None)
                        print("   s4 var ", r["s4"][0] if r["s4"] else None)
                if diff_frames:
                    print("   first threshold diff frames:", diff_frames[:12])
                if bound_frames:
                    print("   bound frames:", bound_frames[:12])
                if coded_diff_frames:
                    print("   coded diff frames:", coded_diff_frames[:12])
            else:
                if diff_frames:
                    print("   first threshold diff frames:", diff_frames[:8])
                if coded_diff_frames:
                    print("   coded diff frames:", coded_diff_frames[:8])


if __name__ == "__main__":
    main()

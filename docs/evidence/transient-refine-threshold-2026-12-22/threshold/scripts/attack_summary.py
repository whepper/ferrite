#!/usr/bin/env python3
import json, os
SCR = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-threshold-exp"
TAGS = ["baseline","T1-075","T1-050","T1-025","T2-15","T2-30","T2-60","T3-3","T3-6"]
def load(tag,name):
    return [json.loads(l) for l in open(os.path.join(SCR,"work","trace-"+tag,name+".jsonl"))]
for name, frames in [("burst",[10,11,12,130]), ("castanet",[22,23,24,25,118])]:
    print("#####", name)
    for tag in TAGS:
        try: rows = {r["frame"]:r for r in load(tag,name)}
        except FileNotFoundError: continue
        print("--", tag)
        for f in frames:
            r = rows.get(f)
            if not r: continue
            pe = r["preecho_windows"]
            v = r["vbr_thr_red"][0] if r["vbr_thr_red"] else {}
            s = r["s4"][0] if r["s4"] else {}
            print(" f%d seq%s group%s clamp%s pre%s post%s" % (
                f, r["seqs"], r["groupings"], [w["bands_clamped"] for w in pe],
                [round(w["pre_mean_ld"],4) for w in pe], [round(w["post_mean_ld"],4) for w in pe]))
            print("   vbr lift/lo/hits %s/%s/%s preLD %.5f finalLD %.5f minSNRmean %.5f ahActive %s" % (
                v.get("bands_lifted"), v.get("bands_lowered"), v.get("min_snr_bound_hits"),
                v.get("pre_mean_ld",0), v.get("final_mean_ld",0), v.get("min_snr_mean",0), v.get("ah_active")))
            print("   s4 coded %s lines %s maxq %s groups %s gain %s crash %s npass %s dyn %s maxq_overall %s" % (
                s.get("coded_bands"), s.get("nonzero_lines"), s.get("max_abs_quant"), s.get("group_coded_bands"),
                s.get("global_gain"), r["crash_max"], r["npass"], r["used_dyn_bits"], r["maxq_overall"]))

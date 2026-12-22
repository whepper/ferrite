#!/usr/bin/env python3
import json, sys

ref = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-refine-exp/work/trace-raw"

def show(name, frames):
    rs = [json.loads(l) for l in open(f"{ref}/{name}.jsonl")]
    print("===", name, "frames", len(rs))
    for r in rs:
        if r["frame"] in frames:
            print("f", r["frame"], "seq", r["seqs"], "prev", r["prev_seqs"],
                  "group", r["groupings"], "gain", r["gain_init"], r["gain_final"],
                  "npass", r["npass"], "dyn", r["used_dyn_bits"], "maxq", r["maxq_final_overall"],
                  "exit", r["exit_reason"], "crash", r["crash_max"])
            print("  preecho", [(w["w"], w["nwin"], w["seq"], w["short"], w["enabled_at_control"],
                                  w["reset_after"], w["bands_clamped"], round(w["max_db"], 2))
                                 for w in r["preecho_windows"]])
            print("  vbr", [(v["ch"], v["bands_considered"], v["bands_reduced"],
                              v["min_delta_ld"], v["mean_delta_ld"], v["max_red_val"], v["chaos"])
                             for v in r["vbr_thr_red"]])

if __name__ == "__main__":
    show("burst", set(range(8, 17)))
    show("castanet", set(range(21, 29)))

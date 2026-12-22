#!/usr/bin/env python3
"""Inspect a trace JSONL directory for selected frames / crash counts."""
import json, os, sys

SCR = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-refine-exp"


def rows(path):
    return [json.loads(l) for l in open(path)]


def summarize(trdir, name, frames=None):
    rs = rows(os.path.join(trdir, name + ".jsonl"))
    crash = [r["frame"] for r in rs if r["crash_max"] != -1]
    npass_gt1 = [r["frame"] for r in rs if r["npass"] > 1]
    print(f"{trdir}/{name}: frames={len(rs)} crash_frames={crash} npass>1={npass_gt1}")
    sel = [r for r in rs if frames is None or r["frame"] in frames]
    for r in sel:
        p = r["passes"][-1] if r["passes"] else {}
        print(f" f={r['frame']:3d} seq={r['seqs']} g={r['gain_init']}->{r['gain_final']} "
              f"npass={r['npass']} it={[x['iterations'] for x in r['passes']]} "
              f"dyn={r['used_dyn_bits']}/{r['el_cap_bits']} ({r['cap_utilization_pct']}%) "
              f"maxq={r['maxq_final_overall']} crash={r['crash_max']} exit={r['exit_reason']}")
    return rs


if __name__ == "__main__":
    trdir = sys.argv[1]
    name = sys.argv[2]
    if len(sys.argv) > 3:
        frames = set(int(x) for x in sys.argv[3:])
    else:
        frames = None
    summarize(trdir, name, frames)

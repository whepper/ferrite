#!/usr/bin/env python3
"""Run trace-enabled encodes for one binary/tag, verify trace-neutral ADTS
match against the measurement run, and write raw JSONL + a crash summary.

Usage: python3 run_trace.py <binary> <tag>
"""
import argparse, hashlib, json, os, shutil, subprocess, sys

SCR = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-threshold-exp"
SIGNALS = [("burst", "burst.wav"), ("castanet", "castanet.wav"),
           ("quiet50", "quiet50.wav"), ("stereo", "burst_stereo.wav")]


def sha256(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("binary")
    ap.add_argument("tag")
    args = ap.parse_args()
    binary = os.path.abspath(args.binary)
    outdir = os.path.join(SCR, "work", "trace-" + args.tag)
    if os.path.exists(outdir):
        shutil.rmtree(outdir)
    os.makedirs(os.path.join(outdir, "enc"))
    summary = {"tag": args.tag, "binary": binary, "binary_sha256": sha256(binary),
               "signals": {}}
    for name, wav in SIGNALS:
        src = os.path.join(SCR, "signals", wav)
        aac = os.path.join(outdir, "enc", name + ".aac")
        tr = os.path.join(outdir, name + ".jsonl")
        env = os.environ.copy()
        env["FERRITE_TRACE_FILE"] = tr
        r = subprocess.run([binary, "--engine", "fpe", "--vbr", "6", "--format", "adts", src, aac],
                           capture_output=True, text=True, env=env)
        rec = {"encode_rc": r.returncode}
        if r.returncode != 0 or not os.path.exists(aac):
            rec["error"] = (r.stderr or r.stdout)[-500:]
            rec["valid"] = False
            summary["signals"][name] = rec
            continue
        rec["aac_sha256"] = sha256(aac)
        meas = os.path.join(SCR, "work", args.tag, "enc", name + ".aac")
        if os.path.exists(meas):
            rec["measurement_aac_sha256"] = sha256(meas)
            rec["adts_matches_measurement"] = rec["aac_sha256"] == rec["measurement_aac_sha256"]
        rows = [json.loads(l) for l in open(tr)]
        rec["frames"] = len(rows)
        rec["seq_counts"] = {}
        for row in rows:
            k = str(row["seqs"][0])
            rec["seq_counts"][k] = rec["seq_counts"].get(k, 0) + 1
        crashes = [row["frame"] for row in rows if row.get("crash_max", -1) != -1]
        rec["crash_frames"] = crashes
        rec["crash_frame_count"] = len(crashes)
        rec["crash_max_values"] = sorted(set(row.get("crash_max", -1) for row in rows))
        rec["trace_lines"] = tr
        rec["valid"] = True
        summary["signals"][name] = rec
    os.makedirs(os.path.join(SCR, "results"), exist_ok=True)
    outp = os.path.join(SCR, "results", "trace-%s-summary.json" % args.tag)
    with open(outp, "w") as f:
        json.dump(summary, f, indent=2)
    for name, rec in summary["signals"].items():
        if rec.get("valid"):
            print("[%s] %s frames=%d crash=%d match=%s" %
                  (args.tag, name, rec["frames"], rec["crash_frame_count"],
                   rec.get("adts_matches_measurement")))
        else:
            print("[%s] %s INVALID: %s" % (args.tag, name, rec.get("error", "")[-200:]))
    print("wrote", outp)


if __name__ == "__main__":
    main()

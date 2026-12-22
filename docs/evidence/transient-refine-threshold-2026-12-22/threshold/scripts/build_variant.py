#!/usr/bin/env python3
"""Build and measure one scratch variant from the trace-instrumented base.

Usage:
  python3 build_variant.py <tag> <file: fpe_thresholds|threshold_vbr_f64> \
      <old_line> <new_line>

Resets the trace-instrumented base files, replaces exactly one constant line,
saves the variant diff, builds aac-convert sequentially, copies the binary,
runs measure.py + run_trace.py + analyze_trace.py for the tag.
"""
import os, shutil, subprocess, sys

SCR = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-threshold-exp"
REPO = os.path.join(SCR, "repo-trace", "rust")
TARGETS = {
    "fpe_thresholds": os.path.join(REPO, "src", "aac_enc", "fpe", "thresholds.rs"),
    "threshold_vbr_f64": os.path.join(REPO, "src", "aac_enc", "threshold_vbr_f64.rs"),
    "stream_driver": os.path.join(REPO, "src", "aac_enc", "stream_driver.rs"),
    "aac_enc": os.path.join(REPO, "src", "aac_enc.rs"),
}
BASES = {
    "fpe_thresholds": os.path.join(SCR, "base-trace", "fpe_thresholds.rs"),
    "threshold_vbr_f64": os.path.join(SCR, "base-trace", "threshold_vbr_f64.rs"),
    "stream_driver": os.path.join(SCR, "base-trace", "stream_driver.rs"),
    "aac_enc": os.path.join(SCR, "base-trace", "aac_enc.rs"),
}


def run(cmd, cwd=None, env=None, check=True):
    print("+", " ".join(cmd), flush=True)
    r = subprocess.run(cmd, cwd=cwd, env=env, text=True,
                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    print(r.stdout)
    if check and r.returncode != 0:
        sys.exit("FAILED: %s" % " ".join(cmd))
    return r


def main():
    tag, fkey, old_line, new_line = sys.argv[1:5]
    # reset all instrumented files to the value-neutral base
    for k, dst in TARGETS.items():
        if k == "frame_trace":
            continue
        shutil.copyfile(BASES[k], dst)
    target = TARGETS[fkey]
    src = open(target).read()
    if src.count(old_line) != 1:
        sys.exit("old_line count %d in %s" % (src.count(old_line), target))
    src = src.replace(old_line, new_line, 1)
    open(target, "w").write(src)
    diffs = os.path.join(SCR, "results", "diffs")
    os.makedirs(diffs, exist_ok=True)
    r = subprocess.run(["diff", "-u", BASES[fkey], target], text=True,
                       stdout=subprocess.PIPE)
    open(os.path.join(diffs, "variant%s-%s.diff" % (tag, fkey)), "w").write(r.stdout)
    run(["cargo", "build", "--release", "--locked", "-p", "aac-convert"], cwd=REPO)
    binary = os.path.join(SCR, "work", "bin-" + tag)
    shutil.copyfile(os.path.join(REPO, "target", "release", "aac-convert"), binary)
    os.chmod(binary, 0o755)
    run(["python3", os.path.join(SCR, "scripts", "measure.py"), binary, tag,
         "--work", os.path.join(SCR, "work")])
    run(["python3", os.path.join(SCR, "scripts", "run_trace.py"), binary, tag])
    run(["python3", os.path.join(SCR, "scripts", "analyze_trace.py"), tag])


if __name__ == "__main__":
    main()

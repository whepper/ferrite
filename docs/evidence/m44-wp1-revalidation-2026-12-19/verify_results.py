#!/usr/bin/env python3
"""Independent verification of the M4.4 WP1 full-domain re-validation run artifacts.

Usage: python3 verify_results.py <runs_dir> [--write-verification <out.txt>]

`<runs_dir>` has per-variant `run1` and `run2` directories, each holding
`chunks.txt`, `summary.json`, `stdout.log`, `time.log`, `stderr.log` and
`exit_code.txt`. Exits 0 only if every required invariant holds for every
variant and run pair. Prints a compact, path-independent report.
"""
import hashlib
import json
import os
import sys

VARIANTS = [
    "libm-exp2-stored",
    "libm-exp2-arg31",
    "powf-arg31",
    "hist-stdlib-powf",
]
CAP = float("1.52587890625e-5")
DOMAIN_VALUES = 2147483648


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def parse_chunks(path):
    lines = open(path).read().splitlines()
    parsed = [dict(kv.split("=", 1) for kv in line.split()) for line in lines]
    return lines, parsed


def verify_variant(runs_dir, v):
    errors = []
    out = {}
    pair_hashes = {}
    for r in ("run1", "run2"):
        d = os.path.join(runs_dir, v, r)
        s_path = os.path.join(d, "summary.json")
        c_path = os.path.join(d, "chunks.txt")
        rc = int(open(os.path.join(d, "exit_code.txt")).read().strip())
        stderr = os.path.getsize(os.path.join(d, "stderr.log"))
        s = json.load(open(s_path))
        lines, parsed = parse_chunks(c_path)
        pair_hashes[r] = (sha256(c_path), sha256(s_path))

        if rc != 0:
            errors.append(f"{v}/{r}: exit code {rc} != 0")
        if stderr != 0:
            errors.append(f"{v}/{r}: stderr not empty ({stderr} bytes)")
        if s["variant"] != v:
            errors.append(f"{v}/{r}: summary variant mismatch")
        if s["smoke"] is not False:
            errors.append(f"{v}/{r}: summary smoke flag not false")
        checks = [
            ("coverage_validation", s["coverage_validation"], "VALID"),
            ("n_chunks", s["n_chunks"], 2048),
            ("domain_values", s["domain_values"], DOMAIN_VALUES),
            ("total_evaluated", s["total_evaluated"], DOMAIN_VALUES),
            ("total_failures", s["total_failures"], 0),
            ("total_violations", s["total_violations"], 0),
            ("aborted", s["aborted"], False),
            ("boundary_probes_all_ok", s["boundary_probes_all_ok"], True),
        ]
        for k, got, want in checks:
            if got != want:
                errors.append(f"{v}/{r}: {k}={got!r}, expected {want!r}")
        probes = s["boundary_probes"]
        if len(probes) != 94 or not all(p["ok"] is True for p in probes):
            errors.append(f"{v}/{r}: boundary probes not 94/all-ok")
        z = s["zero_case"]
        if not (
            z["st"] == 0
            and z["ld"] == "-5.15625000000000000e-1"
            and z["e"] == "2.50000000000000000e-1"
            and z["recovered"] == 0
            and z["abs_err_lsb"] == "2.50000000000000000e-1"
        ):
            errors.append(f"{v}/{r}: zero_case mismatch: {z}")
        if not (0 <= float(s["max_abs_err_ge1_lsb"]) <= CAP):
            errors.append(f"{v}/{r}: max error outside cap")
        if not (0 <= int(s["max_abs_err_ge1_argmax"]) <= 2147483647):
            errors.append(f"{v}/{r}: argmax out of domain")
        # Independent chunk parse
        if len(lines) != 2048:
            errors.append(f"{v}/{r}: chunks lines {len(lines)} != 2048")
        if int(parsed[0]["chunk"]) != 0 or int(parsed[0]["start"]) != 0:
            errors.append(f"{v}/{r}: chunk 0 grid mismatch")
        if int(parsed[-1]["chunk"]) != 2047 or int(parsed[-1]["end"]) != 2147483648:
            errors.append(f"{v}/{r}: chunk 2047 grid mismatch")
        for i, p in enumerate(parsed):
            if int(p["chunk"]) != i or int(p["start"]) != i * 1048576 or int(p["end"]) != (i + 1) * 1048576 or int(p["count"]) != 1048576:
                errors.append(f"{v}/{r}: chunk {i} grid/count mismatch")
                break
        if sum(int(p["count"]) for p in parsed) != DOMAIN_VALUES:
            errors.append(f"{v}/{r}: chunk count sum mismatch")
        if sum(int(p["failures"]) for p in parsed) != 0:
            errors.append(f"{v}/{r}: chunk failures nonzero")
        if sum(int(p["violations"]) for p in parsed) != 0:
            errors.append(f"{v}/{r}: chunk violations nonzero")
        max_chunk = max(float(p["max_ge1"]) for p in parsed)
        if abs(max_chunk - float(s["max_abs_err_ge1_lsb"])) > 0:
            errors.append(f"{v}/{r}: chunk max {max_chunk} != summary max")
        argmax_chunks = [int(p["argmax_ge1"]) for p in parsed if float(p["max_ge1"]) == max_chunk]
        if int(s["max_abs_err_ge1_argmax"]) not in argmax_chunks:
            errors.append(f"{v}/{r}: summary argmax not among chunk argmax values")
        out[r] = {
            "exit": rc,
            "evaluated": s["total_evaluated"],
            "failures": s["total_failures"],
            "violations": s["total_violations"],
            "aborted": s["aborted"],
            "coverage": s["coverage_validation"],
            "coverage_detail": s["coverage_detail"],
            "max_err": s["max_abs_err_ge1_lsb"],
            "argmax": s["max_abs_err_ge1_argmax"],
            "attainers": s["max_abs_err_ge1_attainers"],
            "margin": CAP / float(s["max_abs_err_ge1_lsb"]),
            "zero": s["zero_case"],
            "probes": len(probes),
            "probes_all_ok": all(p["ok"] is True for p in probes),
            "calibration": s["calibration"],
            "chunks_sha256": pair_hashes[r][0],
            "summary_sha256": pair_hashes[r][1],
        }
        if r == "run1":
            out["probes_field"] = s["boundary_probes_all_ok"]
    if pair_hashes["run1"] != pair_hashes["run2"]:
        errors.append(f"{v}: run1/run2 artifacts not byte-identical")
    out["byte_identical"] = pair_hashes["run1"] == pair_hashes["run2"]
    if out["run1"] != out["run2"]:
        errors.append(f"{v}: run1/run2 parsed results differ")
    return out, errors


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        return 2
    runs_dir = sys.argv[1]
    lines = []
    errors = []
    for v in VARIANTS:
        out, errs = verify_variant(runs_dir, v)
        errors.extend(errs)
        r1 = out["run1"]
        lines.append(
            f"variant={v} exit(run1,run2)=({r1['exit']},{out['run2']['exit']}) "
            f"evaluated={r1['evaluated']} failures={r1['failures']} violations={r1['violations']} "
            f"aborted={r1['aborted']} coverage={r1['coverage']}({r1['coverage_detail']})"
        )
        lines.append(
            f"  max_ge1={r1['max_err']} at_st={r1['argmax']} attainers={r1['attainers']} "
            f"cap_margin={r1['margin']:.6f}x"
        )
        lines.append(
            f"  st=0: ld={r1['zero']['ld']} e={r1['zero']['e']} recovered={r1['zero']['recovered']} "
            f"abs_err={r1['zero']['abs_err_lsb']}"
        )
        lines.append(
            f"  boundary_probes={r1['probes']} all_ok={r1['probes_all_ok']} "
            f"summary_field={out['probes_field']} calibration={r1['calibration']}"
        )
        lines.append(
            f"  chunks_sha256={r1['chunks_sha256']} summary_sha256={r1['summary_sha256']} "
            f"run1_run2_byte_identical={out['byte_identical']}"
        )
    if errors:
        lines.append(f"VERIFICATION FAILED ({len(errors)} errors):")
        lines.extend(f"  - {e}" for e in errors)
    else:
        lines.append("VERIFICATION PASSED: all variants, invariants, hashes and probes verified")
    text = "\n".join(lines) + "\n"
    if "--write-verification" in sys.argv:
        dest = sys.argv[sys.argv.index("--write-verification") + 1]
        with open(dest, "w") as f:
            f.write(text)
    else:
        sys.stdout.write(text)
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main())

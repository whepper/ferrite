#!/usr/bin/env python3
"""zimtohrli_score.py — Zimtohrli perceptual lane matrix (report-only).

Encodes the three committed 48 kHz stereo fixtures at VBR-6 and VBR-2 in
five lanes, decodes with ffmpeg, and scores every cell with Zimtohrli
(google/zimtohrli, Apache-2.0; Python binding `pyohrli`). Zimtohrli is a
psychoacoustic DSP metric (no model weights): full-reference distance in
[0, 1] (0 = identical) plus an approximate MOS mapping. It runs as a
second perceptual metric next to ViSQOL: where ViSQOL's Phase-3 matrix
could not resolve the tonality/ATH lanes (all lane spreads <= 0.035
MOS-LQO), Zimtohrli separates them by an order of magnitude more. This
script is REPORT-ONLY: it always exits 0 when scoring succeeded, however
large the lane deltas are; it never gates the build.

Lanes (per fixture, per profile), defined explicitly by flags so each
model's effect is isolable under the post-OD-42 defaults (both models
off unless opted in):
  a_q31            --engine q31
  b_default        (no perceptual flags: both models off since OD-42;
                    identical to explicit `--no-perceptual`, whose
                    equivalence the Rust tests assert)
  c_both_on        --ath --tonality 1 (both opted in; reproduces the
                    pre-OD-42 shipped default, the old b_default)
  d_tonality_only  --tonality 1 --no-ath (tonality on, ATH off;
                    reproduces the old d_no_ath)
  e_ath_only       --ath --tonality 0 (ATH on, tonality off)
Derived deltas printed per fixture/profile:
  ATH effect (at tonality on)   = c_both_on - d_tonality_only
  ATH effect (at tonality off)  = e_ath_only - b_default
  tonality effect (ATH off)     = d_tonality_only - b_default

Method (identical to the scratch harness that produced the reference
matrix, so numbers reproduce):
  * encode ADTS with aac-convert (`--format adts`, lane flags, `--vbr`);
  * decode with ffmpeg to 16-bit WAV at the native 48 kHz stereo;
  * reference and decoded audio are converted to float32le stereo at
    48 kHz with ffmpeg;
  * the decoded stream is trimmed by the 1600-sample encoder delay
    (the measured priming, see .github/scripts/quality-invariants.sh)
    and truncated to the reference length — Zimtohrli's internal DTW
    additionally absorbs residual misalignment;
  * each channel is scored separately (the pyohrli API is mono,
    48 kHz float32 in [-1, 1]); the reported distance is the mean of
    the two channel distances and MOS is the upstream approximate
    mapping of that mean distance.

Provisioning (pinned; see the `zimtohrli-perceptual-lanes` job in
.github/workflows/ci.yml): clone google/zimtohrli at commit
bca3c9cdaa505b2c1c2c4ef083c514db9f5f1d94 with its Highway submodule
(7fff3c667fb62475cdfb2b6c441452c8223c1a67), then
`pip install numpy==2.5.5 setuptools==84.2.1 wheel==0.48.0 .` into a
venv. pyohrli is not published on PyPI (source build in ~1 min).

Dependencies: python3 with numpy + pyohrli importable, ffmpeg on PATH,
and a release aac-convert build (default:
rust/target/release/aac-convert, built by
`cargo build --locked --release -p aac-convert` from rust/).

Usage (from any directory):
  tools/zimtohrli_score.py [--conv <aac-convert>] [--ffmpeg <ffmpeg>]
      [--fixtures-dir <dir>] [--out <json-file>]
      [--only <lane>[,<lane>...]] [--work-dir <parent-dir>] [--keep-work]
Exit status: 0 = scoring completed (report-only semantics);
2 = tooling error (missing tool/fixture/build, encoder or decoder
failure, unrecognised lane selection).

Note: do not touch Pyohrli.full_scale_sine_db — that property raises
AttributeError on the pinned pyohrli build (known upstream bug).
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile

EXIT_PASS, EXIT_TOOLING = 0, 2
ENCODER_DELAY_SAMPLES = 1600
SAMPLE_RATE = 48000

FIXTURES = (
    "m7-music-stereo-48k.wav",
    "m8-music-eroica-stereo-48k.wav",
    "m7-speech-clean-stereo-48k.wav",
)
LANES = {
    "a_q31": ("--engine", "q31"),
    "b_default": (),
    "c_both_on": ("--ath", "--tonality", "1"),
    "d_tonality_only": ("--tonality", "1", "--no-ath"),
    "e_ath_only": ("--ath", "--tonality", "0"),
}
LANE_ORDER = ("a_q31", "b_default", "c_both_on", "d_tonality_only", "e_ath_only")
PROFILES = (6, 2)


class ToolingError(Exception):
    """A prerequisite or tool failed: not a verdict on the encoder."""


def say(text=""):
    print(text, flush=True)


def run(cmd):
    return subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)


def tool_version(cmd, flag):
    try:
        out = run(cmd + [flag])
    except OSError as exc:
        raise ToolingError("cannot run %s: %s" % (cmd[0], exc))
    if out.returncode != 0:
        raise ToolingError("%s %s exited %d" % (cmd[0], flag, out.returncode))
    return out.stdout.decode("utf-8", "replace").splitlines()[0].strip()


def ffmpeg_f32stereo(ffmpeg, src, dst):
    out = run([ffmpeg, "-v", "error", "-y", "-i", src,
               "-ac", "2", "-ar", str(SAMPLE_RATE), "-f", "f32le", dst])
    if out.returncode != 0 or not os.path.isfile(dst):
        raise ToolingError("ffmpeg failed converting %s\n%s"
                           % (src, out.stderr.decode("utf-8", "replace").strip()[-400:]))
    return dst


def encode_decode(conv, ffmpeg, src, dst_adts, dst_wav, lane_args, vbr):
    if os.path.exists(dst_adts):
        os.remove(dst_adts)
    out = run([conv, "--format", "adts", *lane_args, "--vbr", str(vbr), src, dst_adts])
    if out.returncode != 0:
        raise ToolingError("aac-convert exited %d for %s\n%s"
                           % (out.returncode, os.path.basename(src),
                              out.stderr.decode("utf-8", "replace").strip()[-400:]))
    if not os.path.isfile(dst_adts) or os.path.getsize(dst_adts) == 0:
        raise ToolingError("aac-convert wrote no output for %s" % os.path.basename(src))
    if os.path.exists(dst_wav):
        os.remove(dst_wav)
    out = run([ffmpeg, "-v", "error", "-y", "-i", dst_adts,
               "-ac", "2", "-ar", str(SAMPLE_RATE), "-acodec", "pcm_s16le", dst_wav])
    errors = out.stderr.decode("utf-8", "replace").strip()
    if out.returncode != 0 or errors != "":
        raise ToolingError("ffmpeg decode failed for %s (exit %d, %s)"
                           % (os.path.basename(src), out.returncode, errors[:300]))


def score_pair(zim, mos_from_zimtohrli, ref, dec):
    """Per-channel Zimtohrli distance; dec already delay-trimmed."""
    import numpy as np

    n = min(len(ref), len(dec))
    dists = []
    for ch in range(2):
        d = zim.distance(np.ascontiguousarray(ref[:n, ch]),
                         np.ascontiguousarray(dec[:n, ch]))
        dists.append(float(d))
    mean = sum(dists) / 2.0
    return {
        "distance_mean": round(mean, 6),
        "distance_l": round(dists[0], 6),
        "distance_r": round(dists[1], 6),
        "mos": round(float(mos_from_zimtohrli(mean)), 4),
    }


def parse_args(argv):
    parser = argparse.ArgumentParser(
        prog="zimtohrli_score.py",
        description="Zimtohrli perceptual lane matrix (report-only): "
                    "q31 / FPE default (both off) / both-on opt-in / "
                    "tonality-only / ATH-only at VBR-6 and VBR-2.")
    parser.add_argument("--conv", help="aac-convert binary "
                        "(default: <repo>/rust/target/release/aac-convert)")
    parser.add_argument("--ffmpeg", default="ffmpeg",
                        help="ffmpeg binary (default: from PATH)")
    parser.add_argument("--fixtures-dir", help="directory holding the fixture WAV files "
                        "(default: <repo>/rust/src/aac_enc/testdata)")
    parser.add_argument("--out", help="write the JSON records array to this file")
    parser.add_argument("--only", help="comma-separated lane subset from "
                        "{%s} (default: all)" % ",".join(LANE_ORDER))
    parser.add_argument("--work-dir", help="parent directory for scratch files "
                        "(default: the system temporary directory)")
    parser.add_argument("--keep-work", action="store_true",
                        help="keep the scratch directory and print its path")
    args = parser.parse_args(argv)
    if args.only:
        lanes = [name.strip() for name in args.only.split(",") if name.strip()]
        unknown = [name for name in lanes if name not in LANES]
        if unknown or not lanes:
            parser.error("unrecognised lane(s) in --only: %s (choose from %s)"
                         % (",".join(unknown or lanes), ",".join(LANE_ORDER)))
        args.lanes = [name for name in LANE_ORDER if name in lanes]
    else:
        args.lanes = list(LANE_ORDER)
    return args


def main(argv):
    args = parse_args(argv)
    repo_root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    if args.conv is None:
        args.conv = os.path.join(repo_root, "rust", "target", "release", "aac-convert")
    if args.fixtures_dir is None:
        args.fixtures_dir = os.path.join(repo_root, "rust", "src", "aac_enc", "testdata")

    try:
        import numpy as np
        from pyohrli import Pyohrli, mos_from_zimtohrli
    except ImportError as exc:
        raise ToolingError("python module unavailable (%s); provision pyohrli "
                           "(see module docstring) into this interpreter" % exc)

    if not os.path.isfile(args.conv) or not os.access(args.conv, os.X_OK):
        raise ToolingError("aac-convert not found or not executable: %s "
                           "(build it with: cargo build --locked --release -p aac-convert, from rust/)"
                           % args.conv)
    if shutil.which(args.ffmpeg) is None and not os.path.isfile(args.ffmpeg):
        raise ToolingError("ffmpeg not found: %s" % args.ffmpeg)
    if args.work_dir and not os.path.isdir(args.work_dir):
        raise ToolingError("--work-dir does not exist: %s" % args.work_dir)
    for name in FIXTURES:
        src = os.path.join(args.fixtures_dir, name)
        if not os.path.isfile(src):
            raise ToolingError("fixture missing: %s" % src)

    say("tools: %s | %s | python %s | numpy %s"
        % (tool_version([args.conv], "--version"),
           tool_version([args.ffmpeg], "-version"),
           ".".join(map(str, sys.version_info[:3])), np.__version__))

    if args.work_dir:
        work = tempfile.mkdtemp(prefix="ferrite-zimtohrli.", dir=args.work_dir)
    else:
        work = tempfile.mkdtemp(prefix="ferrite-zimtohrli.")
    try:
        zim = Pyohrli()
        records = []
        cells = {}  # (fixture, vbr) -> {lane: record}
        for name in FIXTURES:
            src = os.path.join(args.fixtures_dir, name)
            ref_raw = ffmpeg_f32stereo(args.ffmpeg, src, os.path.join(work, name + ".ref.f32"))
            ref = np.fromfile(ref_raw, dtype=np.float32).reshape(-1, 2)
            duration = len(ref) / float(SAMPLE_RATE)
            for vbr in PROFILES:
                cells[(name, vbr)] = {}
                for lane in args.lanes:
                    tag = "%s.vbr%d.%s" % (name, vbr, lane)
                    adts = os.path.join(work, tag + ".aac")
                    wav = os.path.join(work, tag + "_dec.wav")
                    encode_decode(args.conv, args.ffmpeg, src, adts, wav,
                                  LANES[lane], vbr)
                    dec_raw = ffmpeg_f32stereo(args.ffmpeg, wav,
                                               os.path.join(work, tag + ".f32"))
                    dec = np.fromfile(dec_raw, dtype=np.float32).reshape(-1, 2)
                    # Trim the 1600-sample encoder delay; Zimtohrli's
                    # internal DTW absorbs any residual misalignment.
                    dec = dec[ENCODER_DELAY_SAMPLES:]
                    rec = {"fixture": name, "vbr": vbr, "lane": lane,
                           "kbps": round(os.path.getsize(adts) * 8.0 / duration / 1000.0, 2)}
                    rec.update(score_pair(zim, mos_from_zimtohrli, ref, dec))
                    records.append(rec)
                    cells[(name, vbr)][lane] = rec
                    say("scored %s VBR-%d %s: distance=%.6f MOS=%.4f (%.2f kbps)"
                        % (name, vbr, lane, rec["distance_mean"], rec["mos"], rec["kbps"]))

        if args.out:
            with open(args.out, "w", encoding="utf-8") as handle:
                json.dump(records, handle, indent=1)
                handle.write("\n")

        say("")
        say("=== Zimtohrli lane matrix (report-only; distance 0 = identical, MOS ~5 max) ===")
        show_ath_cd = "c_both_on" in args.lanes and "d_tonality_only" in args.lanes
        show_ath_eb = "e_ath_only" in args.lanes and "b_default" in args.lanes
        show_ton_db = "d_tonality_only" in args.lanes and "b_default" in args.lanes
        header = "| Fixture | VBR | Lane | kbps | Distance | MOS |"
        if show_ath_cd:
            header += " ΔMOS ATH (c−d) |"
        if show_ath_eb:
            header += " ΔMOS ATH (e−b) |"
        if show_ton_db:
            header += " ΔMOS tonality (d−b) |"
        say(header)
        say("|---|---:|---|---:|---:|---:|"
            + ("---:|" if show_ath_cd else "")
            + ("---:|" if show_ath_eb else "")
            + ("---:|" if show_ton_db else ""))
        for name in FIXTURES:
            for vbr in PROFILES:
                row = cells[(name, vbr)]
                ath_cd = ""
                if "c_both_on" in row and "d_tonality_only" in row:
                    ath_cd = "%+.4f" % (row["c_both_on"]["mos"]
                                       - row["d_tonality_only"]["mos"])
                ath_eb = ""
                if "e_ath_only" in row and "b_default" in row:
                    ath_eb = "%+.4f" % (row["e_ath_only"]["mos"]
                                       - row["b_default"]["mos"])
                ton_db = ""
                if "d_tonality_only" in row and "b_default" in row:
                    ton_db = "%+.4f" % (row["d_tonality_only"]["mos"]
                                        - row["b_default"]["mos"])
                for lane in args.lanes:
                    rec = row[lane]
                    line = "| %s | %d | %s | %.2f | %.6f | %.4f |" % (
                        name, vbr, lane, rec["kbps"], rec["distance_mean"], rec["mos"])
                    if ath_cd:
                        line += " %s |" % ath_cd
                    if ath_eb:
                        line += " %s |" % ath_eb
                    if ton_db:
                        line += " %s |" % ton_db
                    say(line)
        say("")
        say("REPORT-ONLY: lane deltas above are evidence for the tonality/ATH "
            "default decisions, not a build gate. ATH re-promotion bar: "
            "ΔMOS ATH (c−d) >= -0.02 sustained across the corpus at the claimed "
            "bitrate saving (see docs/validation-lanes.md).")
        return EXIT_PASS
    finally:
        if args.keep_work:
            say("scratch directory kept: %s" % work)
        else:
            shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except ToolingError as exc:
        say("zimtohrli_score: TOOLING ERROR: %s" % exc)
        sys.exit(EXIT_TOOLING)

#!/usr/bin/env bash
# quality-invariants.sh — tier-1 quality invariants on the shipped default
# encoder configuration, plus a report-only delivered-bitrate ladder.
#
# Blocking invariants. For each fixture listed under INVARIANT_FIXTURES the
# script encodes the DEFAULT configuration (no encoder flags: default engine,
# default VBR-6, ADTS) twice and checks, without pinning any output bytes:
#   default-config   the tool's own summary names VBR-6 and plain FPE
#                    (no perceptual-model suffix; both off by default since OD-42)
#   determinism      the two runs are byte-identical
#   adts-structure   every ADTS header is valid (syncword, layer, AAC-LC
#                    profile, one raw data block, the fixture's sample-rate
#                    index) and the frame lengths add up to the file size
#   self-report      the frame and byte counts in the tool's summary equal the
#                    independent ADTS parse
#   stream-identity  ffprobe reports AAC-LC at the fixture's rate and channels
#   decode           ffmpeg decodes with exit status 0 and no error output,
#                    with error detection set to "explode"
#   sample-count     the decoded length follows the fixed relationship below
#   alignment        input and decoded audio correlate maximally at exactly the
#                    1600-sample encoder delay
# An intentional encoder improvement changes the bytes and still passes; a
# stream that stops decoding, changes its length or delay relationship, or
# stops being deterministic fails the build.
#
# Report-only property. The delivered bitrate of VBR-1..7 on
# `m7-music-stereo-48k` must not decrease from one profile to the next. The
# table and a PASS/FAIL verdict are printed under a REPORT-ONLY banner and
# appended to the step summary. The verdict never changes the exit status of
# the default `all` mode; with `--only ladder` it is the exit status, so the
# ci.yml step that uses that mode can carry `continue-on-error: true` and
# show a non-monotonic ladder without failing the job.
#
# Sample-count relationship (measured 2026-12-17 on the three fixtures,
# default VBR-6, ffmpeg 9.0.2 on macOS; nothing is trimmed for raw ADTS
# because ADTS carries no edit list):
#   N   input samples per channel
#   D   1600 encoder delay (README "Supported format and encoder scope";
#       `EncoderConfig::encoder_delay()`)
#   F   ceil((N + D) / 1024) ADTS frames, one 1024-sample AAC-LC frame each
#   decoded samples per channel = F * 1024 = D + N + P
#   P   flush padding = F * 1024 - N - D, in [0, 1023]
# For the 10 s fixtures: N = 480 000, F = 471, decoded = 482 304, P = 704.
# Decoded sample D + i reconstructs input sample i. The D priming samples and
# the P padding samples are near-silent but not digital zero (measured RMS
# 10-44 and 116-165 against 2 950-8 100 for the signal, 16-bit scale), so
# neither region is asserted silent.
#
# Dependencies: python3 (standard library only), ffmpeg and ffprobe on PATH,
# and a release `aac-convert` build (default: rust/target/release/aac-convert,
# built by `cargo build --locked --release -p aac-convert` from rust/).
#
# Usage (from any directory):
#   .github/scripts/quality-invariants.sh [--only invariants|ladder|all]
#       [--conv <aac-convert>] [--ffmpeg <ffmpeg>] [--ffprobe <ffprobe>]
#       [--fixtures-dir <dir>] [--work-dir <parent-dir>] [--keep-work]
#       [--summary <markdown-file>]
# Exit status: 0 = requested checks passed; 1 = an invariant failed (or the
# ladder is non-monotonic in `--only ladder` mode); 2 = tooling error (missing
# tool, fixture or build, encoder failure, unrecognised summary line).

set -euo pipefail

PYTHON="${PYTHON3:-python3}"
if ! command -v "$PYTHON" >/dev/null 2>&1; then
    printf 'quality-invariants: python3 not found (set PYTHON3 to its path)\n' >&2
    exit 2
fi

# The Python program is read from stdin, so it cannot locate itself; the
# launcher passes the repository root instead.
QUALITY_INVARIANTS_REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
export QUALITY_INVARIANTS_REPO_ROOT

exec "$PYTHON" - "$@" <<'PY'
import argparse
import array
import hashlib
import math
import os
import re
import shutil
import subprocess
import sys
import tempfile
import wave
from operator import mul

ENCODER_DELAY_SAMPLES = 1600
FRAME_LENGTH = 1024
ADTS_SAMPLE_RATES = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050,
                     16000, 12000, 11025, 8000, 7350]
INVARIANT_FIXTURES = (
    "m7-music-stereo-48k",
    "m8-music-eroica-stereo-48k",
    "m7-speech-clean-stereo-48k",
)
LADDER_FIXTURE = "m7-music-stereo-48k"
LADDER_PROFILES = (1, 2, 3, 4, 5, 6, 7)
DEFAULT_PROFILE = 6
DEFAULT_ENGINE = "FPE"
# OD-42 (2026-12-18): both perceptual models are off by default, so the
# summary identity for the default configuration is plain "(FPE)" with no
# model suffix (under OD-38/OD-41 it was "+tonality=1+ath@96").
DEFAULT_MODELS = ""
ALIGN_WINDOW_SAMPLES = 24000
ALIGN_SEARCH_SAMPLES = 64
ALIGN_MIN_NCC = 0.9
SUMMARY_RE = re.compile(
    r"\((\d+) AAC frames, (\d+) bytes, ADTS, VBR-(\d+), nominal (\d+) bit/s, "
    r"(?:delivered \d+ bit/s, )?"
    r"(\d+) Hz bandwidth, encoder Ferrite (\S+) \((FPE|Q31)([^)]*)\)\)")

EXIT_PASS, EXIT_FAIL, EXIT_TOOLING = 0, 1, 2


class ToolingError(Exception):
    """A prerequisite or tool failed: not a verdict on the encoder."""


def say(text=""):
    print(text, flush=True)


def annotate(level, text):
    """GitHub Actions annotation (ignored outside a workflow run)."""
    if os.environ.get("GITHUB_ACTIONS") == "true":
        safe = text.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
        print("::%s::%s" % (level, safe), flush=True)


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


def wav_info(path):
    with wave.open(path, "rb") as wav:
        channels, width, rate, frames = (wav.getnchannels(), wav.getsampwidth(),
                                         wav.getframerate(), wav.getnframes())
    if width != 2 or channels not in (1, 2):
        raise ToolingError("%s: expected 16-bit mono or stereo PCM" % path)
    return channels, rate, frames


def encode(conv, src, dst, profile=None):
    """Encode `src` to ADTS; return the tool's self-reported fields."""
    if os.path.exists(dst):
        os.remove(dst)
    cmd = [conv, "--format", "adts"]
    if profile is not None:
        cmd += ["--vbr", str(profile)]
    out = run(cmd + [src, dst])
    stdout = out.stdout.decode("utf-8", "replace")
    if out.returncode != 0:
        raise ToolingError("aac-convert exited %d for %s\n%s"
                           % (out.returncode, os.path.basename(src),
                              out.stderr.decode("utf-8", "replace").strip()))
    match = SUMMARY_RE.search(stdout)
    if match is None:
        raise ToolingError("aac-convert summary line not recognised; update SUMMARY_RE in "
                          "quality-invariants.sh\n" + stdout.strip())
    if not os.path.isfile(dst) or os.path.getsize(dst) == 0:
        raise ToolingError("aac-convert wrote no output for %s" % os.path.basename(src))
    return {
        "frames": int(match.group(1)),
        "bytes": int(match.group(2)),
        "profile": int(match.group(3)),
        "nominal": int(match.group(4)),
        "bandwidth": int(match.group(5)),
        "version": match.group(6),
        "engine": match.group(7),
        "models": match.group(8),
    }


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 16), b""):
            digest.update(chunk)
    return digest.hexdigest()


def read_file(path):
    with open(path, "rb") as handle:
        return handle.read()


def adts_walk(data):
    """Walk every ADTS frame.

    Return (number of complete valid frames, sample-rate indexes seen,
    error text or None). The count is what preceded the error, so a failure
    can be reported at its exact frame.
    """
    pos = 0
    frames = 0
    rate_indexes = set()
    while pos < len(data):
        if pos + 7 > len(data):
            return frames, sorted(rate_indexes), "%d stray bytes after frame %d" % (
                len(data) - pos, frames)
        head = data[pos:pos + 7]
        if head[0] != 0xFF or (head[1] & 0xF0) != 0xF0:
            return frames, sorted(rate_indexes), "frame %d: bad syncword at offset %d" % (
                frames, pos)
        if head[1] & 0x06:
            return frames, sorted(rate_indexes), "frame %d: layer bits set at offset %d" % (
                frames, pos)
        header_len = 7 if head[1] & 0x01 else 9
        if (head[2] >> 6) & 0x03 != 1:
            return frames, sorted(rate_indexes), "frame %d: profile field is not AAC-LC" % frames
        rate_indexes.add((head[2] >> 2) & 0x0F)
        if head[6] & 0x03:
            return frames, sorted(rate_indexes), "frame %d: more than one raw data block" % frames
        frame_len = ((head[3] & 0x03) << 11) | (head[4] << 3) | (head[5] >> 5)
        if frame_len < header_len:
            return frames, sorted(rate_indexes), "frame %d: frame_length %d shorter than its header" % (
                frames, frame_len)
        pos += frame_len
        frames += 1
    if pos != len(data):
        return frames, sorted(rate_indexes), "last frame_length overruns the file by %d bytes" % (
            pos - len(data))
    return frames, sorted(rate_indexes), None


def load_mono(path, channels, is_wav):
    """Interleaved 16-bit PCM as one channel-summed sequence (no numpy)."""
    if is_wav:
        with wave.open(path, "rb") as wav:
            payload = wav.readframes(wav.getnframes())
    else:
        payload = read_file(path)
    samples = array.array("h")
    samples.frombytes(payload)
    if sys.byteorder != "little":
        samples.byteswap()
    if len(samples) % channels:
        raise ValueError("%s: sample count is not a multiple of %d channels"
                         % (os.path.basename(path), channels))
    if channels == 1:
        return samples
    count = len(samples) // channels
    summed = array.array("q", bytes(8 * count))
    for index in range(count):
        base = index * channels
        total = 0
        for channel in range(channels):
            total += samples[base + channel]
        summed[index] = total
    return summed


def energy(values, start, count):
    return sum(value * value for value in values[start:start + count])


def alignment(reference, decoded, rate, total):
    """Return (lag of a unique correlation peak or None, peak correlation)."""
    window = min(ALIGN_WINDOW_SAMPLES, total)
    step = max(1, rate // 4)
    best_start, best_energy = 0, -1
    for start in range(0, max(1, min(3 * rate, total - window) + 1), step):
        value = energy(reference, start, window)
        if value > best_energy:
            best_start, best_energy = start, value
    if best_energy <= 0:
        return None, 0.0
    segment = reference[best_start:best_start + window]
    scores = {}
    for lag in range(ENCODER_DELAY_SAMPLES - ALIGN_SEARCH_SAMPLES,
                     ENCODER_DELAY_SAMPLES + ALIGN_SEARCH_SAMPLES + 1):
        start = best_start + lag
        if start < 0 or start + window > len(decoded):
            continue
        decoded_energy = energy(decoded, start, window)
        if decoded_energy <= 0:
            scores[lag] = 0.0
            continue
        dot = sum(map(mul, segment, decoded[start:start + window]))
        scores[lag] = dot / math.sqrt(best_energy * decoded_energy)
    if not scores:
        return None, 0.0
    peak = max(scores.values())
    peaks = [lag for lag in scores if scores[lag] == peak]
    return (peaks[0] if len(peaks) == 1 else None), peak


def check(name, ok, detail):
    say("  [%s] %s: %s" % ("PASS" if ok else "FAIL", name, detail))
    if not ok:
        annotate("error", "quality invariant failed (%s): %s" % (name, detail))
    return 0 if ok else 1


def probe_stream(ffprobe, adts):
    # Plain `default` output on purpose: writer options differ between ffmpeg
    # versions; its `[STREAM]` bracket lines carry no `=` and are skipped.
    out = run([ffprobe, "-v", "error", "-show_entries",
               "stream=codec_name,profile,sample_rate,channels",
               "-of", "default", adts])
    if out.returncode != 0:
        raise ToolingError("ffprobe exited %d\n%s"
                           % (out.returncode, out.stderr.decode("utf-8", "replace").strip()))
    fields = {}
    for line in out.stdout.decode("utf-8", "replace").splitlines():
        if "=" in line and not line.startswith("["):
            key, value = line.split("=", 1)
            fields[key] = value
    return fields


def run_invariants(args, conv, summary_lines):
    say("=== Ferrite quality invariants: default configuration (blocking) ===")
    total_failures = 0
    rows = []
    for name in INVARIANT_FIXTURES:
        src = os.path.join(args.fixtures_dir, name + ".wav")
        if not os.path.isfile(src):
            raise ToolingError("fixture missing: %s" % src)
        say("--- %s" % name)
        channels, rate, input_frames = wav_info(src)
        first = os.path.join(args.work_dir, name + ".a.adts")
        second = os.path.join(args.work_dir, name + ".b.adts")
        report = encode(conv, src, first)
        encode(conv, src, second)
        failures = 0

        failures += check(
            "default-config",
            report["profile"] == DEFAULT_PROFILE
            and report["engine"] == DEFAULT_ENGINE
            and report["models"] == DEFAULT_MODELS,
            "summary reports VBR-%d, %s%s (expected VBR-%d, %s)"
            % (report["profile"], report["engine"], report["models"],
               DEFAULT_PROFILE, DEFAULT_ENGINE))

        size = os.path.getsize(first)
        first_bytes, second_bytes = read_file(first), read_file(second)
        identical = first_bytes == second_bytes
        failures += check(
            "determinism",
            identical,
            "two independent runs, %d bytes, sha256 %s"
            % (size, sha256(first) if identical
               else "%s vs %s (%d bytes)" % (sha256(first), sha256(second), len(second_bytes))))

        frames, rate_indexes, structure = adts_walk(first_bytes)
        if structure is None:
            expected_index = ADTS_SAMPLE_RATES.index(rate)
            if rate_indexes != [expected_index]:
                structure = "sample-rate index %s, expected [%d]" % (rate_indexes, expected_index)
        failures += check(
            "adts-structure",
            structure is None and frames > 0,
            structure if structure is not None
            else "%d frames, frame lengths sum to %d bytes" % (frames, size))

        failures += check(
            "self-report",
            structure is None and report["frames"] == frames and report["bytes"] == size,
            "independent parse stopped at frame %d (%s); summary says %d frames / %d bytes"
            % (frames, structure, report["frames"], report["bytes"])
            if structure is not None else
            "summary %d frames / %d bytes, independent parse %d frames / %d bytes"
            % (report["frames"], report["bytes"], frames, size))

        fields = probe_stream(args.ffprobe, first)
        failures += check(
            "stream-identity",
            fields.get("codec_name") == "aac" and fields.get("profile") == "LC"
            and fields.get("sample_rate") == str(rate)
            and fields.get("channels") == str(channels),
            "ffprobe: %s %s, %s Hz, %s channels (fixture: %d Hz, %d channels)"
            % (fields.get("codec_name"), fields.get("profile"), fields.get("sample_rate"),
               fields.get("channels"), rate, channels))

        raw = os.path.join(args.work_dir, name + ".s16le")
        out = run([args.ffmpeg, "-nostdin", "-hide_banner", "-v", "error",
                   "-err_detect", "explode", "-xerror", "-y", "-i", first,
                   "-f", "s16le", "-c:a", "pcm_s16le", raw])
        errors = out.stderr.decode("utf-8", "replace").strip()
        decoded_ok = out.returncode == 0 and errors == "" and os.path.isfile(raw)
        failures += check(
            "decode",
            decoded_ok,
            "ffmpeg exit status %d, error output %s"
            % (out.returncode, "empty" if errors == "" else repr(errors[:300])))

        decoded_samples = os.path.getsize(raw) // 2 // channels if decoded_ok else 0
        expected_frames = -(-(input_frames + ENCODER_DELAY_SAMPLES) // FRAME_LENGTH)
        padding = decoded_samples - ENCODER_DELAY_SAMPLES - input_frames
        count_ok = (decoded_ok and structure is None and frames == expected_frames
                    and decoded_samples == frames * FRAME_LENGTH
                    and 0 <= padding < FRAME_LENGTH)
        if structure is None:
            count_detail = (
                "decoded %d samples/channel = %d frames x %d; expected ceil((%d + %d) / %d) = %d "
                "frames; %d priming + %d signal + %d flush padding"
                % (decoded_samples, frames, FRAME_LENGTH, input_frames, ENCODER_DELAY_SAMPLES,
                   FRAME_LENGTH, expected_frames, ENCODER_DELAY_SAMPLES, input_frames, padding))
        else:
            count_detail = (
                "decoded %d samples/channel; expected %d frames x %d = ceil((%d + %d) / %d) x %d "
                "but the ADTS parse is invalid (see adts-structure)"
                % (decoded_samples, expected_frames, FRAME_LENGTH, input_frames,
                   ENCODER_DELAY_SAMPLES, FRAME_LENGTH, FRAME_LENGTH))
        failures += check("sample-count", count_ok, count_detail)

        lag, ncc = None, 0.0
        if decoded_ok:
            try:
                lag, ncc = alignment(load_mono(src, channels, True),
                                     load_mono(raw, channels, False), rate, input_frames)
            except ValueError:
                lag = None
        failures += check(
            "alignment",
            lag == ENCODER_DELAY_SAMPLES and ncc >= ALIGN_MIN_NCC,
            "correlation peak %s, ncc %.5f (expected a unique peak at lag %d, ncc >= %.2f)"
            % ("not found" if lag is None else "at lag %d" % lag, ncc,
               ENCODER_DELAY_SAMPLES, ALIGN_MIN_NCC))

        verdict = "PASS" if failures == 0 else "FAIL"
        say("--- %s: %s (%d of 8 checks failed)" % (name, verdict, failures))
        rows.append((name, size, frames, decoded_samples, "-" if lag is None else lag, verdict))
        total_failures += failures

    checks = 8 * len(INVARIANT_FIXTURES)
    say("=== Quality invariants: %s (%d of %d checks failed) ==="
        % ("PASS" if total_failures == 0 else "FAIL", total_failures, checks))
    summary_lines.append("### Quality invariants (default VBR-%d, ffmpeg decode)" % DEFAULT_PROFILE)
    summary_lines.append("")
    summary_lines.append("| Fixture | Bytes | Frames | Decoded samples/ch | Alignment lag | Result |")
    summary_lines.append("|---|---:|---:|---:|---:|---|")
    for row in rows:
        summary_lines.append("| %s | %d | %d | %d | %s | **%s** |" % row)
    summary_lines.append("")
    return EXIT_PASS if total_failures == 0 else EXIT_FAIL


def run_ladder(args, conv, summary_lines):
    say("=== REPORT-ONLY PROPERTY (non-blocking): delivered-bitrate ladder, VBR-1..%d on %s ==="
        % (LADDER_PROFILES[-1], LADDER_FIXTURE))
    src = os.path.join(args.fixtures_dir, LADDER_FIXTURE + ".wav")
    if not os.path.isfile(src):
        raise ToolingError("fixture missing: %s" % src)
    _, rate, input_frames = wav_info(src)
    duration = input_frames / float(rate)
    rows = []
    for profile in LADDER_PROFILES:
        dst = os.path.join(args.work_dir, "ladder.vbr%d.adts" % profile)
        report = encode(conv, src, dst, profile)
        size = os.path.getsize(dst)
        rows.append((profile, report["nominal"], report["bandwidth"], size,
                     size * 8.0 / duration / 1000.0))

    say("  profile  nominal kbps  bandwidth Hz      bytes  delivered kbps  step kbps")
    previous = None
    decreasing, ties = [], []
    for profile, nominal, bandwidth, size, kbps in rows:
        if previous is None:
            step = "-"
        else:
            step = "%+.3f" % (kbps - previous)
            if kbps < previous:
                decreasing.append((profile, kbps, previous))
            elif kbps == previous:
                ties.append(profile)
        say("  VBR-%d    %11d  %12d  %9d  %14.3f  %s"
            % (profile, nominal, bandwidth, size, kbps, step))
        previous = kbps
    if decreasing:
        detail = "; ".join("VBR-%d delivers %.3f kbps after %.3f kbps" % item
                           for item in decreasing)
    elif ties:
        detail = "no decrease; equal bitrate at VBR-%s" % ", VBR-".join(map(str, ties))
    else:
        detail = "delivered bitrate increases at every step"
    verdict = "FAIL" if decreasing else "PASS"
    say("  REPORT-ONLY: %s — %s" % (verdict, detail))
    if decreasing:
        annotate("warning", "REPORT-ONLY: delivered-bitrate ladder is not monotonic on %s (%s)"
                 % (LADDER_FIXTURE, detail))

    summary_lines.append("### Delivered-bitrate ladder on `%s` (report-only)" % LADDER_FIXTURE)
    summary_lines.append("")
    summary_lines.append("| Profile | Nominal kbps | Bandwidth Hz | Bytes | Delivered kbps |")
    summary_lines.append("|---|---:|---:|---:|---:|")
    for profile, nominal, bandwidth, size, kbps in rows:
        summary_lines.append("| VBR-%d | %d | %d | %d | %.3f |"
                             % (profile, nominal, bandwidth, size, kbps))
    summary_lines.append("")
    summary_lines.append("**REPORT-ONLY: %s** — %s" % (verdict, detail))
    summary_lines.append("")
    return EXIT_PASS if not decreasing else EXIT_FAIL


def write_summary(path, lines):
    if path and lines:
        with open(path, "a", encoding="utf-8") as handle:
            handle.write("\n".join(lines) + "\n")


def parse_args(argv):
    parser = argparse.ArgumentParser(
        prog="quality-invariants.sh",
        description="Tier-1 quality invariants on the default encoder configuration "
                    "and a report-only delivered-bitrate ladder.")
    parser.add_argument("--only", choices=("invariants", "ladder", "all"), default="all",
                        help="which part to run (default: all)")
    parser.add_argument("--conv", help="aac-convert binary")
    parser.add_argument("--ffmpeg", default="ffmpeg", help="ffmpeg binary (default: from PATH)")
    parser.add_argument("--ffprobe", default="ffprobe", help="ffprobe binary (default: from PATH)")
    parser.add_argument("--fixtures-dir", help="directory holding the fixture WAV files")
    parser.add_argument("--work-dir", help="parent directory for scratch files "
                                           "(default: the system temporary directory)")
    parser.add_argument("--keep-work", action="store_true",
                        help="keep the scratch directory and print its path")
    parser.add_argument("--summary", help="append a Markdown report to this file "
                                          "(default: $GITHUB_STEP_SUMMARY when set)")
    return parser.parse_args(argv)


def main(argv):
    args = parse_args(argv)
    repo_root = os.environ.get("QUALITY_INVARIANTS_REPO_ROOT", "")
    if args.conv is None:
        args.conv = os.path.join(repo_root, "rust", "target", "release", "aac-convert")
    if args.fixtures_dir is None:
        args.fixtures_dir = os.path.join(repo_root, "rust", "src", "aac_enc", "testdata")

    if not os.path.isfile(args.conv) or not os.access(args.conv, os.X_OK):
        raise ToolingError("aac-convert not found or not executable: %s "
                           "(build it with: cargo build --locked --release -p aac-convert, from rust/)"
                           % args.conv)
    for tool in (args.ffmpeg, args.ffprobe):
        if shutil.which(tool) is None and not os.path.isfile(tool):
            raise ToolingError("%s not found" % tool)
    if args.work_dir and not os.path.isdir(args.work_dir):
        raise ToolingError("--work-dir does not exist: %s" % args.work_dir)

    say("tools: %s | %s | %s | python %s"
        % (tool_version([args.conv], "--version"),
           tool_version([args.ffmpeg], "-version"),
           tool_version([args.ffprobe], "-version"),
           ".".join(map(str, sys.version_info[:3]))))

    if args.work_dir:
        args.work_dir = tempfile.mkdtemp(prefix="ferrite-quality-invariants.", dir=args.work_dir)
    else:
        args.work_dir = tempfile.mkdtemp(prefix="ferrite-quality-invariants.")
    try:
        summary_path = args.summary or os.environ.get("GITHUB_STEP_SUMMARY") or ""
        summary_lines = []
        if args.only in ("invariants", "all"):
            status = run_invariants(args, args.conv, summary_lines)
            if status != EXIT_PASS or args.only == "invariants":
                write_summary(summary_path, summary_lines)
                return status
        ladder_status = run_ladder(args, args.conv, summary_lines)
        write_summary(summary_path, summary_lines)
        return ladder_status if args.only == "ladder" else EXIT_PASS
    finally:
        if args.keep_work:
            say("scratch directory kept: %s" % args.work_dir)
        else:
            shutil.rmtree(args.work_dir, ignore_errors=True)


try:
    sys.exit(main(sys.argv[1:]))
except ToolingError as exc:
    say("quality-invariants: TOOLING ERROR: %s" % exc)
    annotate("error", "quality-invariants tooling error: %s" % exc)
    sys.exit(EXIT_TOOLING)
PY

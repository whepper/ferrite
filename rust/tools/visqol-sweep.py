#!/usr/bin/env python3
"""Ferrite VBR 1-6 ViSQOL perceptual benchmark sweep.

Encodes the in-repo 48 kHz stereo fixtures with every available lane, decodes
each stream back to 48 kHz, applies the measured codec delay, scores each pair
with ViSQOL v3 in audio mode, and emits a Markdown + CSV table of bitrate
against MOS-LQO.

Methodology is the v0.7.0 OD-40 Sec.7 annex protocol, unchanged:

  * reference  = the repository fixture PCM, round-tripped through 16-bit FLAC
                 and verified bit-exact before encoding;
  * degraded   = the decoded stream with the measured leading codec delay
                 removed and truncated to the reference length;
  * alignment  = integer delay from global waveform NCC over +/-8192 samples,
                 then an independent residual search over +/-4096 samples on
                 the first 2 s that must return 0;
  * metric     = ViSQOL v3 audio mode, `--similarity_to_quality_model
                 model/libsvm_nu_svr_model.txt`, no `--use_speech_mode`, i.e.
                 48 kHz audio mode;
  * bitrate    = encoded file size x 8 / reference duration.

Two ViSQOL backends are supported and use identical flags:

  docker  `docker run --rm --platform linux/amd64 -v <dir>:/work --user ... -w
          /visqol jonashaag/visqol:v3 --batch_input_csv ...`
  bin     a `visqol` binary plus the SVR model run with the same arguments,
          for hosts without a Docker daemon. `--fetch-image-binary` extracts
          that binary and model from the pinned image digest over the registry
          API and verifies both SHA-256 values recorded in the v0.7.0 annex.

Requirements: python3, numpy, `aac-convert` (release build), and `ffmpeg`.
`afconvert` (Apple AAC) is used when present, otherwise that lane is skipped.
"""

import argparse
import csv
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.error
import urllib.request
import wave

import numpy as np

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DEFAULT_FIXTURES = os.path.join(REPO_ROOT, "rust", "src", "aac_enc", "testdata")
DEFAULT_CONV = os.path.join(REPO_ROOT, "rust", "target", "release", "aac-convert")

FIXTURES = (
    ("music", "m7-music-stereo-48k.wav"),
    ("speech-clean", "m7-speech-clean-stereo-48k.wav"),
    ("speech-pauses", "m7-speech-pauses-stereo-48k.wav"),
    ("eroica", "m8-music-eroica-stereo-48k.wav"),
)

LANES = ("fpe", "q31", "opus", "apple")
LANE_TITLES = {
    "fpe": "Ferrite FPE",
    "q31": "Ferrite Q31",
    "opus": "Opus",
    "apple": "Apple AAC",
}

NOMINAL_STEREO_KBPS = {1: 40, 2: 64, 3: 96, 4: 128, 5: 192, 6: 192}
SAMPLE_RATE = 48000
SEARCH_RADIUS = 8192
RESIDUAL_RADIUS = 4096
RESIDUAL_WINDOW = 2 * SAMPLE_RATE

IMAGE = "jonashaag/visqol:v3"
IMAGE_DIGEST = "sha256:693652aa4c919538ecfdd2759a813493e34f01216d20c4b6dcae2104f40658d1"
IMAGE_VISQOL_SHA256 = "568b4d8f26a74ad2d971e2d4d83bf752955b3958c6fe3c3e4bbf2537a89b3198"
MODEL_SHA256 = "1e8246ed33bf36dc5c859351f7110f2cd31f98661989715c0fcf974ec48d3e2e"
MODEL_RELPATH = os.path.join("model", "libsvm_nu_svr_model.txt")


def fresh(path):
    if os.path.exists(path):
        os.unlink(path)
    return path


def sha256_file(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def run(cmd, what=None):
    proc = subprocess.run(cmd, capture_output=True, text=True)
    if proc.returncode != 0:
        detail = (proc.stderr or proc.stdout or "").strip()[-1200:]
        raise SystemExit(
            "command failed (%s): %s\n%s"
            % (what or cmd[0], " ".join(str(c) for c in cmd), detail)
        )
    return proc


def resolve_ffmpeg(explicit):
    for candidate in (explicit, os.environ.get("VISQOL_SWEEP_FFMPEG"), shutil.which("ffmpeg")):
        if candidate and os.path.exists(candidate):
            return candidate
    try:
        import imageio_ffmpeg

        return imageio_ffmpeg.get_ffmpeg_exe()
    except Exception:
        raise SystemExit(
            "no ffmpeg found: install ffmpeg, set VISQOL_SWEEP_FFMPEG, or pass --ffmpeg"
        )


def read_wav(path):
    with wave.open(path, "rb") as handle:
        channels = handle.getnchannels()
        width = handle.getsampwidth()
        rate = handle.getframerate()
        frames = handle.getnframes()
        data = handle.readframes(frames)
    if width != 2:
        raise SystemExit("%s: expected 16-bit PCM, got %d-bit" % (path, width * 8))
    return np.frombuffer(data, dtype="<i2").reshape(-1, channels), rate


def write_wav(path, samples, rate=SAMPLE_RATE):
    with wave.open(path, "wb") as handle:
        handle.setnchannels(samples.shape[1])
        handle.setsampwidth(2)
        handle.setframerate(rate)
        handle.writeframes(samples.astype("<i2").tobytes())


def to_mono(samples):
    return samples.astype(np.float64).mean(axis=1)


def best_lag(reference, degraded, radius):
    length_ref = len(reference)
    length_deg = len(degraded)
    size = 1 << int(np.ceil(np.log2(length_ref + length_deg)))
    correlation = np.fft.irfft(
        np.conj(np.fft.rfft(reference, size)) * np.fft.rfft(degraded, size), size)
    lags = np.arange(-radius, radius + 1)
    forward = np.clip(lags, 0, size - 1)
    backward = np.clip(size + lags, 0, size - 1)
    dots = np.where(lags >= 0, correlation[forward], correlation[backward])
    cum_ref = np.concatenate([[0.0], np.cumsum(reference * reference)])
    cum_deg = np.concatenate([[0.0], np.cumsum(degraded * degraded)])
    ref_start = np.maximum(0, -lags)
    deg_start = np.maximum(0, lags)
    span = np.minimum(length_ref - ref_start, length_deg - deg_start)
    valid = span > 0
    energy_ref = np.zeros_like(dots)
    energy_deg = np.zeros_like(dots)
    energy_ref[valid] = cum_ref[ref_start[valid] + span[valid]] - cum_ref[ref_start[valid]]
    energy_deg[valid] = cum_deg[deg_start[valid] + span[valid]] - cum_deg[deg_start[valid]]
    denominator = np.sqrt(energy_ref * energy_deg)
    ncc = np.where(denominator > 0, dots / np.where(denominator > 0, denominator, 1.0), 0.0)
    return int(lags[int(np.argmax(ncc))])


def ncc_at(reference, degraded, lag):
    start_ref = max(0, -lag)
    start_deg = max(0, lag)
    span = min(len(reference) - start_ref, len(degraded) - start_deg)
    ref_slice = reference[start_ref:start_ref + span]
    deg_slice = degraded[start_deg:start_deg + span]
    denominator = np.sqrt(np.dot(ref_slice, ref_slice) * np.dot(deg_slice, deg_slice))
    if denominator == 0:
        return 0.0
    return float(np.dot(ref_slice, deg_slice) / denominator)


def residual_lag(reference, degraded, radius):
    span = min(RESIDUAL_WINDOW, len(reference), len(degraded))
    ref_slice = reference[:span]
    lags = np.arange(-radius, radius + 1)
    best = (0, -2.0)
    for lag in lags:
        if lag < 0:
            ref_part = ref_slice[-lag:]
            deg_part = degraded[: len(ref_part)]
        else:
            deg_part = degraded[lag: lag + span]
            ref_part = ref_slice[: len(deg_part)]
        if len(ref_part) < span // 2:
            continue
        denominator = np.sqrt(np.dot(ref_part, ref_part) * np.dot(deg_part, deg_part))
        if denominator == 0:
            continue
        score = float(np.dot(ref_part, deg_part) / denominator)
        if score > best[1]:
            best = (int(lag), score)
    return best[0], best[1]


def align(reference_mono, degraded, radius=SEARCH_RADIUS):
    mono = to_mono(degraded)
    measured = best_lag(reference_mono, mono, radius)
    lag = measured
    target = len(reference_mono)
    if lag < 0:
        mono = np.concatenate([np.zeros(-lag), mono])
        degraded = np.concatenate(
            [np.zeros((-lag, degraded.shape[1]), dtype=degraded.dtype), degraded])
        lag = 0
    if len(mono) - lag < target:
        padding = target - (len(mono) - lag)
        mono = np.concatenate([mono, np.zeros(padding)])
        degraded = np.concatenate(
            [degraded, np.zeros((padding, degraded.shape[1]), dtype=degraded.dtype)])
    aligned_mono = mono[lag: lag + target]
    ncc = ncc_at(reference_mono, mono, lag)
    residual, residual_ncc = residual_lag(reference_mono, aligned_mono, RESIDUAL_RADIUS)
    return degraded[lag: lag + target], measured, lag, ncc, residual, residual_ncc


class Fixture:
    def __init__(self, label, path, work):
        self.label = label
        self.path = path
        samples, rate = read_wav(path)
        if rate != SAMPLE_RATE:
            raise SystemExit("%s: expected %d Hz, got %d" % (path, SAMPLE_RATE, rate))
        if samples.shape[1] != 2:
            raise SystemExit("%s: expected stereo, got %d channels" % (path, samples.shape[1]))
        self.samples = samples
        self.frames = samples.shape[0]
        self.seconds = self.frames / float(SAMPLE_RATE)
        self.mono = to_mono(samples)
        self.work = work
        self.flac = os.path.join(work, "%s.flac" % label)
        self.reference_wav = os.path.join(work, "%s.ref.wav" % label)

    def prepare(self, ffmpeg):
        run([ffmpeg, "-y", "-v", "error", "-i", self.path, "-c:a", "flac",
             fresh(self.flac)], "flac encode")
        run([ffmpeg, "-y", "-v", "error", "-i", self.flac, fresh(self.reference_wav)],
            "flac decode")
        roundtrip, _ = read_wav(self.reference_wav)
        if not np.array_equal(roundtrip, self.samples):
            raise SystemExit("%s: FLAC round trip is not bit-exact" % self.label)


def encode_ferrite(conv, fixture, engine, vbr, work):
    suffix = "fpe" if engine == "fpe" else "q31"
    out = fresh(os.path.join(work, "%s.%s.vbr%d.adts" % (fixture.label, suffix, vbr)))
    proc = run([conv, "--format", "adts", "--vbr", str(vbr), "--engine", engine,
                fixture.flac, out], "aac-convert")
    line = [row for row in proc.stdout.splitlines() if row.startswith("converted")]
    summary = line[-1].strip() if line else ""
    summary = summary.replace(fixture.flac, os.path.basename(fixture.flac))
    return out, summary.replace(out, os.path.basename(out))


def encode_opus(ffmpeg, fixture, vbr, target_kbps, work):
    out = fresh(os.path.join(work, "%s.opus.vbr%d.%dk.opus" % (fixture.label, vbr, target_kbps)))
    run([ffmpeg, "-y", "-v", "error", "-i", fixture.flac, "-c:a", "libopus",
         "-b:a", "%dk" % target_kbps, "-vbr", "constrained", "-ar", str(SAMPLE_RATE), out],
        "libopus encode")
    return out


APPLE_MIN_BPS = 64000
APPLE_TOLERANCE = 0.015
APPLE_MAX_PROBES = 6


def encode_apple(afconvert, fixture, vbr, target_kbps, work):
    # Strategy 3 (VBR) ignores -b entirely on current macOS afconvert (the
    # output size is identical for every -b, and -q selects one of three
    # coarse rates), so it cannot be rate-matched. Strategy 2
    # (VBR_constrained) honours -b only approximately, so calibrate -b
    # against the measured file size: probe, scale -b by target/measured,
    # and keep the file closest to the target. afconvert rejects stereo
    # -b below APPLE_MIN_BPS, which floors the achievable rate when the
    # target itself is lower; the measured rate in the CSV is the record.
    out = fresh(os.path.join(work, "%s.apple.vbr%d.%dk.m4a" % (fixture.label, vbr, target_kbps)))
    probe = out + ".probe.m4a"
    requested = max(APPLE_MIN_BPS, target_kbps * 1000)
    best_error = None
    for _ in range(APPLE_MAX_PROBES):
        run([afconvert, "-f", "m4af", "-d", "aac", "-s", "2",
             "-b", str(requested), fixture.flac, fresh(probe)], "afconvert")
        measured_kbps = os.path.getsize(probe) * 8 / fixture.seconds / 1000.0
        error = abs(measured_kbps - target_kbps) / target_kbps
        if best_error is None or error < best_error:
            best_error = error
            shutil.copyfile(probe, out)
        if error <= APPLE_TOLERANCE:
            break
        adjusted = max(APPLE_MIN_BPS,
                       int(round(requested * target_kbps / measured_kbps)))
        if adjusted == requested:
            break
        requested = adjusted
    if os.path.exists(probe):
        os.unlink(probe)
    return out


def decode(ffmpeg, source, work):
    raw = source + ".s16le"
    run([ffmpeg, "-y", "-v", "error", "-i", source, "-f", "s16le", "-acodec", "pcm_s16le",
         "-ar", str(SAMPLE_RATE), "-ac", "2", raw], "decode")
    data = np.fromfile(raw, dtype="<i2")
    if data.size % 2:
        raise SystemExit("%s: odd sample count" % raw)
    return data.reshape(-1, 2)


def payload_path(path, work, mode):
    if mode == "docker":
        return "/work/%s" % os.path.basename(path)
    return path


def visqol_command(args, batch_csv, results_csv, work):
    model = os.path.join(args.visqol_model_dir, MODEL_RELPATH)
    if args.visqol_mode == "docker":
        return ["docker", "run", "--rm", "--platform", "linux/amd64",
                "-v", "%s:/work" % work,
                "--user", "%d:%d" % (os.getuid(), os.getgid()),
                "-w", "/visqol", args.visqol_image,
                "--batch_input_csv", "/work/%s" % os.path.basename(batch_csv),
                "--results_csv", "/work/%s" % os.path.basename(results_csv),
                "--similarity_to_quality_model", model]
    return [args.visqol_bin,
            "--batch_input_csv", batch_csv,
            "--results_csv", results_csv,
            "--similarity_to_quality_model", model]


def docker_available():
    if not shutil.which("docker"):
        return False
    probe = subprocess.run(["docker", "info"], capture_output=True, text=True)
    return probe.returncode == 0


def registry_token(repository):
    return json.loads(urllib.request.urlopen(
        "https://auth.docker.io/token?service=registry.docker.io&scope=repository:%s:pull"
        % repository, timeout=60).read())["token"]


def registry_get(url, repository, attempts=6):
    last = None
    for attempt in range(attempts):
        headers = {"Authorization": "Bearer " + registry_token(repository)}
        try:
            return urllib.request.urlopen(
                urllib.request.Request(url, headers=headers), timeout=300)
        except urllib.error.HTTPError as error:
            last = error
            if error.code not in (401, 403, 429, 500, 502, 503, 504):
                raise
        except urllib.error.URLError as error:
            last = error
        time.sleep(min(2 ** attempt, 20))
    raise SystemExit("registry request failed after %d attempts: %s (%s)"
                     % (attempts, url, last))


def fetch_image_binary(destination, image=IMAGE):
    reference, tag = image.rsplit(":", 1)
    repository = reference
    for prefix in ("docker.io/", "index.docker.io/", "registry-1.docker.io/"):
        if repository.startswith(prefix):
            repository = repository[len(prefix):]
    manifest_url = "https://registry-1.docker.io/v2/%s/manifests/%s" % (repository, tag)
    manifest_bytes = registry_get(manifest_url, repository).read()
    digest = "sha256:" + hashlib.sha256(manifest_bytes).hexdigest()
    if digest != IMAGE_DIGEST:
        raise SystemExit("image digest mismatch: %s != %s" % (digest, IMAGE_DIGEST))
    manifest = json.loads(manifest_bytes)
    os.makedirs(destination, exist_ok=True)
    layer_dir = os.path.join(destination, "layers")
    os.makedirs(layer_dir, exist_ok=True)
    wanted = {"visqol/visqol", "visqol/%s" % MODEL_RELPATH}
    for index, layer in enumerate(manifest["layers"]):
        blob_path = os.path.join(layer_dir, "layer%02d.tar.gz" % index)
        url = "https://registry-1.docker.io/v2/%s/blobs/%s" % (repository, layer["digest"])
        if not os.path.exists(blob_path):
            with registry_get(url, repository) as response:
                with open(blob_path, "wb") as handle:
                    shutil.copyfileobj(response, handle)
        with tarfile.open(blob_path) as archive:
            for member in archive.getmembers():
                name = member.name[2:] if member.name.startswith("./") else member.name
                if name in wanted:
                    archive.extract(member, destination, filter="fully_trusted")
    binary = os.path.join(destination, "visqol", "visqol")
    model = os.path.join(destination, "visqol", MODEL_RELPATH)
    os.chmod(binary, 0o755)
    if sha256_file(binary) != IMAGE_VISQOL_SHA256:
        raise SystemExit("extracted visqol binary does not match the pinned SHA-256")
    if sha256_file(model) != MODEL_SHA256:
        raise SystemExit("extracted SVR model does not match the pinned SHA-256")
    return binary, model


def score(args, pairs, work):
    batch_csv = os.path.join(work, "batch.csv")
    results_csv = os.path.join(work, "results.csv")
    with open(batch_csv, "w", newline="") as handle:
        writer = csv.writer(handle)
        writer.writerow(["reference", "degraded"])
        for reference, degraded in pairs:
            writer.writerow([payload_path(reference, work, args.visqol_mode),
                             payload_path(degraded, work, args.visqol_mode)])
    if os.path.exists(results_csv):
        os.unlink(results_csv)
    proc = run(visqol_command(args, batch_csv, results_csv, work), "visqol")
    conformance = ""
    for row in (proc.stdout or "").splitlines():
        if "conformance version" in row:
            conformance = row.strip()
    with open(results_csv) as handle:
        rows = list(csv.DictReader(handle))
    if len(rows) != len(pairs):
        raise SystemExit("visqol returned %d rows for %d pairs" % (len(rows), len(pairs)))
    return [float(row["moslqo"]) for row in rows], conformance


def sweep(args):
    ffmpeg = resolve_ffmpeg(args.ffmpeg)
    work = os.path.abspath(args.work)
    os.makedirs(work, exist_ok=True)
    conv = os.path.abspath(args.conv)
    if not os.path.exists(conv):
        raise SystemExit("aac-convert not found at %s (cargo build --release -p aac-convert)"
                         % conv)
    afconvert = shutil.which("afconvert")
    lanes = [lane for lane in args.lanes.split(",") if lane]
    for lane in lanes:
        if lane not in LANES:
            raise SystemExit("unknown lane %r (choose from %s)" % (lane, ",".join(LANES)))
    if "apple" in lanes and not afconvert:
        print("skip lane apple: afconvert not available (macOS only)")
        lanes.remove("apple")
    if "opus" in lanes:
        probe = subprocess.run([ffmpeg, "-hide_banner", "-encoders"], capture_output=True,
                               text=True)
        if "libopus" not in probe.stdout:
            print("skip lane opus: ffmpeg has no libopus encoder")
            lanes.remove("opus")
    vbrs = [int(value) for value in args.vbr.split(",") if value]

    fixtures = []
    for label, filename in FIXTURES:
        if label not in args.fixtures.split(","):
            continue
        path = os.path.join(os.path.abspath(args.fixtures_dir), filename)
        if not os.path.exists(path):
            raise SystemExit("fixture not found: %s" % path)
        fixture = Fixture(label, path, work)
        fixture.prepare(ffmpeg)
        fixtures.append(fixture)
    if not fixtures:
        raise SystemExit("no fixtures selected")

    needed = set(lanes)
    if needed & {"opus", "apple"}:
        needed.add("fpe")
    encoded = {}
    for fixture in fixtures:
        for vbr in vbrs:
            for engine in sorted(needed & {"fpe", "q31"}):
                path, summary = encode_ferrite(conv, fixture, engine, vbr, work)
                encoded[(fixture.label, engine, vbr)] = {
                    "path": path,
                    "bytes": os.path.getsize(path),
                    "summary": summary,
                }
        for vbr in vbrs:
            target = int(round(encoded[(fixture.label, "fpe", vbr)]["bytes"] * 8
                               / fixture.seconds / 1000.0))
            if "opus" in lanes:
                path = encode_opus(ffmpeg, fixture, vbr, target, work)
                encoded[(fixture.label, "opus", vbr)] = {
                    "path": path, "bytes": os.path.getsize(path), "target": target}
            if "apple" in lanes:
                path = encode_apple(afconvert, fixture, vbr, target, work)
                encoded[(fixture.label, "apple", vbr)] = {
                    "path": path, "bytes": os.path.getsize(path), "target": target}

    pairs = []
    rows = []
    for fixture in fixtures:
        for vbr in vbrs:
            for lane in lanes:
                item = encoded[(fixture.label, lane, vbr)]
                decoded = decode(ffmpeg, item["path"], work)
                aligned, measured, lag, ncc, residual, residual_ncc = align(
                    fixture.mono, decoded)
                degraded_wav = os.path.join(
                    work, "%s.%s.vbr%d.deg.wav" % (fixture.label, lane, vbr))
                write_wav(degraded_wav, aligned)
                pairs.append((fixture.reference_wav, degraded_wav))
                rows.append({
                    "fixture": fixture.label,
                    "lane": lane,
                    "vbr": vbr,
                    "target_kbps": item.get("target", NOMINAL_STEREO_KBPS[vbr]),
                    "bytes": item["bytes"],
                    "kbps": item["bytes"] * 8 / fixture.seconds / 1000.0,
                    "lag_measured": measured,
                    "lag": lag,
                    "ncc": ncc,
                    "residual_lag": residual,
                    "residual_ncc": residual_ncc,
                    "conformance": "",
                    "summary": item.get("summary", ""),
                })
        ceiling_pairs = (fixture.reference_wav, fixture.reference_wav)
        pairs.append(ceiling_pairs)
        rows.append({
            "fixture": fixture.label, "lane": "identical", "vbr": 0, "target_kbps": 0,
            "bytes": 0, "kbps": float("nan"), "lag_measured": 0, "lag": 0, "ncc": 1.0,
            "residual_lag": 0, "residual_ncc": 1.0, "conformance": "", "summary": "",
        })

    moslqo, conformance = score(args, pairs, work)
    for row, value in zip(rows, moslqo):
        row["moslqo"] = value
        row["conformance"] = conformance

    csv_path = os.path.abspath(args.out_csv)
    with open(csv_path, "w", newline="") as handle:
        writer = csv.writer(handle)
        writer.writerow(["fixture", "lane", "vbr", "target_kbps", "bytes", "kbps", "moslqo",
                         "lag_measured", "lag_applied", "residual_lag", "ncc",
                         "residual_ncc", "encoder_summary"])
        for row in rows:
            writer.writerow([
                row["fixture"], row["lane"], row["vbr"], row["target_kbps"], row["bytes"],
                "%.3f" % row["kbps"], "%.5f" % row["moslqo"], row["lag_measured"],
                row["lag"], row["residual_lag"], "%.6f" % row["ncc"],
                "%.6f" % row["residual_ncc"], row["summary"],
            ])
    markdown = render(rows, fixtures, vbrs, lanes, conformance)
    if args.out_md:
        with open(os.path.abspath(args.out_md), "w") as handle:
            handle.write(markdown)
    else:
        sys.stdout.write(markdown)
    print("wrote %s" % csv_path, file=sys.stderr)


def table(rows, fixtures, vbrs, lanes, mode):
    index = {}
    for row in rows:
        index[(row["fixture"], row["lane"], row["vbr"])] = row
    header = ["Profile"]
    for lane in lanes:
        if mode == "kbps":
            header.extend(["%s kbps" % LANE_TITLES[lane], "MOS-LQO"])
        else:
            header.append("%s MOS-LQO" % LANE_TITLES[lane])
    lines = ["| " + " | ".join(header) + " |", "|" + "|".join(
        ["---"] + ["---:"] * (len(header) - 1)) + "|"]
    for vbr in vbrs:
        cells = ["VBR-%d" % vbr]
        for lane in lanes:
            values = [index[(label, lane, vbr)] for label in fixtures
                      if (label, lane, vbr) in index]
            rate = float(np.mean([value["kbps"] for value in values])) if values else None
            mos = float(np.mean([value["moslqo"] for value in values])) if values else None
            if mode == "kbps":
                cells.extend(["%.2f" % rate if rate else "-", "%.4f" % mos if mos else "-"])
            else:
                cells.append("%.4f" % mos if mos else "-")
        lines.append("| " + " | ".join(cells) + " |")
    return "\n".join(lines)


def per_fixture(rows, fixture, vbrs, lanes):
    index = {}
    for row in rows:
        if row["fixture"] == fixture.label:
            index[(row["lane"], row["vbr"])] = row
    header = ["Profile"]
    for lane in lanes:
        header.extend(["%s kbps" % LANE_TITLES[lane], "MOS-LQO"])
    lines = ["| " + " | ".join(header) + " |", "|" + "|".join(
        ["---"] + ["---:"] * (len(header) - 1)) + "|"]
    for vbr in vbrs:
        cells = ["VBR-%d" % vbr]
        for lane in lanes:
            row = index.get((lane, vbr))
            if row:
                cells.extend(["%.2f" % row["kbps"], "%.4f" % row["moslqo"]])
            else:
                cells.extend(["-", "-"])
        lines.append("| " + " | ".join(cells) + " |")
    return "\n".join(lines)


def render(rows, fixtures, vbrs, lanes, conformance):
    labels = [fixture.label for fixture in fixtures]
    parts = []
    if conformance:
        parts.append("_%s_" % conformance)
        parts.append("")
    parts.append("## Mean across fixtures")
    parts.append("")
    parts.append(table(rows, labels, vbrs, lanes, "kbps"))
    parts.append("")
    parts.append("## Mean MOS-LQO")
    parts.append("")
    parts.append(table(rows, labels, vbrs, lanes, "mos"))
    for fixture in fixtures:
        parts.append("")
        parts.append("## %s" % fixture.label)
        parts.append("")
        parts.append(per_fixture(rows, fixture, vbrs, lanes))
    parts.append("")
    ceiling = [row for row in rows if row["lane"] == "identical"]
    if ceiling:
        values = ", ".join("%s %.5f" % (row["fixture"], row["moslqo"]) for row in ceiling)
        parts.append("Identical-pair ceiling: %s" % values)
    return "\n".join(parts) + "\n"


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="ViSQOL v3 perceptual sweep of Ferrite VBR 1-6 against external codecs")
    parser.add_argument("--fixtures-dir", default=DEFAULT_FIXTURES)
    parser.add_argument("--fixtures", default=",".join(label for label, _ in FIXTURES))
    parser.add_argument("--vbr", default=",".join(str(v) for v in range(1, 7)))
    parser.add_argument("--lanes", default=",".join(LANES))
    parser.add_argument("--conv", default=DEFAULT_CONV)
    parser.add_argument("--ffmpeg", default=None)
    parser.add_argument("--work", default=os.path.join(tempfile.gettempdir(), "visqol-sweep"))
    parser.add_argument("--out-csv", default="visqol-sweep.csv")
    parser.add_argument("--out-md", default=None)
    parser.add_argument("--visqol-mode", choices=("auto", "docker", "bin"), default="auto")
    parser.add_argument("--visqol-image", default=IMAGE)
    parser.add_argument("--visqol-bin", default="visqol")
    parser.add_argument("--visqol-model-dir", default="/visqol")
    parser.add_argument("--fetch-image-binary", default=None,
                        help="extract the pinned visqol binary + SVR model into this directory")
    parser.add_argument("--keep-work", action="store_true")
    args = parser.parse_args(argv)

    if args.fetch_image_binary:
        binary, model = fetch_image_binary(args.fetch_image_binary)
        print(binary)
        print(model)
        return 0

    if args.visqol_mode == "auto":
        args.visqol_mode = "docker" if docker_available() else "bin"
    if args.visqol_mode == "docker" and not docker_available():
        raise SystemExit("--visqol-mode docker requested but no Docker daemon is reachable")
    if args.visqol_mode == "bin":
        if not os.path.exists(args.visqol_bin):
            raise SystemExit(
                "no visqol binary at %s: install one, use --visqol-mode docker, or run "
                "--fetch-image-binary <dir> and pass --visqol-bin/--visqol-model-dir"
                % args.visqol_bin)
        model = os.path.join(args.visqol_model_dir, MODEL_RELPATH)
        if not os.path.exists(model):
            raise SystemExit("no SVR model at %s" % model)
        if sha256_file(model) != MODEL_SHA256:
            print("warning: SVR model SHA-256 differs from the pinned image model",
                  file=sys.stderr)
    print("visqol backend: %s" % args.visqol_mode, file=sys.stderr)
    try:
        return sweep(args) or 0
    finally:
        if not args.keep_work:
            shutil.rmtree(os.path.abspath(args.work), ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())

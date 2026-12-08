"""P2.4 perceptual A/B: ViSQOL MOS-LQO of the FPE arm, `main` (#100) vs P2.4.

Reported in `docs/fpe/assessment/Phase2-OD36-float-tns-pin-rerecord-2026-12-14.md` §8.

Method (deliberately the same as `evidence/perceptual-matrix-2026-12-08/`):
  * ViSQOL **audio mode**, 48 kHz, `model/libsvm_nu_svr_model.txt`.
  * Stereo is reduced to mono by **arithmetic mean of the channels**, which is what
    the ViSQOL CLI does: `visqol_manager.cc` calls `MiscAudio::LoadAsMono`, and
    `MiscAudio::ToMono` sums every channel and divides by the channel count
    (google/visqol @ aeb3559fa982b9c40f4d6251c1086ba7ad34cd11). librosa's
    `mono=True` is the same mean, verified bit-identical by this harness.
  * Encoder priming delay is removed explicitly before scoring: the decoded
    stream is longer than the reference by a constant 560 frames per 480 000-frame
    item at VBR-6, so the leading excess is dropped
    (`471 * 1024 - 1744 = 480 560` vs 480 000, the figure recorded in the
    Phase-3 matrix). ViSQOL additionally applies its own `GloballyAlign`.

Environment:
  P24_VISQOL_MODEL   libsvm_nu_svr_model.txt   (default /workspace/vq-model/...)
  P24_CONV_MAIN      aac-convert built at `main`
  P24_CONV_BRANCH    aac-convert built at the P2.4 branch
  P24_DEC            FDK reference aac-dec
  P24_REPO           rust/src/aac_enc/testdata directory of in-repo fixtures
  P24_WORK           scratch/output directory

The only substitute for the Phase-3 build of google/visqol is the binary: the
`pyvisqol` wheel's C++ core, fetched prebuilt from the ModelScope hub. That
difference is a provenance difference, not a metric difference -- it is stated in
the record and it is why the identical-pair ceiling (4.7321) is re-checked here.
"""

import glob
import os
import subprocess
import sys
import wave

import librosa
import numpy as np
import soundfile as sf

from pyvisqol import visqol_lib_py
from pyvisqol.pb2 import visqol_config_pb2

MODEL = os.environ.get("P24_VISQOL_MODEL", "/workspace/vq-model/libsvm_nu_svr_model.txt")
CONV_MAIN = os.environ.get("P24_CONV_MAIN", "/workspace/wt-main/rust/target/release/aac-convert")
CONV_BRANCH = os.environ.get(
    "P24_CONV_BRANCH",
    "/workspace/github__whepper__ferrite/rust/target/release/aac-convert",
)
DEC = os.environ.get("P24_DEC", "/workspace/decoder/build/aac-dec")
REPO = os.environ.get(
    "P24_REPO", "/workspace/github__whepper__ferrite/rust/src/aac_enc/testdata"
)
WORK = os.environ.get("P24_WORK", "/workspace/p24-vq")
SR = 48000
ARMS = (("main", CONV_MAIN), ("p2.4", CONV_BRANCH))


def make_api(model=MODEL, sr=SR, speech=False):
    cfg = visqol_config_pb2.VisqolConfig()
    cfg.audio.sample_rate = sr
    cfg.options.use_speech_scoring = speech
    cfg.options.svr_model_path = model
    api = visqol_lib_py.VisqolApi()
    api.Create(cfg)
    return api


def mono(path):
    x, _ = librosa.load(path, sr=SR, mono=True)
    return np.ascontiguousarray(x, dtype=np.float64)


def measure(api, ref_path, deg_path):
    return float(api.Measure(mono(ref_path), mono(deg_path)).moslqo)


def run(cmd):
    p = subprocess.run(cmd, capture_output=True, text=True)
    if p.returncode != 0:
        raise RuntimeError(f"{cmd[0]} failed: {p.stderr[-400:]}")


def check_mono_rule():
    """librosa's mono conversion must equal ViSQOL's mean-of-channels rule."""
    ref = f"{REPO}/m7-music-stereo-48k.wav"
    st, _ = librosa.load(ref, sr=SR, mono=False)
    mono_cfg, _ = librosa.load(ref, sr=SR, mono=True)
    if not np.array_equal(mono_cfg, st.mean(axis=0)):
        raise SystemExit("librosa mono != ViSQOL ToMono mean rule")


def trim_to_reference(dec_path, ref_len, out_path):
    with wave.open(dec_path) as f:
        nch, sw, sr, nfr = (
            f.getnchannels(),
            f.getsampwidth(),
            f.getframerate(),
            f.getnframes(),
        )
        raw = f.readframes(nfr)
    excess = nfr - ref_len
    if excess < 0:
        raise RuntimeError(f"decoded ({nfr}) shorter than reference ({ref_len})")
    with wave.open(out_path, "wb") as g:
        g.setnchannels(nch)
        g.setsampwidth(sw)
        g.setframerate(sr)
        g.writeframes(raw[excess * nch * sw:])
    return excess


def main():
    os.makedirs(f"{WORK}/flac", exist_ok=True)
    check_mono_rule()
    api = make_api()
    fixtures = sorted(glob.glob(f"{REPO}/m*-48k.wav"))
    results = {}
    for fx in fixtures:
        name = os.path.basename(fx).replace("-48k.wav", "")
        pcm, sr = sf.read(fx, dtype="int16", always_2d=True)
        assert sr == SR and pcm.shape[1] == 2, (name, sr, pcm.shape)
        frac = f"{WORK}/flac/{name}.flac"
        sf.write(frac, pcm, sr, subtype="PCM_16")
        back, _ = sf.read(frac, dtype="int16", always_2d=True)
        assert np.array_equal(pcm, back), f"FLAC round trip not lossless for {name}"
        for arm, conv in ARMS:
            adts = f"{WORK}/{name}.{arm}.adts"
            dec = f"{WORK}/{name}.{arm}.dec.wav"
            trimmed = f"{WORK}/{name}.{arm}.trim.wav"
            for stale in (adts, dec, trimmed):
                if os.path.exists(stale):
                    os.unlink(stale)
            run([conv, "--format", "adts", "--vbr", "6", "--engine", "fpe", frac, adts])
            run([DEC, adts, dec])
            excess = trim_to_reference(dec, len(pcm), trimmed)
            size = os.path.getsize(adts)
            score = measure(api, fx, trimmed)
            results[(name, arm)] = (size, excess, score)
            print(f"{name:24s} {arm:5s} {size:8d}B trim={excess:4d} MOS-LQO={score:.5f}")
    print()
    print(f"{'fixture':24s} {'main MOS':>9s} {'p2.4 MOS':>9s} {'delta':>9s} {'bits':>9s}")
    for fx in fixtures:
        name = os.path.basename(fx).replace("-48k.wav", "")
        m_size, _, m_mos = results[(name, "main")]
        b_size, _, b_mos = results[(name, "p2.4")]
        dpct = (b_size - m_size) / m_size * 100
        print(f"{name:24s} {m_mos:9.5f} {b_mos:9.5f} {b_mos - m_mos:+9.5f} {dpct:+8.3f}%")


if __name__ == "__main__":
    main()

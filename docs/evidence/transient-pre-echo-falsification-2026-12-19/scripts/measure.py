#!/usr/bin/env python3
"""Transient-mechanism measurement driver (stdlib only; ffmpeg for decode).

Usage: python3 measure.py <aac-convert-binary> <variant-tag> <work-root>
Encodes each signal at VBR-6 (ADTS, --engine fpe), decodes with ffmpeg to
16-bit WAV, and measures:
  mono transient signals: pre-onset RMS in windows before attack (dB re
    source burst RMS; castanet also re decoded attack peak), in-burst SNR
    after fixed lag-1600 alignment, delivered ADTS bitrate.
  music fixtures: delivered bitrate + full-file decoded SNR (lag-1600).
Also auto-estimates lag by correlation on p_burst (verification only).
Writes <work-root>/<tag>/results.json and prints a compact table.
"""
import wave, struct, math, os, sys, json, subprocess, shutil

SR = 48000
LAG = 1600
FFMPEG = "/opt/homebrew/bin/ffmpeg"
MS = SR // 1000

BASE = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-exp"
PSY = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/psy/p_burst.wav"
CAST = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/blackbox/src/castanet.wav"
SIGDIR = os.path.join(BASE, "signals")
M7 = os.path.join(BASE, "rust/src/aac_enc/testdata/m7-music-stereo-48k.wav")
M8 = os.path.join(BASE, "rust/src/aac_enc/testdata/m8-music-eroica-stereo-48k.wav")

BURST_ONSETS = [12000 + k * 24000 for k in range(10)]
CAST_ONSETS = [24000 + k * 24000 for k in range(20)]
BLEN = 192

def load_wav(p):
    w = wave.open(p)
    n, ch, fr, sw = w.getnframes(), w.getnchannels(), w.getframerate(), w.getsampwidth()
    raw = w.readframes(n); w.close()
    assert sw == 2, (p, sw)
    s = list(struct.unpack('<' + 'h' * (len(raw) // 2), raw))
    chans = [[s[i * ch + c] for i in range(n)] for c in range(ch)]
    return chans, fr

def db(x, ref):
    if x <= 0 or ref <= 0: return -999.0
    return 20 * math.log10(x / ref)

def rms_seg(x, a, b):
    a = max(0, a); b = min(len(x), b)
    if b <= a: return 0.0
    return math.sqrt(sum(v * v for v in x[a:b]) / (b - a))

def median(v):
    s = sorted(v); n = len(s)
    return s[n // 2] if n % 2 else 0.5 * (s[n // 2 - 1] + s[n // 2])

def run(cmd):
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError(f"cmd failed {cmd}\nstdout={r.stdout[-1500:]}\nstderr={r.stderr[-1500:]}")
    return r

def adts_kbps(path):
    d = open(path, 'rb').read()
    frames = 0; pos = 0
    while pos + 7 <= len(d):
        assert d[pos] == 0xFF and (d[pos + 1] & 0xF6) == 0xF0, "bad ADTS sync"
        ln = ((d[pos + 3] & 0x03) << 11) | (d[pos + 4] << 3) | (d[pos + 5] >> 5)
        frames += 1; pos += ln
    kbps = len(d) * 8 * SR / (frames * 1024) / 1000.0
    return kbps, frames, len(d)

def estimate_lag(src, dec, onset, blen=BLEN):
    """Best lag in [0,4000] maximising correlation of first burst."""
    s = src[onset:onset + blen]
    best = None
    for lag in range(0, 4001):
        d = dec[onset + lag:onset + lag + blen]
        if len(d) < blen: break
        c = sum(a * b for a, b in zip(s, d))
        if best is None or c > best[1]: best = (lag, c)
    return best[0]

def measure_mono(src_path, dec_path, onsets, kind):
    sch, _ = load_wav(src_path)
    dch, _ = load_wav(dec_path)
    x, y = sch[0], dch[0]
    if kind == 'burst':
        # pooled source burst RMS over the 192-sample bursts
        tot = sum(v * v for o in onsets for v in x[o:o + BLEN])
        burst_rms = math.sqrt(tot / (len(onsets) * BLEN))
        fit_len = BLEN
    else:  # castanet: reference = source RMS over first 4 ms after onset
        W = 4 * MS
        tot = sum(v * v for o in onsets for v in x[o:o + W])
        burst_rms = math.sqrt(tot / (len(onsets) * W))
        fit_len = W
    windows_ms = [(-25, -5), (-5, -3), (-3, 0), (-5, 0)]
    # Primary metric: pooled RMS over all attacks (avoids -inf/sentinel
    # artifacts of per-attack dB medians when windows are exactly silent).
    pre_re_burst = {}
    pre_re_burst_med = {}
    for (a, b) in windows_ms:
        segs = []
        tot = 0.0; cnt = 0
        for o in onsets:
            s0, s1 = o + LAG + a * MS, o + LAG + b * MS
            r = rms_seg(y, s0, s1)
            segs.append(r)
            tot += sum(v * v for v in y[max(0, s0):s1]); cnt += (s1 - max(0, s0))
        pooled = math.sqrt(tot / cnt) if cnt else 0.0
        pre_re_burst[f"{a}..{b}ms"] = round(db(pooled, burst_rms), 1)
        pre_re_burst_med[f"{a}..{b}ms"] = round(db(median(segs), burst_rms), 1)
    # castanet additionally re decoded attack peak (matches prior convention)
    pre_re_peak = {}
    if kind == 'castanet':
        peaks = []
        for o in onsets:
            d = o + LAG
            pk = max(range(d - 2 * MS, d + 6 * MS), key=lambda i: abs(y[i]))
            peaks.append(abs(y[pk]))
        med_pk = median(peaks)
        for (a, b) in [(-25, -5), (-5, 0)]:
            tot = 0.0; cnt = 0
            for o in onsets:
                s0, s1 = o + LAG + a * MS, o + LAG + b * MS
                tot += sum(v * v for v in y[max(0, s0):s1]); cnt += (s1 - max(0, s0))
            pooled = math.sqrt(tot / cnt) if cnt else 0.0
            pre_re_peak[f"{a}..{b}ms"] = round(db(pooled, med_pk), 1)
    # in-burst SNR, pooled over bursts, lag-aligned
    sig = 0.0; err = 0.0
    for o in onsets:
        for i in range(fit_len):
            sv = x[o + i]; dv = y[o + LAG + i]
            sig += sv * sv; err += (dv - sv) ** 2
    snr = 10 * math.log10(sig / err) if err > 0 else 999.0
    return {
        "burst_rms_dbfs": round(db(burst_rms, 32768.0), 2),
        "pre_re_burstRMS_dB": pre_re_burst,
        "pre_re_burstRMS_median_dB": pre_re_burst_med,
        "pre_re_decPeak_dB": pre_re_peak,
        "inburst_snr_dB": round(snr, 1),
    }

def measure_music(src_path, dec_path):
    sch, _ = load_wav(src_path)
    dch, _ = load_wav(dec_path)
    sig = 0.0; err = 0.0
    for c in range(len(sch)):
        x, y = sch[c], dch[c]
        n = min(len(x), len(y) - LAG)
        for i in range(n):
            dv = y[LAG + i] - x[i]
            sig += x[i] * x[i]; err += dv * dv
    return {"snr_dB": round(10 * math.log10(sig / err), 2) if err > 0 else 999.0}

def main():
    binary, tag, work_root = sys.argv[1], sys.argv[2], sys.argv[3]
    enc = os.path.join(work_root, tag, "enc"); dec = os.path.join(work_root, tag, "dec")
    if os.path.exists(os.path.join(work_root, tag)):
        shutil.rmtree(os.path.join(work_root, tag))
    os.makedirs(enc); os.makedirs(dec)

    signals = [
        ("burst", PSY, "burst", BURST_ONSETS),
        ("quiet45", os.path.join(SIGDIR, "quiet45.wav"), "burst", BURST_ONSETS),
        ("quiet50", os.path.join(SIGDIR, "quiet50.wav"), "burst", BURST_ONSETS),
        ("castanet", CAST, "castanet", CAST_ONSETS),
    ]
    music = [("m7", M7), ("m8", M8)]
    results = {"variant": tag, "binary": binary, "lag_fixed": LAG}

    for name, src, kind, onsets in signals:
        ep = os.path.join(enc, name + ".aac")
        run([binary, "--engine", "fpe", "--vbr", "6", "--format", "adts", src, ep])
        dp = os.path.join(dec, name + ".wav")
        run([FFMPEG, "-v", "error", "-y", "-i", ep, "-c:a", "pcm_s16le", dp])
        m = measure_mono(src, dp, onsets, kind)
        kb, nf, nb = adts_kbps(ep)
        m["delivered_kbps"] = round(kb, 1); m["adts_frames"] = nf; m["bytes"] = nb
        if name == "burst":
            sch, _ = load_wav(src); dch, _ = load_wav(dp)
            m["lag_estimated"] = estimate_lag(sch[0], dch[0], BURST_ONSETS[0])
        results[name] = m
        print(f"[{tag}] {name}: pre_re_burst={m['pre_re_burstRMS_dB']} pre_re_peak={m['pre_re_decPeak_dB']} "
              f"inburstSNR={m['inburst_snr_dB']}dB kbps={m['delivered_kbps']}")

    for name, src in music:
        ep = os.path.join(enc, name + ".aac")
        run([binary, "--engine", "fpe", "--vbr", "6", "--format", "adts", src, ep])
        dp = os.path.join(dec, name + ".wav")
        run([FFMPEG, "-v", "error", "-y", "-i", ep, "-c:a", "pcm_s16le", dp])
        m = measure_music(src, dp)
        kb, nf, nb = adts_kbps(ep)
        m["delivered_kbps"] = round(kb, 1); m["bytes"] = nb
        results[name] = m
        print(f"[{tag}] {name}: SNR={m['snr_dB']}dB kbps={m['delivered_kbps']}")

    out = os.path.join(work_root, tag, "results.json")
    json.dump(results, open(out, "w"), indent=2)
    print(f"[{tag}] wrote {out}")

if __name__ == "__main__":
    main()

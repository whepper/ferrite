#!/usr/bin/env python3
"""Transient-threshold measurement harness (oracle Methods, pooled argmax-lag 0..5000).

Usage: python3 measure.py <aac-convert-binary> <tag> [--vbr N] [--work SCR/work]
Encodes mono ADTS (FPE, VBR N), decodes ffmpeg pcm_s16le, measures:
  burst: pre3 [-3..0ms], last128, in-burst SNR (192 samples), kbps
  castanet: pre3 [-3..0ms] re first-4ms source RMS, last128, in-burst SNR (first 4ms), kbps
  quiet50: pre3, last128, [-25..-5], [-5..-3], [-3..0], in-burst SNR, kbps
  stereo: duplicated burst per-channel pre3/last128/inSNR + total kbps
Lag: pooled correlation argmax over all 10 burst onsets, search 0..5000,
determined per encode from the (mono or quiet) burst and used for both
burst and castanet. For quiet50 its own lag is used. Any encode/decode/ADTS
failure marks the signal INVALID (exit code non-zero only if all fail? no:
script exits 0 and records errors).
"""
import argparse, hashlib, json, math, os, shutil, struct, subprocess, sys, wave

SR = 48000
MS = SR // 1000
BLEN = 192
SCR = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-threshold-exp"
# Minimal ffmpeg 9.0.2 built in scratch from the cached source tarball; the
# Homebrew 9.0.2 binary on the host is currently unlaunchable (x265 dylib
# version drift, libx265.217 missing). Verified byte-identical decode output
# to the archived 2026-12-17 ffmpeg 9.0.2 decodes for transient-exp burst/castanet.
FFMPEG = os.path.join(SCR, "ffmpeg-src", "ffmpeg")
BURST_ONSETS = [12000 + k * 24000 for k in range(10)]
CAST_ONSETS = [24000 + k * 24000 for k in range(20)]


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def load_wav(p):
    w = wave.open(p)
    n, ch, fr, sw = w.getnframes(), w.getnchannels(), w.getframerate(), w.getsampwidth()
    raw = w.readframes(n)
    w.close()
    assert sw == 2, (p, sw)
    s = struct.unpack("<" + "h" * (len(raw) // 2), raw)
    chans = [[s[i * ch + c] for i in range(n)] for c in range(ch)]
    return chans, fr


def db(x, ref):
    if x <= 0 or ref <= 0:
        return -999.0
    return 20.0 * math.log10(x / ref)


def find_lag(src, dec, onsets, length=BLEN, maxlag=5000):
    segs = [src[o:o + length] for o in onsets]
    best_lag, best_c = 0, None
    for lag in range(0, maxlag + 1):
        c = 0
        ok = True
        for o, sg in zip(onsets, segs):
            d = dec[o + lag:o + lag + length]
            if len(d) < length:
                ok = False
                break
            c += sum(a * b for a, b in zip(sg, d))
        if ok and (best_c is None or c > best_c):
            best_lag, best_c = lag, c
    return best_lag, best_c


def pooled_rms(y, lag, onsets, a, b):
    tot = 0.0
    cnt = 0
    for o in onsets:
        s0 = max(0, o + lag + a)
        s1 = min(len(y), o + lag + b)
        if s1 > s0:
            tot += sum(v * v for v in y[s0:s1])
            cnt += s1 - s0
    return math.sqrt(tot / cnt) if cnt else 0.0


def adts_kbps(path):
    d = open(path, "rb").read()
    frames = 0
    pos = 0
    while pos + 7 <= len(d):
        if not (d[pos] == 0xFF and (d[pos + 1] & 0xF6) == 0xF0):
            raise ValueError("bad ADTS sync at %d" % pos)
        ln = ((d[pos + 3] & 3) << 11) | (d[pos + 4] << 3) | (d[pos + 5] >> 5)
        if ln < 7 or pos + ln > len(d):
            raise ValueError("bad ADTS frame length at %d" % pos)
        frames += 1
        pos += ln
    if pos != len(d):
        raise ValueError("trailing ADTS bytes")
    if frames == 0:
        raise ValueError("no ADTS frames")
    return len(d) * 8 * SR / (frames * 1024) / 1000.0, frames, len(d)


def mono_metrics(x, y, lag, onsets, br, blen=BLEN, extra_windows=None):
    pre3 = db(pooled_rms(y, lag, onsets, -3 * MS, 0), br)
    last128 = db(pooled_rms(y, lag, onsets, -128, 0), br)
    sig = 0.0
    err = 0.0
    for o in onsets:
        for i in range(blen):
            sv = x[o + i]
            dv = y[o + lag + i]
            sig += sv * sv
            err += (dv - sv) ** 2
    snr = 10 * math.log10(sig / err) if err > 0 else 999.0
    out = {
        "lag": lag,
        "pre3": round(pre3, 1),
        "last128": round(last128, 1),
        "inSNR": round(snr, 1),
    }
    if extra_windows:
        for (a, b, label) in extra_windows:
            out[label] = round(db(pooled_rms(y, lag, onsets, a, b), br), 1)
    return out


def run(cmd):
    return subprocess.run(cmd, capture_output=True, text=True)


def encode_decode(binary, vbr, src, outdir, name):
    ep = os.path.join(outdir, "enc", name + ".aac")
    dp = os.path.join(outdir, "dec", name + ".wav")
    r = run([binary, "--engine", "fpe", "--vbr", str(vbr), "--format", "adts", src, ep])
    rec = {"encode_rc": r.returncode}
    if r.returncode != 0:
        rec["error"] = "encode failed rc=%d: %s" % (
            r.returncode, (r.stderr or r.stdout)[-500:].strip())
        return None, None, rec
    if not os.path.exists(ep) or os.path.getsize(ep) == 0:
        rec["error"] = "encode produced no output"
        return None, None, rec
    r2 = run([FFMPEG, "-v", "error", "-y", "-i", ep, "-c:a", "pcm_s16le", dp])
    rec["decode_rc"] = r2.returncode
    if r2.returncode != 0 or not os.path.exists(dp):
        rec["error"] = "decode failed rc=%d: %s" % (r2.returncode, r2.stderr[-500:].strip())
        return None, None, rec
    try:
        kb, nf, nb = adts_kbps(ep)
    except Exception as e:
        rec["error"] = "ADTS parse failed: %s" % e
        return None, None, rec
    rec.update({"delivered_kbps": round(kb, 1), "adts_frames": nf, "bytes": nb})
    return ep, dp, rec


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("binary")
    ap.add_argument("tag")
    ap.add_argument("--vbr", type=int, default=6)
    ap.add_argument("--work", default=os.path.join(SCR, "work"))
    ap.add_argument("--skip-stereo", action="store_true")
    ap.add_argument("--skip-quiet", action="store_true")
    args = ap.parse_args()
    binary = os.path.abspath(args.binary)
    sigdir = os.path.join(SCR, "signals")
    outdir = os.path.join(args.work, args.tag)
    if os.path.exists(outdir):
        shutil.rmtree(outdir)
    os.makedirs(os.path.join(outdir, "enc"))
    os.makedirs(os.path.join(outdir, "dec"))
    results = {
        "tag": args.tag,
        "binary": binary,
        "binary_sha256": sha256(binary),
        "vbr": args.vbr,
        "ffmpeg": FFMPEG,
        "ffmpeg_sha256": sha256(FFMPEG),
        "signal_sha256": {f: sha256(os.path.join(sigdir, f)) for f in
                          ["burst.wav", "castanet.wav", "quiet50.wav", "burst_stereo.wav"]},
    }

    # --- mono burst -> lag source for burst + castanet ---
    src_burst = os.path.join(sigdir, "burst.wav")
    ep, dp, rec = encode_decode(binary, args.vbr, src_burst, outdir, "burst")
    if ep is None:
        results["burst"] = {"valid": False, **rec}
        lag = 0
        results["lag"] = None
    else:
        x = load_wav(src_burst)[0][0]
        y = load_wav(dp)[0][0]
        br = math.sqrt(sum(v * v for o in BURST_ONSETS for v in x[o:o + BLEN]) /
                       (len(BURST_ONSETS) * BLEN))
        lag, c = find_lag(x, y, BURST_ONSETS)
        m = mono_metrics(x, y, lag, BURST_ONSETS, br)
        m.update({"valid": True, "burst_rms_dbfs": round(db(br, 32768.0), 2),
                  "lag_corr": round(c, 1), **rec})
        results["burst"] = m
        results["lag"] = lag

    # --- castanet uses burst encode lag (oracle Methods) ---
    src_cast = os.path.join(sigdir, "castanet.wav")
    epc, dpc, recc = encode_decode(binary, args.vbr, src_cast, outdir, "castanet")
    if epc is None:
        results["castanet"] = {"valid": False, **recc}
    else:
        xc = load_wav(src_cast)[0][0]
        yc = load_wav(dpc)[0][0]
        brc = math.sqrt(sum(v * v for o in CAST_ONSETS for v in xc[o:o + BLEN]) /
                        (len(CAST_ONSETS) * BLEN))
        mc = mono_metrics(xc, yc, lag, CAST_ONSETS, brc)
        mc.update({"valid": True, "ref_rms_dbfs": round(db(brc, 32768.0), 2), **recc})
        results["castanet"] = mc

    # --- quiet50 ---
    if not args.skip_quiet:
        src_q = os.path.join(sigdir, "quiet50.wav")
        epq, dpq, recq = encode_decode(binary, args.vbr, src_q, outdir, "quiet50")
        if epq is None:
            results["quiet50"] = {"valid": False, **recq}
        else:
            xq = load_wav(src_q)[0][0]
            yq = load_wav(dpq)[0][0]
            brq = math.sqrt(sum(v * v for o in BURST_ONSETS for v in xq[o:o + BLEN]) /
                            (len(BURST_ONSETS) * BLEN))
            lagq, cq = find_lag(xq, yq, BURST_ONSETS)
            extra = [(-25 * MS, -5 * MS, "w-25..-5ms"),
                     (-5 * MS, -3 * MS, "w-5..-3ms"),
                     (-3 * MS, 0, "w-3..0ms")]
            mq = mono_metrics(xq, yq, lagq, BURST_ONSETS, brq, extra_windows=extra)
            mq.update({"valid": True, "lag_corr": round(cq, 1), **recq})
            results["quiet50"] = mq

    # --- stereo duplicated burst ---
    if not args.skip_stereo:
        src_s = os.path.join(sigdir, "burst_stereo.wav")
        eps, dps, recs = encode_decode(binary, args.vbr, src_s, outdir, "stereo")
        if eps is None:
            results["stereo"] = {"valid": False, **recs}
        else:
            xs = load_wav(src_s)[0]
            ys = load_wav(dps)[0]
            if len(ys) < 2:
                results["stereo"] = {"valid": False, **recs, "error": "decoded stereo has <2 channels"}
            else:
                chres = []
                for ch in range(2):
                    brs = math.sqrt(sum(v * v for o in BURST_ONSETS for v in xs[ch][o:o + BLEN]) /
                                    (len(BURST_ONSETS) * BLEN))
                    lags, cs = find_lag(xs[ch], ys[ch], BURST_ONSETS)
                    ms = mono_metrics(xs[ch], ys[ch], lags, BURST_ONSETS, brs)
                    chres.append(ms)
                results["stereo"] = {"valid": True, "ch": chres, **recs}

    os.makedirs(os.path.join(SCR, "results"), exist_ok=True)
    suffix = "" if args.vbr == 6 else "-vbr%d" % args.vbr
    out = os.path.join(SCR, "results", "results-%s%s.json" % (args.tag, suffix))
    with open(out, "w") as f:
        json.dump(results, f, indent=2)
    # compact print
    b = results.get("burst", {})
    c = results.get("castanet", {})
    q = results.get("quiet50", {})
    s = results.get("stereo", {})
    def fmt(kind, r):
        if not r.get("valid"):
            return "%s INVALID: %s" % (kind, r.get("error"))
        if kind == "quiet50":
            return ("quiet50 lag=%s pre3=%s last128=%s w-25..-5=%s w-5..-3=%s w-3..0=%s inSNR=%s kbps=%s" %
                    (r["lag"], r["pre3"], r["last128"], r.get("w-25..-5ms"), r.get("w-5..-3ms"),
                     r.get("w-3..0ms"), r["inSNR"], r["delivered_kbps"]))
        return "%s pre3=%s last128=%s inSNR=%s kbps=%s" % (
            kind, r.get("pre3"), r.get("last128"), r.get("inSNR"), r.get("delivered_kbps"))
    print("[%s vbr=%d] lag=%s | %s | %s | %s" %
          (args.tag, args.vbr, results.get("lag"), fmt("burst", b), fmt("castanet", c), fmt("quiet50", q)))
    if s:
        if s.get("valid"):
            print("[%s] stereo ch0=%s ch1=%s kbps=%s" %
                  (args.tag, s["ch"][0], s["ch"][1], s["delivered_kbps"]))
        else:
            print("[%s] stereo INVALID: %s" % (args.tag, s.get("error")))
    print("wrote", out)


if __name__ == "__main__":
    main()

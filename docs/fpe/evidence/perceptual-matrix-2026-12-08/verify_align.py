"""Independent alignment verification recorded per stream.

Adds to records.json, for each aligned pair:
  env_lag_ms / env_ncc     1 ms RMS-envelope cross-correlation peak (robust for
                           noise-like percussion, where waveform NCC is weak)
  onset_delta_ms           first 1 ms frame above -30 dB re peak, degraded
                           minus reference (0 ms == onsets land together)
  wide_residual_lag        waveform NCC argmax over +/-4096 samples on the first
                           2 s of the already-trimmed pair (0 == aligned)

Environment:
  PERCEPTUAL_WORK    directory holding records.json and the aligned WAV pairs
"""
import json
import os

import numpy as np
import soundfile as sf

HOP = 48  # 1 ms at 48 kHz
WORK = os.environ.get('PERCEPTUAL_WORK', '/tmp/perf/work')


def envelope(x, hop=HOP):
    n = len(x) // hop
    return np.sqrt(np.mean(x[: n * hop].reshape(n, hop, -1) ** 2, axis=(1, 2)))


def lag_env(xe, ye, max_lag=128):
    L = min(len(xe), len(ye))
    n = 1 << int(np.ceil(np.log2(2 * L)))
    X = np.fft.rfft(xe[:L], n)
    Y = np.fft.rfft(ye[:L], n)
    c = np.fft.irfft(Y * np.conj(X), n)
    cc = np.concatenate((c[-(max_lag + 1):], c[: max_lag + 1]))
    lags = np.arange(-max_lag, max_lag + 1)
    ncc = cc / np.sqrt(np.sum(xe[:L] ** 2) * np.sum(ye[:L] ** 2))
    i = int(np.argmax(np.abs(ncc)))
    return int(lags[i]), float(ncc[i])


def onset(x, thresh_db=-30.0, hop=HOP):
    e = envelope(x, hop)
    idx = np.where(e > np.max(e) * 10 ** (thresh_db / 20))[0]
    return int(idx[0]) if len(idx) else None


def residual_lag(x, y, max_lag=4096, seconds=2.0):
    L = int(seconds * 48000)
    x = x[:L]
    y = y[:L]
    n = 1 << int(np.ceil(np.log2(len(x) + len(y) + 1)))
    X = np.fft.rfft(x, n)
    Y = np.fft.rfft(y, n)
    c = np.fft.irfft(np.conj(X) * Y, n)
    lags = np.concatenate((np.arange(-max_lag, 0), np.arange(0, max_lag + 1)))
    cc = np.concatenate((c[np.arange(-max_lag, 0)], c[: max_lag + 1]))
    ncc = cc / np.sqrt(np.sum(x * x) * np.sum(y * y))
    i = int(np.argmax(np.abs(ncc)))
    return int(lags[i]), float(ncc[i])


def main():
    recs = json.load(open(f'{WORK}/records.json'))
    out = []
    for r in recs:
        ref, _ = sf.read(r['ref_out'], dtype='int16', always_2d=True)
        deg, _ = sf.read(r['deg_out'], dtype='int16', always_2d=True)
        assert len(ref) == len(deg), r['item']
        re_ = envelope(ref.astype(np.float64))
        de_ = envelope(deg.astype(np.float64))
        elag, encc = lag_env(re_, de_)
        ro = onset(ref.astype(np.float64))
        do = onset(deg.astype(np.float64))
        wl, _ = residual_lag(ref.mean(axis=1) / 32768.0, deg.mean(axis=1) / 32768.0)
        r['env_lag_ms'] = elag
        r['env_ncc'] = encc
        r['onset_delta_ms'] = None if ro is None or do is None else int(do - ro)
        r['wide_residual_lag'] = wl
        out.append(r)
        print(f"{r['item']:22s} {r['lane']:10s} vbr{r['vbr']} env_lag={elag:+4d}ms "
              f"env_ncc={encc:.5f} onset_delta={r['onset_delta_ms']}ms wide_resid={wl}",
              flush=True)
    json.dump(out, open(f'{WORK}/records.json', 'w'), indent=1)
    print('max |wide_residual_lag|', max(abs(r['wide_residual_lag']) for r in out))
    print('max |env_lag| ms', max(abs(r['env_lag_ms']) for r in out))


if __name__ == '__main__':
    main()

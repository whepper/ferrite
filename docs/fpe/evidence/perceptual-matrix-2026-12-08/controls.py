"""Deterministic 48 kHz stereo control fixtures for the perceptual matrix.

Uses an explicit LCG (Numerical Recipes constants) so the generated PCM does not
depend on any RNG library version. Every sample is reproducible from the seed.
"""
import numpy as np
import soundfile as sf

SR = 48000
DUR = 10.0


class Lcg:
    def __init__(self, seed):
        self.s = seed & 0xFFFFFFFF

    def uniform(self):
        self.s = (1664525 * self.s + 1013904223) & 0xFFFFFFFF
        return self.s / 2.0 ** 32

    def gauss(self):
        u1 = max(self.uniform(), 1e-9)
        u2 = self.uniform()
        return float(np.sqrt(-2.0 * np.log(u1)) * np.cos(2 * np.pi * u2))


def _noise(n, lcg):
    return np.array([lcg.gauss() for _ in range(n)], dtype=np.float64)


def percussion(seed=20261208):
    n = int(SR * DUR)
    lcg = Lcg(seed)
    out = np.zeros((n, 2))
    times = []
    t = 0.05
    while t < DUR - 0.2:
        times.append(t + 0.06 * lcg.uniform())
        t += 0.22 + 0.30 * lcg.uniform()
    for k, t0 in enumerate(times):
        i0 = int(t0 * SR)
        length = int(0.09 * SR)
        if i0 + length >= n:
            break
        burst = _noise(length, lcg)
        for ch in (0, 1):
            shift = 1 if ch == 0 else 2
            hp = np.concatenate((np.zeros(shift), np.diff(burst, n=shift)))
            env = np.exp(-np.arange(length) / (0.006 * SR))
            body = np.sin(2 * np.pi * (180 + 12 * (k % 5)) * np.arange(int(0.05 * SR)) / SR)
            body *= np.exp(-np.arange(int(0.05 * SR)) / (0.010 * SR)) * 0.35
            amp = 0.20 + 0.12 * lcg.uniform()
            seg = hp * env * amp
            out[i0:i0 + length, ch] += seg
            out[i0:i0 + len(body), ch] += body * amp
    click = np.zeros(n)
    for k in range(0, n - 480, 6000):
        click[k:k + 6] += (1.0 if (k // 6000) % 2 == 0 else -1.0) * 0.30
    out[:, 0] += click
    out[:, 1] += np.concatenate((np.zeros(1), click[:-1]))
    return _to_i16(out)


def quiet_passage(seed=20261209):
    n = int(SR * DUR)
    lcg = Lcg(seed)
    t = np.arange(n) / SR
    out = np.zeros((n, 2))
    seg = int(2.0 * SR)
    for idx, start in enumerate(range(0, n, seg)):
        stop = min(start + seg, n)
        m = stop - start
        tt = t[start:stop]
        kind = idx % 3
        if kind == 0:
            tone = 0.0022 * (np.sin(2 * np.pi * 220 * tt) + 0.6 * np.sin(2 * np.pi * 330 * tt)
                             + 0.4 * np.sin(2 * np.pi * 440 * tt))
        elif kind == 1:
            tone = 1e-5 * _noise(m, lcg)
        else:
            carrier = _noise(m, lcg)
            env = 0.5 + 0.5 * np.sin(2 * np.pi * 3.1 * tt)
            tone = 0.0018 * carrier * env
        out[start:stop, 0] += tone
        out[start:stop, 1] += tone * 0.92
    return _to_i16(out)


def _to_i16(x, peak_target=0.89):
    peak = np.max(np.abs(x))
    if peak > peak_target:
        x = x * (peak_target / peak)
    return np.clip(np.round(x * 32767.0), -32768, 32767).astype(np.int16)


if __name__ == '__main__':
    import sys
    dst = sys.argv[1] if len(sys.argv) > 1 else '.'
    for name, fn in (('percussion-transient-stereo-48k', percussion),
                     ('quiet-passage-stereo-48k', quiet_passage)):
        pcm = fn()
        sf.write(f'{dst}/{name}.wav', pcm, SR, subtype='PCM_16')
        print(name, pcm.shape, 'peak', int(np.max(np.abs(pcm))))

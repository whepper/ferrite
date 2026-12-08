import numpy as np, soundfile as sf


def load(path):
    d, sr = sf.read(path, dtype='int16', always_2d=True)
    return d.astype(np.float64) / 32768.0, sr


def find_lag(x, y, max_lag=8192):
    """Return d such that y[n] ~= x[n-d], with its normalised correlation."""
    L = int(min(len(x), len(y)))
    n = 1 << int(np.ceil(np.log2(len(x) + len(y) + 1)))
    X = np.fft.rfft(x[:L], n)
    Y = np.fft.rfft(y, n)
    c = np.fft.irfft(np.conj(X) * Y, n)
    lags = np.concatenate((np.arange(-max_lag, 0), np.arange(0, max_lag + 1)))
    cc = np.concatenate((c[np.arange(-max_lag, 0)], c[: max_lag + 1]))
    ex = np.sum(x[:L] * x[:L])
    p = np.concatenate(([0.0], np.cumsum(y * y)))
    start = np.clip(lags, 0, len(y) - L)
    ey = p[start + L] - p[start]
    ncc = cc / np.sqrt(ex * np.maximum(ey, 1e-20))
    best = int(np.argmax(np.abs(ncc)))
    return int(lags[best]), float(ncc[best]), lags, ncc


def align(ref, deg, max_lag=8192):
    """Trim deg so that deg_aligned[n] ~= ref[n]; return diagnostics + pair."""
    d, ncc, _, nccs = find_lag(ref.mean(axis=1), deg.mean(axis=1), max_lag)
    if d >= 0:
        r = ref[: len(ref) - d]
        g = deg[d: d + len(r)]
    else:
        g = deg[: len(deg) + d]
        r = ref[-d: -d + len(g)]
    n = min(len(r), len(g))
    r, g = r[:n], g[:n]
    ra, ga = r.mean(axis=1), g.mean(axis=1)
    half = len(ra) // 2
    dl, _, _, nl = find_lag(ra[half // 2: half], ga[half // 2: half], max_lag=64)
    zero_idx = int(np.where(np.arange(-64, 65) == 0)[0][0])
    return {
        'ref': r, 'deg': g, 'lag': d, 'ncc': ncc,
        'residual_lag': dl, 'residual_ncc_at_zero': float(nl[zero_idx]),
        'frames': n,
    }


if __name__ == '__main__':
    rng = np.random.default_rng(7)
    a = rng.standard_normal(5000)
    for true_d in (0, 37, -37, 1601):
        if true_d >= 0:
            b = np.concatenate((np.zeros(true_d), a))
        else:
            b = a[-true_d:]
        got, ncc, _, _ = find_lag(a, b, max_lag=8192)
        print('true', true_d, 'got', got, 'ncc', round(ncc, 6),
              'OK' if got == true_d else 'MISMATCH')


def align_i16(ref_i16, deg_i16, max_lag=8192):
    """Inter-sample alignment on int16 arrays; slices stay bit-exact."""
    x = ref_i16.mean(axis=1) / 32768.0
    y = deg_i16.mean(axis=1) / 32768.0
    d, ncc, _, _ = find_lag(x, y, max_lag)
    if d >= 0:
        r = ref_i16[: len(ref_i16) - d]
        g = deg_i16[d: d + len(r)]
    else:
        g = deg_i16[: len(deg_i16) + d]
        r = ref_i16[-d: -d + len(g)]
    n = min(len(r), len(g))
    r, g = r[:n], g[:n]
    ra = r.mean(axis=1) / 32768.0
    ga = g.mean(axis=1) / 32768.0
    half = len(ra) // 2
    dl, _, _, nl = find_lag(ra[half // 2: half], ga[half // 2: half], max_lag=64)
    zero_idx = 64
    return {'ref': r, 'deg': g, 'lag': d, 'ncc': ncc, 'residual_lag': dl,
            'residual_ncc_at_zero': float(nl[zero_idx]), 'frames': n}

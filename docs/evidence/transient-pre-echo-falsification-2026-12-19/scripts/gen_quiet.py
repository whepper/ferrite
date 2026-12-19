#!/usr/bin/env python3
"""Generate quiet-burst signals by scaling p_burst.wav (same waveform, lower level).

p_burst.wav: mono 48kHz 16-bit, 10x 4ms (192-sample) uniform-noise bursts in
silence, onsets at 12000 + k*24000, pooled burst RMS ~13800 LSB (-7.5 dBFS).
Quiet variants: int16 round(x * f) with f chosen so pooled burst RMS hits the
target dBFS exactly. Only the level changes; timing/shape identical.
"""
import wave, struct, math, os

SRC = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/psy/p_burst.wav"
OUTDIR = os.path.dirname(os.path.abspath(__file__))
ONSETS = [12000 + k * 24000 for k in range(10)]
BLEN = 192

def load(p):
    w = wave.open(p)
    n, ch, fr = w.getnframes(), w.getnchannels(), w.getframerate()
    raw = w.readframes(n); w.close()
    return list(struct.unpack('<' + 'h' * (len(raw) // 2), raw)), ch, fr

def burst_rms(s, ch):
    tot = 0.0; cnt = 0
    for o in ONSETS:
        for i in range(o * ch, (o + BLEN) * ch):
            tot += s[i] * s[i]; cnt += 1
    return math.sqrt(tot / cnt)

s, ch, fr = load(SRC)
r0 = burst_rms(s, ch)
print(f"source pooled burst RMS = {r0:.1f} LSB ({20*math.log10(r0/32768):.2f} dBFS)")

for target_db in (-45.0, -50.0):
    target = 32768.0 * 10 ** (target_db / 20)
    f = target / r0
    out = [max(-32768, min(32767, round(v * f))) for v in s]
    r = burst_rms(out, ch)
    name = f"quiet{int(-target_db)}.wav"
    p = os.path.join(OUTDIR, name)
    w = wave.open(p, 'wb')
    w.setnchannels(ch); w.setsampwidth(2); w.setframerate(fr)
    w.writeframes(struct.pack('<' + 'h' * len(out), *out)); w.close()
    print(f"{name}: factor={f:.6f} achieved RMS={r:.1f} LSB ({20*math.log10(r/32768):.2f} dBFS) -> {p}")

"""Encode, decode and time-align the perceptual matrix.

Environment (defaults are the values used for the 2026-12-08 record):
  PERCEPTUAL_CONV     aac-convert binary (release build)
  PERCEPTUAL_DEC      independent AAC decoder (FDK reference aac-dec)
  PERCEPTUAL_REPO     rust/src/aac_enc/testdata directory of in-repo fixtures
  PERCEPTUAL_CONTROLS directory holding the two generated control WAVs
  PERCEPTUAL_WORK     scratch/output directory
"""
import json
import os
import subprocess
import sys

import numpy as np
import soundfile as sf

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from align import align_i16  # noqa: E402

CONV = os.environ.get(
    'PERCEPTUAL_CONV',
    '/workspace/github__whepper__ferrite/rust/target/release/aac-convert')
DEC = os.environ.get('PERCEPTUAL_DEC', '/tmp/build-fdk/aac-dec')
REPO = os.environ.get(
    'PERCEPTUAL_REPO',
    '/workspace/github__whepper__ferrite/rust/src/aac_enc/testdata')
CONTROLS = os.environ.get('PERCEPTUAL_CONTROLS', '/tmp/perf/wav')
WORK = os.environ.get('PERCEPTUAL_WORK', '/tmp/perf/work')

ITEMS = [
    ('m7-music', f'{REPO}/m7-music-stereo-48k.wav'),
    ('speech-clean', f'{REPO}/m7-speech-clean-stereo-48k.wav'),
    ('speech-pauses', f'{REPO}/m7-speech-pauses-stereo-48k.wav'),
    ('eroica', f'{REPO}/m8-music-eroica-stereo-48k.wav'),
    ('percussion-transient', f'{CONTROLS}/percussion-transient-stereo-48k.wav'),
    ('quiet-passage', f'{CONTROLS}/quiet-passage-stereo-48k.wav'),
]

LANES = [
    ('fpe-dflt', ['--engine', 'fpe']),
    ('fpe-athon', ['--engine', 'fpe', '--no-ath']),
    ('fpe-noperc', ['--engine', 'fpe', '--no-perceptual']),
    ('q31', ['--engine', 'q31']),
]

VBRS = [2, 4, 6]


def adts_frames(path):
    data = open(path, 'rb').read()
    i = n = 0
    while i + 7 <= len(data):
        if data[i] != 0xFF or (data[i + 1] & 0xF0) != 0xF0:
            raise SystemExit(f'bad ADTS sync at {i} in {path}')
        flen = ((data[i + 3] & 0x03) << 11) | (data[i + 4] << 3) | (data[i + 5] >> 5)
        i += flen
        n += 1
    if i != len(data):
        raise SystemExit(f'ADTS walk ended at {i} != {len(data)} in {path}')
    return n


def run(cmd, clean_stderr=False):
    p = subprocess.run(cmd, capture_output=True, text=True)
    if p.returncode != 0:
        raise SystemExit(f'FAILED {cmd}\nstdout={p.stdout}\nstderr={p.stderr}')
    if clean_stderr and p.stderr.strip():
        raise SystemExit(f'UNEXPECTED STDERR {cmd}\n{p.stderr}')
    return p


def main():
    os.makedirs(WORK, exist_ok=True)
    for sub in ('flac', 'aac', 'dec', 'pair'):
        os.makedirs(f'{WORK}/{sub}', exist_ok=True)
    records = []
    for item, src in ITEMS:
        pcm, sr = sf.read(src, dtype='int16', always_2d=True)
        assert sr == 48000 and pcm.shape[1] == 2, (item, sr, pcm.shape)
        flac = f'{WORK}/flac/{item}.flac'
        sf.write(flac, pcm, sr, subtype='PCM_16', format='FLAC')
        back, _ = sf.read(flac, dtype='int16', always_2d=True)
        assert np.array_equal(pcm, back), f'FLAC round trip not lossless for {item}'
        for lane, flags in LANES:
            for vbr in VBRS:
                tag = f'{item}.{lane}.vbr{vbr}'
                aac = f'{WORK}/aac/{tag}.aac'
                out = run([CONV, '--format', 'adts', '--vbr', str(vbr), *flags, flac, aac])
                summary = out.stdout.strip().splitlines()[-1]
                wav = f'{WORK}/dec/{tag}.wav'
                run([DEC, aac, wav], clean_stderr=True)
                ref_wav = f'{WORK}/pair/{tag}.ref.wav'
                deg_wav = f'{WORK}/pair/{tag}.deg.wav'
                ref, _ = sf.read(flac, dtype='int16', always_2d=True)
                deg, _ = sf.read(wav, dtype='int16', always_2d=True)
                a = align_i16(ref, deg)
                sf.write(ref_wav, a['ref'], 48000, subtype='PCM_16')
                sf.write(deg_wav, a['deg'], 48000, subtype='PCM_16')
                bytes_ = os.path.getsize(aac)
                dur = a['frames'] / 48000.0
                rec = dict(item=item, lane=lane, vbr=vbr, summary=summary,
                           aac_bytes=bytes_, adts_frames=adts_frames(aac),
                           decoded_frames=len(deg), ref_frames=len(ref),
                           aligned_frames=a['frames'], lag=a['lag'], ncc=a['ncc'],
                           residual_lag=a['residual_lag'],
                           residual_ncc_at_zero=a['residual_ncc_at_zero'],
                           ref_out=ref_wav, deg_out=deg_wav,
                           kbps=bytes_ * 8 / dur / 1000.0)
                records.append(rec)
                print(f'{tag:44s} {bytes_:8d}B {rec["kbps"]:7.2f}kbps lag={a["lag"]:5d} '
                      f'ncc={a["ncc"]:.4f} resid={a["residual_lag"]:+d}', flush=True)
    json.dump(records, open(f'{WORK}/records.json', 'w'), indent=1)
    print('streams', len(records))


if __name__ == '__main__':
    main()

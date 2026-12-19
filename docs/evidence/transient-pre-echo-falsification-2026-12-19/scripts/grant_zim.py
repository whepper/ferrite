#!/usr/bin/env python3
import wave, struct, sys
import numpy as np
from pyohrli import Pyohrli, mos_from_zimtohrli
TD="/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-grant/repo/rust/src/aac_enc/testdata"
W="/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-grant/work"
def load(p):
    w=wave.open(p); n,ch=w.getnframes(),w.getnchannels(); raw=w.readframes(n); w.close()
    s=np.frombuffer(raw,dtype='<i2').astype(np.float32)/32768.0
    return s.reshape(n,ch)
zim=Pyohrli()
for tag in sys.argv[1].split(","):
    for name in ["m7","m8"]:
        src=f"{TD}/{'m7-music-stereo-48k' if name=='m7' else 'm8-music-eroica-stereo-48k'}.wav"
        ref=load(src); dec=load(f"{W}/{tag}/dec/{name}.wav")[1600:]
        n=min(len(ref),len(dec)); dists=[]
        for c in range(2):
            d=zim.distance(np.ascontiguousarray(ref[:n,c]),np.ascontiguousarray(dec[:n,c]))
            dists.append(float(d))
        mean=sum(dists)/2
        print(f"{tag} {name}: dist_l={dists[0]:.6f} dist_r={dists[1]:.6f} mean={mean:.6f} MOS={float(mos_from_zimtohrli(mean)):.4f}")

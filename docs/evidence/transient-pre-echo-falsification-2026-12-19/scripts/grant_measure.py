#!/usr/bin/env python3
import wave, struct, math, sys, json, os
SR=48000; BLEN=192
def load(p):
    w=wave.open(p); n,ch=w.getnframes(),w.getnchannels(); raw=w.readframes(n); w.close()
    s=list(struct.unpack('<'+'h'*(len(raw)//2),raw))
    return [[s[i*ch+c] for i in range(n)] for c in range(ch)]
def db(x,r): return -999.0 if x<=0 or r<=0 else 20*math.log10(x/r)
BON=[12000+k*24000 for k in range(10)]; CON=[24000+k*24000 for k in range(20)]
def find_lag(src,dec,onsets,maxlag=5000):
    best=(0,None)
    for lag in range(maxlag+1):
        c=0; ok=True
        for o in onsets:
            d=dec[o+lag:o+lag+BLEN]
            if len(d)<BLEN: ok=False; break
            c+=sum(a*b for a,b in zip(src[o:o+BLEN],d))
        if ok and (best[1] is None or c>best[1]): best=(lag,c)
    return best[0]
def pooled(y,lag,onsets,a,b):
    tot=0.0;cnt=0
    for o in onsets:
        for v in y[max(0,o+lag+a):o+lag+b]: tot+=v*v;cnt+=1
    return math.sqrt(tot/cnt) if cnt else 0.0
def adts(p):
    d=open(p,'rb').read(); fr=[];pos=0
    while pos+7<=len(d):
        if not (d[pos]==0xFF and (d[pos+1]&0xF6)==0xF0): break
        ln=((d[pos+3]&3)<<11)|(d[pos+4]<<3)|(d[pos+5]>>5); fr.append(ln); pos+=ln
    kb=len(d)*8*SR/(len(fr)*1024)/1000.0 if fr else 0
    return kb,fr
PSY="/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/psy/p_burst.wav"
CAST="/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/blackbox/src/castanet.wav"
TD="/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-grant/repo/rust/src/aac_enc/testdata"
def mono(tag,work):
    bx=load(PSY)[0]; by=load(f"{work}/{tag}/dec/burst.wav")[0]
    lag=find_lag(bx,by,BON)
    out={"lag":lag}
    for name,srcp,onsets in [("burst",PSY,BON),("castanet",CAST,CON)]:
        x=load(srcp)[0]; y=load(f"{work}/{tag}/dec/{name}.wav")[0]
        br=math.sqrt(sum(v*v for o in onsets for v in x[o:o+BLEN])/(len(onsets)*BLEN))
        sig=sum(x[o+i]**2 for o in onsets for i in range(BLEN)); err=sum((y[o+lag+i]-x[o+i])**2 for o in onsets for i in range(BLEN))
        kb,fr=adts(f"{work}/{tag}/enc/{name}.aac")
        atk=fr[12] if name=="burst" and len(fr)>12 else None
        out[name]={"pre3":round(db(pooled(y,lag,onsets,-144,0),br),1),"last128":round(db(pooled(y,lag,onsets,-128,0),br),1),
                   "inSNR":round(10*math.log10(sig/err),1),"kbps":round(kb,1),"atkB":atk,"maxB":max(fr) if fr else None}
    return out
def music(tag,work):
    out={}
    for name in ["m7","m8"]:
        srcp=f"{TD}/{'m7-music-stereo-48k' if name=='m7' else 'm8-music-eroica-stereo-48k'}.wav"
        xs=load(srcp); ys=load(f"{work}/{tag}/dec/{name}.wav"); sig=0.0;err=0.0
        for c in range(2):
            x,y=xs[c],ys[c]; n=min(len(x),len(y)-1600)
            for i in range(n): sig+=x[i]**2; err+=(y[1600+i]-x[i])**2
        kb,fr=adts(f"{work}/{tag}/enc/{name}.aac")
        out[name]={"SNR":round(10*math.log10(sig/err),2),"kbps":round(kb,1)}
    return out
work=sys.argv[1]; tags=sys.argv[2].split(",")
res={}
for t in tags:
    r=mono(t,work); r["music"]=music(t,work); res[t]=r
    b=r["burst"]; c=r["castanet"]; m=r["music"]
    print(f"{t}: lag={r['lag']} burst pre3={b['pre3']} last128={b['last128']} inSNR={b['inSNR']} kbps={b['kbps']} atkB={b['atkB']} | cast pre3={c['pre3']} inSNR={c['inSNR']} kbps={c['kbps']} | m7 {m['m7']['SNR']}/{m['m7']['kbps']} m8 {m['m8']['SNR']}/{m['m8']['kbps']}")
json.dump(res,open(f"{work}/results-{sys.argv[3]}.json","w"),indent=2)

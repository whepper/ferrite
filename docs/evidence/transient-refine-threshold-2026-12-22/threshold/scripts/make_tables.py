#!/usr/bin/env python3
import json, os
SCR = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-threshold-exp"
d = json.load(open(os.path.join(SCR, "results", "combined-results.json")))
tags = ["baseline","T1-075","T1-050","T1-025","T2-15","T2-30","T2-60","T3-3","T3-6"]
base = d["variants"]["baseline"]["results"]
print("TAGS:", tags)
print("BIN_SHA:")
for t in tags:
    v = d["variants"].get(t)
    if not v: continue
    ts = v["trace_summary"]["signals"]
    crashes = [ts[n]["crash_frame_count"] for n in ["burst","castanet","quiet50","stereo"]]
    invalids = [not v["results"][n].get("valid", False) for n in ["burst","castanet","quiet50","stereo"]]
    print(t, v["binary_sha256"], "crashes", crashes, "invalid", invalids)
print("\nORACLE TABLE:")
for t in tags:
    v = d["variants"].get(t)
    if not v: continue
    r = v["results"]
    b,c,q,s = r["burst"], r["castanet"], r["quiet50"], r["stereo"]
    b0,c0,q0,s0 = base["burst"],base["castanet"],base["quiet50"],base["stereo"]
    def pct(x,y): return 100.0*(x-y)/y if y else 0.0
    print("%s | burst %.1f/%.1f/%.1f/%.1f (%+.1f%%) | cast %.1f/%.1f/%.1f/%.1f (%+.1f%%) | q50 %.1f; %.1f/%.1f/%.1f; %.1f/%.1f (%+.1f%%) | stereo %.1f/%.1f, %.1f/%.1f / %.1f (%+.1f%%)" % (
        t,
        b["pre3"],b["last128"],b["inSNR"],b["delivered_kbps"],pct(b["delivered_kbps"],b0["delivered_kbps"]),
        c["pre3"],c["last128"],c["inSNR"],c["delivered_kbps"],pct(c["delivered_kbps"],c0["delivered_kbps"]),
        q["pre3"],q["w-25..-5ms"],q["w-5..-3ms"],q["w-3..0ms"],q["inSNR"],q["delivered_kbps"],pct(q["delivered_kbps"],q0["delivered_kbps"]),
        s["ch"][0]["pre3"],s["ch"][0]["inSNR"],s["ch"][1]["pre3"],s["ch"][1]["inSNR"],s["delivered_kbps"],pct(s["delivered_kbps"],s0["delivered_kbps"])))
print("\nDELTAS vs baseline:")
for t in tags:
    v = d["variants"].get(t)
    if not v: continue
    r = v["results"]; b,c,bb,cc = r["burst"],r["castanet"],base["burst"],base["castanet"]
    print(t, "burst dpre3=%+.1f dlast128=%+.1f dinSNR=%+.1f dkbps=%+.1f%% | cast dpre3=%+.1f dlast128=%+.1f dinSNR=%+.1f dkbps=%+.1f%%" % (
        b["pre3"]-bb["pre3"], b["last128"]-bb["last128"], b["inSNR"]-bb["inSNR"], 100*(b["delivered_kbps"]-bb["delivered_kbps"])/bb["delivered_kbps"],
        c["pre3"]-cc["pre3"], c["last128"]-cc["last128"], c["inSNR"]-cc["inSNR"], 100*(c["delivered_kbps"]-cc["delivered_kbps"])/cc["delivered_kbps"]))
print("\nLIVENESS:")
for t in tags:
    v = d["variants"].get(t)
    if not v: continue
    print(t, {n: v["liveness_vs_baseline"][n].get("diff_samples") for n in ["burst","castanet","quiet50","stereo"]},
          {n: v["liveness_vs_baseline"][n].get("identical") for n in ["burst","castanet","quiet50","stereo"]})
print("\nTRACE CRASH FRAMES:")
for t in tags:
    v = d["variants"].get(t)
    if not v: continue
    ts = v["trace_summary"]["signals"]
    print(t, {n: ts[n].get("crash_frames") for n in ["burst","castanet","quiet50","stereo"]})
print("\nATTACK F24/F12 S4 + VBR summary:")
for t in tags:
    v = d["variants"].get(t)
    if not v: continue
    for sig, fn in [("burst",12),("castanet",24)]:
        rows = {r["frame"]: r for r in json.load(open(os.path.join(SCR,"results","trace","%s-%s-trace.json"%(t,sig))))}
        r = rows[fn]; vv = r["vbr_thr_red"][0]; ss = r["s4"][0]
        print(t, sig, fn, "finalLD %.5f lines %d gain %d maxq %d groups %s vbrLift %d lo %d hits %d" % (
            vv["final_mean_ld"], ss["nonzero_lines"], ss["global_gain"], ss["max_abs_quant"],
            ss["group_coded_bands"], vv["bands_lifted"], vv["bands_lowered"], vv["min_snr_bound_hits"]))

#!/usr/bin/env python3
"""Combine results JSONs + liveness diffs + trace crash counts into
results/combined-results.json."""
import hashlib, json, os, glob, wave, array

SCR = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-threshold-exp"


def sha256(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def read_pcm(p):
    w = wave.open(p)
    raw = w.readframes(w.getnframes())
    w.close()
    return array.array("h", raw)


def pcm_diff(base_p, var_p):
    a = read_pcm(base_p)
    b = read_pcm(var_p)
    n = min(len(a), len(b))
    diff = 0
    maxabs = 0
    sumabs = 0
    for i in range(n):
        d = a[i] - b[i]
        if d:
            diff += 1
            ad = abs(d)
            if ad > maxabs:
                maxabs = ad
            sumabs += ad
    return {
        "compared_samples": n,
        "len_base": len(a), "len_var": len(b),
        "diff_samples": diff,
        "diff_fraction": diff / n if n else 0.0,
        "max_abs_diff": maxabs,
        "mean_abs_diff_over_all": sumabs / n if n else 0.0,
        "identical": diff == 0 and len(a) == len(b),
    }


def main():
    resdir = os.path.join(SCR, "results")
    tags = []
    for p in sorted(glob.glob(os.path.join(resdir, "results-*.json"))):
        name = os.path.basename(p)[len("results-"):-len(".json")]
        if name.startswith("combined"):
            continue
        tags.append(name)
    out = {"variants": {}}
    base_dir = os.path.join(SCR, "work", "baseline")
    for tag in tags:
        res = json.load(open(os.path.join(resdir, "results-%s.json" % tag)))
        tsum_p = os.path.join(resdir, "trace-%s-summary.json" % tag)
        tsum = json.load(open(tsum_p)) if os.path.exists(tsum_p) else None
        ana_p = os.path.join(resdir, "trace-%s-analysis.json" % tag)
        ana = json.load(open(ana_p)) if os.path.exists(ana_p) else None
        liveness = {}
        for name in ["burst", "castanet", "quiet50", "stereo"]:
            base_dec = os.path.join(base_dir, "dec", name + ".wav")
            var_dec = os.path.join(SCR, "work", tag, "dec", name + ".wav")
            if os.path.exists(var_dec) and os.path.exists(base_dec):
                liveness[name] = pcm_diff(base_dec, var_dec)
            else:
                liveness[name] = {"missing": True}
        enc_hashes = {}
        for name in ["burst", "castanet", "quiet50", "stereo"]:
            p = os.path.join(SCR, "work", tag, "enc", name + ".aac")
            enc_hashes[name] = sha256(p) if os.path.exists(p) else None
        out["variants"][tag] = {
            "binary_sha256": res.get("binary_sha256"),
            "vbr": res.get("vbr"),
            "results": res,
            "enc_sha256": enc_hashes,
            "liveness_vs_baseline": liveness,
            "trace_summary": tsum,
            "trace_analysis": ana,
        }
    outp = os.path.join(resdir, "combined-results.json")
    with open(outp, "w") as f:
        json.dump(out, f, indent=2)
    print("wrote", outp)
    for tag, v in out["variants"].items():
        r = v["results"]
        print(tag, v["binary_sha256"][:12],
              "burst", r.get("burst", {}).get("pre3"), r.get("burst", {}).get("inSNR"),
              r.get("burst", {}).get("delivered_kbps"),
              "cast", r.get("castanet", {}).get("pre3"), r.get("castanet", {}).get("inSNR"),
              r.get("castanet", {}).get("delivered_kbps"),
              "liveness", {k: (x.get("diff_samples"), x.get("identical")) for k, x in v["liveness_vs_baseline"].items()})


if __name__ == "__main__":
    main()

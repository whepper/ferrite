#!/usr/bin/env python3
"""Combine measurement JSONs, binary hashes, and decoded-diff liveness checks."""
import hashlib, json, os, struct, wave

SCR = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-refine-exp"
TAGS = ["baseline", "variantA", "variantA16", "variantAPE16", "variantB48", "variantB54", "variantB60"]
SIGNALS = ["burst", "castanet", "quiet50", "stereo"]


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def wav_samples(path):
    w = wave.open(path)
    n, ch, sw = w.getnframes(), w.getnchannels(), w.getsampwidth()
    raw = w.readframes(n)
    w.close()
    if sw != 2:
        return ch, raw, sw
    return ch, struct.unpack("<" + "h" * (len(raw) // 2), raw), sw


def main():
    out = {"variants": {}}
    base_dec = {}
    for tag in TAGS:
        rf = os.path.join(SCR, "results", f"results-{tag}.json")
        if not os.path.exists(rf):
            continue
        res = json.load(open(rf))
        vb = os.path.join(SCR, "work", "bin-" + tag)
        # tags map to binaries: variantA->bin-variantA, etc; baseline->bin-baseline
        if not os.path.exists(vb):
            vb = os.path.join(SCR, "work", "bin-baseline" if tag == "baseline" else "bin-" + tag)
        entry = {
            "binary": vb,
            "binary_sha256": sha256(vb),
            "results": res,
            "decoded": {},
        }
        for sig in SIGNALS:
            dp = os.path.join(SCR, "work", tag, "dec", sig + ".wav")
            if not os.path.exists(dp):
                continue
            ch, samples, sw = wav_samples(dp)
            rec = {"sha256": sha256(dp), "channels": ch}
            if tag == "baseline":
                base_dec[sig] = (ch, samples)
            elif sig in base_dec and base_dec[sig][0] == ch and len(base_dec[sig][1]) == len(samples):
                b = base_dec[sig][1]
                ndiff = sum(1 for x, y in zip(b, samples) if x != y)
                maxabs = max((abs(x - y) for x, y in zip(b, samples)), default=0)
                rec["diff_samples_vs_baseline"] = ndiff
                rec["diff_fraction"] = round(ndiff / max(1, len(samples)), 4)
                rec["max_abs_diff"] = maxabs
                rec["identical_to_baseline"] = ndiff == 0
            else:
                rec["diff_samples_vs_baseline"] = None
                rec["identical_to_baseline"] = False
            entry["decoded"][sig] = rec
        out["variants"][tag] = entry
    with open(os.path.join(SCR, "results", "combined-results.json"), "w") as f:
        json.dump(out, f, indent=2)
    # print table rows
    for tag in TAGS:
        if tag not in out["variants"]:
            continue
        e = out["variants"][tag]
        r = e["results"]
        b = r.get("burst", {})
        c = r.get("castanet", {})
        q = r.get("quiet50", {})
        s = r.get("stereo", {})
        dd = e["decoded"]
        nd = {sig: dd[sig].get("diff_samples_vs_baseline") for sig in dd}
        print(f"{tag:10s} bin={e['binary_sha256'][:12]} | burst {b.get('pre3')}/{b.get('last128')}/{b.get('inSNR')}/{b.get('delivered_kbps')} | cast {c.get('pre3')}/{c.get('last128')}/{c.get('inSNR')}/{c.get('delivered_kbps')} | quiet50 {q.get('pre3')}/{q.get('w-25..-5ms')}/{q.get('w-5..-3ms')}/{q.get('w-3..0ms')}/{q.get('inSNR')}/{q.get('delivered_kbps')} | stereo {s.get('ch',[{},{}])[0].get('pre3')}/{s.get('ch',[{},{}])[0].get('inSNR')}/{s.get('delivered_kbps')} | diff {nd}")


if __name__ == "__main__":
    main()

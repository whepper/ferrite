#!/usr/bin/env python3
"""Compare per-frame ADTS sizes between two encode dirs."""
import sys, os

SCR = "/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-refine-exp"


def frames(p):
    d = open(p, "rb").read()
    out = []
    pos = 0
    while pos + 7 <= len(d):
        ln = ((d[pos + 3] & 3) << 11) | (d[pos + 4] << 3) | (d[pos + 5] >> 5)
        out.append(ln)
        pos += ln
    return out


def main():
    t1, t2 = sys.argv[1], sys.argv[2]
    names = sys.argv[3:] or ["burst", "castanet", "quiet50", "stereo"]
    for name in names:
        p1 = os.path.join(SCR, "work", t1, "enc", name + ".aac")
        p2 = os.path.join(SCR, "work", t2, "enc", name + ".aac")
        if not (os.path.exists(p1) and os.path.exists(p2)):
            print(name, "missing")
            continue
        b, a = frames(p1), frames(p2)
        diffs = [(i, b[i], a[i]) for i in range(min(len(b), len(a))) if b[i] != a[i]]
        print(name, "frames", len(b), len(a), "diffs", len(diffs), "first", diffs[:20])
        if name == "burst":
            print(" burst frames 9..15", t1, b[9:16], t2, a[9:16])
        if name == "castanet":
            print(" cast frames 116..121", t1, b[116:122], t2, a[116:122])


if __name__ == "__main__":
    main()

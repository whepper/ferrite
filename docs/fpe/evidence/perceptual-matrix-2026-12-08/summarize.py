"""Join the encode/alignment records with the ViSQOL scores into matrix.csv."""
import csv
import json
import os
import sys

WORK = os.environ.get('PERCEPTUAL_WORK', '/tmp/perf/work')

ITEMS = ['m7-music', 'speech-clean', 'speech-pauses', 'eroica',
         'percussion-transient', 'quiet-passage']
LANES = ['fpe-dflt', 'fpe-athon', 'fpe-noperc', 'q31']
VBRS = [2, 4, 6]


def main():
    recs = json.load(open(f'{WORK}/records.json'))
    scores = json.load(open(f'{WORK}/visqol_scores.json'))
    key = {(s['item'], s['lane'], s['vbr']): s for s in scores}
    rows = []
    for r in recs:
        r = dict(r)
        s = key[(r['item'], r['lane'], r['vbr'])]
        r['moslqo'] = s['moslqo']
        r['nsim_mean'] = s['nsim_mean']
        rows.append(r)
    json.dump(rows, open(f'{WORK}/final.json', 'w'), indent=1)
    idx = {(r['item'], r['lane'], r['vbr']): r for r in rows}
    out = sys.argv[1] if len(sys.argv) > 1 else f'{WORK}/matrix.csv'
    with open(out, 'w', newline='') as fh:
        w = csv.writer(fh)
        w.writerow(['item', 'vbr', 'lane', 'aac_bytes', 'adts_frames', 'aligned_frames',
                    'lag_samples', 'ncc', 'wide_residual_lag', 'env_lag_ms', 'env_ncc',
                    'onset_delta_ms', 'kbps', 'moslqo', 'nsim_mean',
                    'd_kbps_vs_q31_pct', 'd_mos_vs_q31', 'd_kbps_vs_athon_pct',
                    'd_mos_vs_athon'])
        for item in ITEMS:
            for vbr in VBRS:
                for lane in LANES:
                    r = idx[(item, lane, vbr)]
                    q = idx[(item, 'q31', vbr)]
                    a = idx[(item, 'fpe-athon', vbr)]
                    w.writerow([
                        item, vbr, lane, r['aac_bytes'], r['adts_frames'],
                        r['aligned_frames'], r['lag'], f"{r['ncc']:.6f}",
                        r['wide_residual_lag'], r['env_lag_ms'], f"{r['env_ncc']:.5f}",
                        r['onset_delta_ms'], f"{r['kbps']:.3f}", f"{r['moslqo']:.5f}",
                        f"{r['nsim_mean']:.5f}",
                        f"{(r['kbps'] / q['kbps'] - 1) * 100:+.2f}",
                        f"{r['moslqo'] - q['moslqo']:+.5f}",
                        f"{(r['kbps'] / a['kbps'] - 1) * 100:+.2f}",
                        f"{r['moslqo'] - a['moslqo']:+.5f}"])
    print('wrote', out)


if __name__ == '__main__':
    main()

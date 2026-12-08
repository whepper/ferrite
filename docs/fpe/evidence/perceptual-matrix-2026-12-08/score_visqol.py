"""Score every aligned pair with the ViSQOL CLI (audio mode, 48 kHz -> MOS-LQO).

Environment (defaults are the values used for the 2026-12-08 record):
  PERCEPTUAL_VISQOL  ViSQOL binary built from google/visqol
  PERCEPTUAL_MODEL   libsvm_nu_svr_model.txt from the same tree
  PERCEPTUAL_WORK    directory holding records.json and the aligned WAV pairs
"""
import csv
import json
import os
import subprocess

VISQOL = os.environ.get('PERCEPTUAL_VISQOL', '/tmp/visqol/bazel-bin/visqol')
MODEL = os.environ.get('PERCEPTUAL_MODEL',
                       '/tmp/visqol/model/libsvm_nu_svr_model.txt')
WORK = os.environ.get('PERCEPTUAL_WORK', '/tmp/perf/work')


def main():
    recs = json.load(open(f'{WORK}/records.json'))
    pairs = f'{WORK}/visqol_in.csv'
    with open(pairs, 'w', newline='') as fh:
        w = csv.writer(fh)
        w.writerow(['reference', 'degraded'])
        for r in recs:
            w.writerow([r['ref_out'], r['deg_out']])
    out = f'{WORK}/visqol_out.csv'
    debug = f'{WORK}/visqol_debug.json'
    if not os.path.exists(out):
        p = subprocess.run([VISQOL, '--batch_input_csv', pairs, '--results_csv', out,
                            '--similarity_to_quality_model', MODEL,
                            '--output_debug', debug],
                           capture_output=True, text=True)
        print('visqol rc', p.returncode)
        print(p.stderr[-2000:])
        if p.returncode != 0:
            raise SystemExit('visqol failed')
    with open(out) as fh:
        rows = list(csv.DictReader(fh))
    scored = []
    for row in rows:
        tag = os.path.basename(row['reference'])[:-len('.ref.wav')]
        item, lane, vbr = tag.rsplit('.', 2)
        bands = [float(row[f'fvnsim{i}']) for i in range(32)]
        scored.append(dict(item=item, lane=lane, vbr=int(vbr[3:]),
                           moslqo=float(row['moslqo']),
                           nsim_mean=sum(bands) / len(bands),
                           nsim_min=min(bands)))
    json.dump(scored, open(f'{WORK}/visqol_scores.json', 'w'), indent=1)
    print('wrote', len(scored), 'scores')


if __name__ == '__main__':
    main()

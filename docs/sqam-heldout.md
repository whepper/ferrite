# SQAM held-out register — EBU Tech 3253 (local only, hashes only)

> **LICENCE WARNING — READ FIRST.** (C) EBU 2008 — not for commercial
> use. EBU/MPEG SQAM terms: **testing and evaluation of sound systems
> only**. This audio is copyrighted. **Never commit SQAM audio to the
> public `whepper/ferrite` repository and never redistribute it.**
> Local validation only. This register contains hashes/metadata only —
> no audio.

## Purpose

SQAM (EBU Tech 3253) is the sole validation material for encoder
validation lanes (owner direction 2026-12-18). It is a local-only
held-out set: lane runs use a legally obtained local copy, verified
against this register; no SQAM audio enters this repository. The
previously filed Bucket-1 PD/CC0 corpus was superseded by the same
direction (parked uncommitted in scratch).

## Private locator

- Private archive: `whepper/ferrite-fpe-workbench`,
  `artifacts/sqam-tech3253/`, at commit
  `aaa26533e50d8a284dc90e1adb53fdf8abab3a82` (private archive copy;
  no push status is claimed here).
- Set: EBU Tech 3253 SQAM disc — 70 FLAC tracks +
  `EBU SQAM.m3u` playlist; all tracks 44100 Hz / 2 ch / 16-bit.

## How to use locally

1. Use a legally obtained copy of the EBU SQAM FLACs (owner copy /
   private archive above). Do not fetch SQAM audio from public
   mirrors into this repository.
2. **Verify SHA-256 against this register before any lane run**
   (`shasum -a 256` / `sha256sum` on each track file; all 70 must
   match the table below).
3. Prefer the priority subset below for lane runs; note the
   castanets true-peak warning before any level-sensitive use.

## Priority subset

Numbering follows the disc `.m3u` titles.

- **Vocal:** 44 Soprano (Stereo) 28 s; 61 Soprano (Mozart) (Stereo)
  179 s; 62 Soprano (Spiritual) (Stereo) 31 s; 63 Soloists (Verdi)
  (Stereo) 57 s; 64 Choir (Orff) (Stereo) 31 s.
- **Transient percussion:** 27 Castanets (20 s); 28 Side drum
  without/with snares (76 s); 31 Cymbal (124 s); 32 Triangles/
  Triangle roll (74 s). **Level warning:** track 27 (castanets)
  measures +1.23 dBTP true peak — apply headroom/gain care before
  encoding tests.
- **HF tonal attacks:** 35 Glockenspiel (59 s); 36 Xylophone (50 s);
  40 Harpsichord (53 s); 41 Celesta (66 s).
- **Tonal/ensemble:** 08 Violin (71 s); 10 Violoncello (74 s);
  39 Grand Piano (137 s); 48 Quartet (28 s); 60 Piano (Schubert)
  (92 s); 65 Orchestra (R. Strauss) (112 s); 67 Wind Ensemble
  (Mozart) (82 s); 69 ABBA (33 s).
- **Calibration (reference only, not listening-test content):**
  01 Sine Wave 1kHz (102 s); 02 Band-limited Pink Noise (49 s).

## Limitations

- **44.1 kHz only** — off-spec vs the 48 kHz design point; usable
  only where 44.1 kHz input is acceptable, or as a resampling
  stress case.
- **Mono-titled tracks in stereo containers:** tracks titled
  "(Mono)" (01, 03–07, 49–54) are 2-channel streams; verify channel
  content per track before use.
- **Short tracks:** 29 of 70 tracks are under 30 s (03, 04, 05, 06,
  12, 15, 17, 19, 27, 29, 30, 34, 37, 38, 42, 44, 46, 48, 49, 50,
  51, 52, 53, 54, 57, 58, 59, 66, 70); level/loudness estimates on
  these are correspondingly fragile.
- Files are complete disc tracks (not index cuts); no in/out
  listening-test indices are marked in the files.

## All tracks (registration)

| Track | Title (m3u) | Duration (s) | SHA-256 |
|---|---|---|---|
| 1 | EBU Sound Quality Assessment Material - Sine Wave 1kHz, -20dB;-10dB;0dB (Mono) | 102.000 | `6974968d05ff490ba2c7718017dfaf09692c0c5c1813d03c8c3a8dd2b8c07cf2` |
| 2 | EBU Sound Quality Assessment Material - Band-limited Pink Noise (Stereo) | 49.000 | `9e673d42d303add6b0f8ebba3f566fefcd9f083e6b262f09c65ceb071f2f9238` |
| 3 | EBU Sound Quality Assessment Material - Electronic Gong 100Hz (Mono) | 27.000 | `5ef92abdf393b5d3da34f604eb9d110434ecccaf20afe56d57e404e9270091ab` |
| 4 | EBU Sound Quality Assessment Material - Electronic Gong 400Hz (Mono) | 27.000 | `bcd019a22220a382fb6678b6967fffad03bc7ecea0826fa86a33f609de3e0e0c` |
| 5 | EBU Sound Quality Assessment Material - Electronic Gong 5kHz (Mono) | 28.000 | `57bf6e33a979ee14391cbe885242f49c64b39e6785d4850df2c4e51d00c6af19` |
| 6 | EBU Sound Quality Assessment Material - Electronic Gong 500Hz vibrato (Mono) | 23.000 | `a377cefc13e6a4846b0a94225a3462013dd22bbf096b41b9ae6fe5328520b5b3` |
| 7 | EBU Sound Quality Assessment Material - Electronic Tune (Frère Jacques) (Mono) | 35.000 | `dcfffa5d803603a1a19e5981569662bbe799d64771e7b69c71be462e0311494e` |
| 8 | EBU Sound Quality Assessment Material - Violin (arpegio;melodious phrase) (Stereo) | 71.000 | `e7e1a464f8b468cfff8ca2cfbf0e950db9ead9f59fb580afb87a5e8bc350fc42` |
| 9 | EBU Sound Quality Assessment Material - Viola (arpegio;melodious phrase) (Stereo) | 56.000 | `6bf0fc8f5942d6f79f69e92e1c0b7e676684d072dcdcad5e4d7fe3b3dde164bb` |
| 10 | EBU Sound Quality Assessment Material - Violoncello (arpegio;melodious phrase) (Stereo) | 74.000 | `c75c285df27b0879d0469291ad076c0549cb264587719779cadb906271bdc7e8` |
| 11 | EBU Sound Quality Assessment Material - Double-bass (arpegio;melodious phrase) (Stereo) | 66.000 | `f1952113ed84a52640c21093f83cb7bb65c5c42638ce33479a18e71574ed61f2` |
| 12 | EBU Sound Quality Assessment Material - Piccolo (melodious phrase) (Stereo) | 27.000 | `cac3a9b07c896858276de61e142b690d2f7578e653d3d443782d9dfe0bb86f6a` |
| 13 | EBU Sound Quality Assessment Material - Flute (arpegio;melodious phrase) (Stereo) | 46.000 | `ca54ec7155f7d509c08a319786bb98abdddb626b8c040202489b9ec25d3f576b` |
| 14 | EBU Sound Quality Assessment Material - Oboe (arpegio;melodious phrase) (Stereo) | 49.000 | `8e86c0abd9daeaf8479b073273e4a3ec5974a6974aae5b535021c2740ba5d73a` |
| 15 | EBU Sound Quality Assessment Material - Cor Anglais (arpegio) (Stereo) | 24.000 | `0c7cd07fe170f2f065ab794a544864bbd206a878d00de0ca7b8da36e26a1a294` |
| 16 | EBU Sound Quality Assessment Material - Clarinet (arpegio;melodious phrase) (Stereo) | 39.000 | `8af6fc03f1f3335da2feeb532e377ad9bcdb9b0fc35019e31e18addc889f874a` |
| 17 | EBU Sound Quality Assessment Material - Bass-clarinet (arpegio) (Stereo) | 23.000 | `a686c3ec4c4e082c0b0f591c391da82d2239eb42209b0a6073ef6472ffec5067` |
| 18 | EBU Sound Quality Assessment Material - Bassoon (arpegio;melodious phrase) (Stereo) | 38.000 | `3aae4b7b1dfd367944afad0b2b94cde10bdecc8f57cdaae8f3252be445295288` |
| 19 | EBU Sound Quality Assessment Material - Contra-bassoon (arpegio) (Stereo) | 22.000 | `c4103d1757760512a069d045824cfeb4d07a10584dc6a1ce5cc0eb33e781eb1f` |
| 20 | EBU Sound Quality Assessment Material - Saxophone (arpegio;melodious phrase) (Stereo) | 39.000 | `d00dc4d10c2f2b6d4707119208cc9b4e43a5d2d92a193786166d7cf93ed57ffa` |
| 21 | EBU Sound Quality Assessment Material - Trumpet (arpegio;melodious phrase) (Stereo) | 36.000 | `8722c2047b3bb6daa114b308aec61b145562b09009e6b87966a0c89c97b8a2b3` |
| 22 | EBU Sound Quality Assessment Material - Trombone (arpegio;melodious phrase) (Stereo) | 40.000 | `91f6b8f8919f70128d5e71a7c485d336d76bb7f9c506ac69b54054e68d47ce0a` |
| 23 | EBU Sound Quality Assessment Material - Horn (arpegio;melodious phrase) (Stereo) | 44.000 | `56dfde9f145949efb4c8b9a1b93d5ac7709ad1a92c88700a79df0390f0229f07` |
| 24 | EBU Sound Quality Assessment Material - Tuba (arpegio;melodious phrase) (Stereo) | 49.000 | `6448a5790641226106e8fc7ec105618e5d7d70f5d0e63fd7e92ea5580ce49cf2` |
| 25 | EBU Sound Quality Assessment Material - Harp (arpegio;melodious phrase) (Stereo) | 68.000 | `e604626f97e17d0407fd1b7dd2de66bf159f43a6a60f63226ec0c1a5ebbcf227` |
| 26 | EBU Sound Quality Assessment Material - Claves (single tone;single tone-rhythm) (Stereo) | 39.000 | `90617038337d9830db987a58325f88751b3b223e6feb0ae896cb12fc69028cac` |
| 27 | EBU Sound Quality Assessment Material - Castanets  (single tone-rhythm) (Stereo) | 20.000 | `59896d7540eede365428c5158ca5c9796f135eb53a18e052d99db58a4b90839d` |
| 28 | EBU Sound Quality Assessment Material - Side drum without/with snares (single tone;roll) (Stereo) | 76.000 | `0b021f2e8e8e70276b19e9d5435d2ee0856002d1fd92628ec7b5f9d8b5ce5f0a` |
| 29 | EBU Sound Quality Assessment Material - Bass Drum (single tone) (Stereo) | 24.000 | `d41929bd4d8680e63dda362ebec8703357e117a37778d63dcd068e1cd528c0ff` |
| 30 | EBU Sound Quality Assessment Material - Kettle Drums (single tone) (Stereo) | 26.000 | `99514f37a0cacb68e129c29a235230848f188353349c12a8ceb64f2c5d25283b` |
| 31 | EBU Sound Quality Assessment Material - Cymbal (soft stick single tone;hard stick single tone;soft stick roll;single tone) (Stereo) | 124.000 | `e90309f1c60f76d6b0a05fe273c2be88b449bebaa2ec3fa91aa4edcefb256575` |
| 32 | EBU Sound Quality Assessment Material - Triangles/Triangle roll (Stereo) | 74.000 | `414b5d67b29bc83a4c7c65d0414bf97f214ef758f2f8b5627fb6a06a9a92c291` |
| 33 | EBU Sound Quality Assessment Material - Gong (single tone forte;single tone piano;roll) (Stereo) | 266.000 | `db4fa9d371b778fb2b4e4584be5c2c5d92154d3a66c30adf575d3b4afe1d3626` |
| 34 | EBU Sound Quality Assessment Material - Tubular Bells (melodious phrase) (Stereo) | 27.000 | `b7001a53386c0e6a15f758f578a94c9d42aefe7ae3bf699f1f2ec86a9204fc1c` |
| 35 | EBU Sound Quality Assessment Material - Glockenspiel (arpegio;melodious phrase) (Stereo) | 59.000 | `cbc9d0280f446dbe89c809bf402dcb88e0be18436d3d968e1266e613e38075f0` |
| 36 | EBU Sound Quality Assessment Material - Xylophone (single tone;melodious phrase) (Stereo) | 50.000 | `05d994e7d72a7417028cf4cda7620b9582db1496b675e6d6445cb4a8a0d9e988` |
| 37 | EBU Sound Quality Assessment Material - Vibraphone (arpegio) (Stereo) | 15.000 | `8736ee3381bd5928b7f55da90256fa080adbfbe504937c150662f68f5725a3ba` |
| 38 | EBU Sound Quality Assessment Material - Marimba (single tone) (Stereo) | 21.000 | `311013088023c20d22796c1f4c35726227c6cbdd6f204de2c7921a0ab93295a8` |
| 39 | EBU Sound Quality Assessment Material - Grand Piano (arpegio;single tone mezzo forte;single tone fortissimo;melodious phrase) (Stereo) | 137.000 | `8d6b40ad1d1d76da20b4706c949fb020df8eec3cc466dc46465341d037e18fd8` |
| 40 | EBU Sound Quality Assessment Material - Harpsichord (arpegio;melodious phrase) (Stereo) | 53.000 | `776de68b7c4c56c04cfd3e6a30cae73816cc351834826fc67c0c47d3c94dfc6c` |
| 41 | EBU Sound Quality Assessment Material - Celesta (arpegio;single tone;melodious phrase) (Stereo) | 66.000 | `37377ea404a6e65866144e2236bddac000e55abe509a61d2d923f14a8b38a660` |
| 42 | EBU Sound Quality Assessment Material - Accordion (melodious phrase) (Stereo) | 22.000 | `3f96eccabb9afdeedb1b77fd5fa5f7b65a06f0a5b546df12c74e990674901307` |
| 43 | EBU Sound Quality Assessment Material - Organ (arpegio;melodious phrase;melodious phrase full organ) (Stereo) | 88.000 | `62284e93e977c09a6ef8977c2241b21b0bf96a3b3dab3f35f19a0b823e45ef96` |
| 44 | EBU Sound Quality Assessment Material - Soprano (Stereo) | 28.000 | `7fc632e21c41ae1a941ecaf46c44dbd1a9813a4317ccfd5eee06027d33d5ffab` |
| 45 | EBU Sound Quality Assessment Material - Alto (Stereo) | 30.000 | `7d8f0a94c07716819596cedc9f11289b8ac0a198b70262303fd33de4e1079f15` |
| 46 | EBU Sound Quality Assessment Material - Tenor (Stereo) | 29.000 | `aa4f2f195061cc7e2f61cc6dd030e0305b3e3db31fc3c135158444ca83a6d1a8` |
| 47 | EBU Sound Quality Assessment Material - Bass (Stereo) | 30.000 | `6f75a7e800681660522c1a7a2d5b5e23c9d039c4112a860947fbcd7ebd7b6d9f` |
| 48 | EBU Sound Quality Assessment Material - Quartet (Stereo) | 28.000 | `1f6de2a672373d967ad0bbd4a84a061d4b3f082c0082489cdbe788c03ec81d43` |
| 49 | EBU Sound Quality Assessment Material - Female Speech (English) (Mono) | 23.000 | `c5bfb443cb6b08d0e5664a52aa2ffb7d290cf3f4362e7c00065d67d5e1211c36` |
| 50 | EBU Sound Quality Assessment Material - Male Speech (English) (Mono) | 22.000 | `6ac03efb51b6941d338fac56a2b322c36e8b52bb14dfe766c81e2253f2830fc9` |
| 51 | EBU Sound Quality Assessment Material - Female Speech (French) (Mono) | 21.000 | `25ac75f603451c18ad96b27012f5a308756cf80ba4d9de254543d4902dee0146` |
| 52 | EBU Sound Quality Assessment Material - Male Speech (French) (Mono) | 24.000 | `d27493819eb593af066e081af8182fa1e84b4c8b8ad8e337023ab28e31158734` |
| 53 | EBU Sound Quality Assessment Material - Female Speech (German) (Mono) | 21.000 | `0899e68762cf361b1ae97569da3793a3722a9512dae98d4052c347f66c5d97e1` |
| 54 | EBU Sound Quality Assessment Material - Male Speech (German) (Mono) | 21.000 | `f00051ec942fe79aed760bd5432adc7f663c7ed79aa69b11f23ffb8d4654b586` |
| 55 | EBU Sound Quality Assessment Material - Trumpet (Haydn) (Stereo) | 32.000 | `756fd7e7abc196c58a262106b9ab40eb04118d4dc9e5fb947211ce5d4e30edba` |
| 56 | EBU Sound Quality Assessment Material - Organ (Händel) (Stereo) | 34.000 | `dac3b44e40707b9a6151c591e3bb9aa05659e75c3a8cae4751742e1cc19ebdaf` |
| 57 | EBU Sound Quality Assessment Material - Organ (Bach) (Stereo) | 20.000 | `06b2ac6aa18fbde228a0698cb68c844d655988140dc0fd4b0531c0e18e54e397` |
| 58 | EBU Sound Quality Assessment Material - Guitar (Sarasate) (Stereo) | 16.000 | `0496f7fd3e1e3fec76030c957adb6a2623cb4b71b655beeab8725765d7db824c` |
| 59 | EBU Sound Quality Assessment Material - Violin (Ravel) (Stereo) | 29.000 | `9f1e8a3dfdee61ff52e9674ef9b551ff1a190394029c99c1cf09829d145f5d54` |
| 60 | EBU Sound Quality Assessment Material - Piano (Schubert) (Stereo) | 92.000 | `9852efc9cee2e89ec191691706f09d2470393669f4b59223f3c62ddb6db44f3f` |
| 61 | EBU Sound Quality Assessment Material - Soprano (Mozart) (Stereo) | 179.000 | `6d2d0e33200df27fc3aabc09ffd1a917128b06484a231c3560741099774fbf08` |
| 62 | EBU Sound Quality Assessment Material - Soprano (Spiritual) (Stereo) | 31.000 | `f0b00c4f9d35da4bccdea24fe4173f02c6bebdd9500f40591aa06cf9842b8a90` |
| 63 | EBU Sound Quality Assessment Material - Soloists (Verdi) (Stereo) | 57.000 | `febd8919dc7725111d6bebbf92e0d5082a7c2466d8704c515973f5c050fe2954` |
| 64 | EBU Sound Quality Assessment Material - Choir (Orff) (Stereo) | 31.000 | `8ce7036a4d3a794faf9f4d36ac0c1282795a38646f9e60d688723d2a08c46cc4` |
| 65 | EBU Sound Quality Assessment Material - Orchestra (R. Strauss) (Stereo) | 112.000 | `33513932ad1f196dae7ed316faf8d0d907c38a716f704936a9a0137314544f1a` |
| 66 | EBU Sound Quality Assessment Material - Wind Ensemble (Stravinsky) (Stereo) | 18.000 | `1151a90375031b52400d97a836cd7788d792b0be4ae9162cbad709a096a5d54f` |
| 67 | EBU Sound Quality Assessment Material - Wind Ensemble (Mozart) (Stereo) | 82.000 | `0bdfbb5769b5e5d748d001db5e8d07801c21c6fc2fb4bb85f2291d7508d59945` |
| 68 | EBU Sound Quality Assessment Material - Orchestra (Baird) (Stereo) | 164.000 | `75038d426ab6d3c06a96e0ae268da6cf6f6dc3cb47fe404fec8434f717dfb343` |
| 69 | EBU Sound Quality Assessment Material - ABBA (Stereo) | 33.000 | `35d3a289e00ffba0533acaa7d62b5af669b5a029bf071bc075fe5a434856d4f0` |
| 70 | EBU Sound Quality Assessment Material - Eddie Rabbitt(Stereo) | 21.000 | `06ea54c4444ee2836939199e306fd37277be4c66bf6cedd40dfc420858b669fd` |

Playlist (not a track): `EBU SQAM.m3u` — SHA-256 `f1920cb7ed108285ae1f0fa102fb162dc1d04ab3d7e5927fb5ef950af30349e2`
(included in the private archive alongside the 70 FLACs; excluded
from the 70-track count above).

Source of truth for this register: scratch
`local-heldout/SQAM.md` and the private-workbench copy
(`artifacts/sqam-tech3253/`); the 70 FLAC hashes above were
machine-copied from that register and set-verified against it
equal. No tuning claims are made from this register.

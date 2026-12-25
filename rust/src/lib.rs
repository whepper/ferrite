/* Ferrite: this file is part of a Third-Party Modified Version of the
Fraunhofer FDK AAC Codec Library for Android. Modifications and Rust
implementation copyright © 2025–2026 Jeroen Steenvoorde. Modification
notice date: 2026-10-26. See rust/NOTICE for the full license text. */
/* -----------------------------------------------------------------------------
Software License for The Fraunhofer FDK AAC Codec Library for Android

© Copyright 2025 Fraunhofer-Gesellschaft zur Förderung der angewandten Forschung
e.V. All rights reserved.

 1.    INTRODUCTION
The Fraunhofer FDK AAC Codec Library for Android ("FDK AAC Codec") is software
that implements the MPEG Advanced Audio Coding ("AAC") encoding and decoding
scheme for digital audio. This FDK AAC Codec software is intended to be used on
a wide variety of Android devices.

AAC's HE-AAC and HE-AAC v2 versions are regarded as today's most efficient
general perceptual audio codecs. AAC-ELD is considered the best-performing
full-bandwidth communications codec by independent studies and is widely
deployed. AAC has been standardized by ISO and IEC as part of the MPEG
specifications.

Patent licenses for necessary patent claims for the FDK AAC Codec (including
those of Fraunhofer) may be obtained through Via Licensing
(www.vialicensing.com) or through the respective patent owners individually for
the purpose of encoding or decoding bit streams in products that are compliant
with the ISO/IEC MPEG audio standards. Please note that most manufacturers of
Android devices already license these patent claims through Via Licensing or
directly from the patent owners, and therefore FDK AAC Codec software may
already be covered under those patent licenses when it is used for those
licensed purposes only.

Commercially-licensed AAC software libraries, including floating-point versions
with enhanced sound quality, are also available from Fraunhofer. Users are
encouraged to check the Fraunhofer website for additional applications
information and documentation.

2.    COPYRIGHT LICENSE

Redistribution and use in source and binary forms, with or without modification,
are permitted without payment of copyright license fees provided that you
satisfy the following conditions:

You must retain the complete text of this software license in redistributions of
the FDK AAC Codec or your modifications thereto in source code form.

You must retain the complete text of this software license in the documentation
and/or other materials provided with redistributions of the FDK AAC Codec or
your modifications thereto in binary form. You must make available free of
charge copies of the complete source code of the FDK AAC Codec and your
modifications thereto to recipients of copies in binary form.

The name of Fraunhofer may not be used to endorse or promote products derived
from this library without prior written permission.

You may not charge copyright license fees for anyone to use, copy or distribute
the FDK AAC Codec software or your modifications thereto.

Your modified versions of the FDK AAC Codec must carry prominent notices stating
that you changed the software and the date of any change. For modified versions
of the FDK AAC Codec, the term "Fraunhofer FDK AAC Codec Library for Android"
must be replaced by the term "Third-Party Modified Version of the Fraunhofer FDK
AAC Codec Library for Android."

3.    NO PATENT LICENSE

NO EXPRESS OR IMPLIED LICENSES TO ANY PATENT CLAIMS, including without
limitation the patents of Fraunhofer, ARE GRANTED BY THIS SOFTWARE LICENSE.
Fraunhofer provides no warranty of patent non-infringement with respect to this
software.

You may use this FDK AAC Codec software or modifications thereto only for
purposes that are authorized by appropriate patent licenses.

4.    DISCLAIMER

This FDK AAC Codec software is provided by Fraunhofer on behalf of the copyright
holders and contributors "AS IS" and WITHOUT ANY EXPRESS OR IMPLIED WARRANTIES,
including but not limited to the implied warranties of merchantability and
fitness for a particular purpose. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR
CONTRIBUTORS BE LIABLE for any direct, indirect, incidental, special, exemplary,
or consequential damages, including but not limited to procurement of substitute
goods or services; loss of use, data, or profits, or business interruption,
however caused and on any theory of liability, whether in contract, strict
liability, or tort (including negligence), arising in any way out of the use of
this software, even if advised of the possibility of such damage.

5.    CONTACT INFORMATION

Fraunhofer Institute for Integrated Circuits IIS
Attention: Audio and Multimedia Departments - FDK AAC LL
Am Wolfsmantel 33
91058 Erlangen, Germany

www.iis.fraunhofer.de/amm
amm-info@iis.fraunhofer.de
----------------------------------------------------------------------------- */
//! Native Rust AAC-LC encoder (VBR-1 through VBR-6 plus CBR target-bitrate
//! mode, afterburner-on, default VBR-6).
//!
//! Supported public surface: [`aac_enc::config`], [`aac_enc::channel_map`]
//! and [`aac_enc::encoder`]. Rate control is VBR by default with an
//! optional constrained CBR target on [`aac_enc::config::EncoderConfig`]
//! (no ABR mode), has no Cargo features in 1.x (default and `--no-default-features`
//! builds are identical), and its library target builds for
//! `wasm32-unknown-unknown`; the `aac-convert` application crate is not a
//! wasm target.
//!
//! ## Quickstart
//!
//! [`aac_enc::encoder::Encoder`] accepts interleaved `i16` PCM for the
//! validated matrix (1–8 channels × 44.1/48 kHz × ADTS or Raw, 1024-sample
//! frames). Feed PCM in channel-aligned chunks, then flush exactly once:
//! the stream is complete only after a successful flush.
//!
//! ## Channel layouts and transports
//!
//! Channel counts 1–8 select the layout by count
//! ([`ChannelMode::from_channel_count`](aac_enc::channel_map::ChannelMode::from_channel_count):
//! mono, stereo, 3.0, 4.0, 5.0, 5.1, 6.1 and 7.1). Input PCM is interleaved
//! in WAV channel order; the fixed FDK `mapCfg` WAV→coder mapping is applied
//! internally, so mono/stereo output is byte-unchanged. ADTS supports channel
//! configurations 1–7 (optional CRC) and rejects 6.1 (configuration 11),
//! which is Raw-only paired with `audio_specific_config()`; Raw covers every
//! reachable layout. The extra 8-channel aliases (7.1-rear configuration 12
//! and 7.1-top-front configuration 14) remain crate-internal. `aac-convert`
//! and the GUI remain mono/stereo.
//!
//! ### Basic VBR encoding
//!
//! ```
//! use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType};
//! use ferrite_aac::aac_enc::encoder::{AdtsBuffer, Encoder};
//!
//! // VBR-6 is the default profile.
//! let cfg = EncoderConfig::new(48_000, 1, 1024, TransportType::Adts).unwrap();
//! let mut encoder = Encoder::new(cfg).unwrap();
//! let mut buf = AdtsBuffer::with_capacity(4096, 16);
//!
//! // Mono silence: 2048 samples are two complete 1024-sample frames.
//! assert_eq!(encoder.push_into_buffer(&vec![0i16; 2048], &mut buf).unwrap(), 2);
//! assert_eq!(buf.frame_count(), 2);
//! assert_eq!(&buf.bytes()[..2], &[0xFF, 0xF1], "ADTS syncword");
//!
//! // End of stream: flush appends the padded tail and delay frames.
//! assert!(encoder.flush_into_buffer(&mut buf).unwrap() > 0);
//! assert!(encoder.is_finished());
//! ```
//!
//! [`push_into_buffer`](aac_enc::encoder::Encoder::push_into_buffer) appends
//! to an [`AdtsBuffer`](aac_enc::encoder::AdtsBuffer); the same call with
//! separate caller-owned buffers is
//! [`push_into`](aac_enc::encoder::Encoder::push_into). Call `buf.clear()`
//! after draining a batch to reuse its capacity.
//!
//! Normalized `f32` PCM (`[-1.0, 1.0]`) can be fed instead of `i16` via
//! [`push_f32_into_buffer`](aac_enc::encoder::Encoder::push_f32_into_buffer)
//! (or the separate-buffer / owned twins `push_f32_into` / `push_f32`), with the
//! documented saturation-and-rounding conversion applied in the feeder's
//! staging buffers — no temporary `i16` allocation — and byte-identical
//! output for the same quantized programme.
//!
//! ### CBR encoding
//!
//! ```
//! use ferrite_aac::aac_enc::config::{BitrateMode, EncoderConfig, TransportType};
//! use ferrite_aac::aac_enc::encoder::{AdtsBuffer, Encoder};
//!
//! // 128_000 bit/s is the total target for the whole (stereo) stream.
//! let cfg =
//!     EncoderConfig::new_cbr(48_000, 2, 1024, TransportType::Adts, 128_000).unwrap();
//! assert_eq!(cfg.bitrate_mode(), BitrateMode::Cbr(128_000));
//! let mut encoder = Encoder::new(cfg).unwrap();
//! let mut buf = AdtsBuffer::new();
//!
//! // Interleaved stereo: 4096 i16 samples are 2048 sample frames.
//! assert_eq!(encoder.push_into_buffer(&vec![0i16; 4096], &mut buf).unwrap(), 2);
//! assert!(encoder.flush_into_buffer(&mut buf).unwrap() > 0);
//! assert!(!buf.is_empty());
//! ```
//!
//! [`EncoderConfig::new_cbr`](aac_enc::config::EncoderConfig::new_cbr)
//! validates the target for the channel count; see
//! [`BitrateMode`](aac_enc::config::BitrateMode) for the supported range
//! and delivered-rate semantics.
//!
//! ### Raw access units (no ADTS header)
//!
//! Selecting [`TransportType::Raw`](aac_enc::config::TransportType::Raw)
//! (via the constructors or
//! [`EncoderConfig::with_transport`](aac_enc::config::EncoderConfig::with_transport))
//! makes every sink emit bare AAC-LC access units — each frame
//! byte-identical to the corresponding ADTS frame's payload — for
//! MP4/M4A (`mp4a`/`esds`), HLS/fMP4, WebCodecs, and RTP muxers, which
//! take the configuration from
//! [`Encoder::audio_specific_config`](aac_enc::encoder::Encoder::audio_specific_config).
//! ADTS remains the default and is byte-unchanged.
//!
//! ```
//! use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType};
//! use ferrite_aac::aac_enc::encoder::Encoder;
//!
//! let cfg = EncoderConfig::stereo_48k_adts().with_transport(TransportType::Raw);
//! let mut encoder = Encoder::new(cfg).unwrap();
//! assert_eq!(encoder.transport(), TransportType::Raw);
//! assert_eq!(encoder.audio_specific_config(), [0x11, 0x90]);
//!
//! // Interleaved stereo: 4096 i16 samples are 2048 sample frames.
//! let frames = encoder.push(&vec![0i16; 4096]).unwrap();
//! assert_eq!(frames.len(), 2);
//! for frame in &frames {
//!     // No header to strip: bytes already are the raw access unit.
//!     assert_eq!(frame.bytes(), frame.raw_payload().unwrap());
//! }
//! assert!(encoder.flush().unwrap().len() > 0);
//! ```
//!
//! ### Flushing at end-of-stream
//!
//! The owned [`flush`](aac_enc::encoder::Encoder::flush) form returns
//! [`AdtsFrame`](aac_enc::encoder::AdtsFrame)s directly:
//!
//! ```
//! use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType};
//! use ferrite_aac::aac_enc::encoder::{EncodeError, Encoder};
//!
//! let cfg = EncoderConfig::new(48_000, 1, 1024, TransportType::Adts).unwrap();
//! let mut encoder = Encoder::new(cfg).unwrap();
//!
//! // 976 samples stay buffered until flush; exactly one frame completes.
//! assert_eq!(encoder.push(&vec![0i16; 2000]).unwrap().len(), 1);
//!
//! // Flush exactly once: it emits the padded partial frame plus delay frames.
//! let tail = encoder.flush().unwrap();
//! assert!(!tail.is_empty());
//! assert!(encoder.is_finished());
//! assert!(matches!(encoder.flush(), Err(EncodeError::AlreadyFinished)));
//! ```

#![warn(missing_docs)]
#![expect(clippy::approx_constant)]
#![expect(clippy::excessive_precision)]

pub mod aac_enc;
// Implementation detail: shared DSP/transport primitives used by `aac_enc`.
// Not part of the supported public API.
pub(crate) mod common;

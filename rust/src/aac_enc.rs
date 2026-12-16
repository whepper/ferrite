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
//! This module is the isolated home of the native encoder. It uses the
//! shared `common` primitives by call only.
//!
//! The supported public surface is [`config`] (validated VBR/CBR
//! configuration and its AAC-LC AudioSpecificConfig), [`channel_map`] (channel
//! modes), and [`encoder`] (the owned pull-style encoder, its ADTS or raw
//! output, and the borrowed raw access-unit payload).
//!
//! DSP, psychoacoustic, quantization, rate-control, and stream-orchestration
//! modules are crate-internal implementation details.

pub(crate) mod adts;
pub(crate) mod bitcount;
pub(crate) mod bitcount_tables;
pub(crate) mod bitenc;
pub(crate) mod bitenc_tables;
pub(crate) mod block_switch;
pub mod channel_map;
pub mod config;
pub mod encoder;
pub(crate) mod energy;
// FPE: self-contained floating-point psychoacoustic engine module tree
// (docs/fpe/ roadmap; FPE is the production default since OD-12 — Q31 remains
// the selectable numerical reference).
pub(crate) mod fpe;
pub(crate) mod frame;
pub(crate) mod intensity;
#[allow(unexpected_cfgs)]
#[cfg(target_arch = "x86_64")]
pub(crate) mod intensity_avx2;
#[allow(unexpected_cfgs)]
#[cfg(target_arch = "aarch64")]
pub(crate) mod intensity_neon;
// Phase 2 P2.5a-1: native f64 log-domain primitives for the float lane.
// Additive only — no `q31` behavior and no existing call site changes.
pub(crate) mod ld_float;
#[cfg(test)]
pub(crate) mod m5a_decode;
#[cfg(test)]
pub(crate) mod m5b_measure;
#[cfg(test)]
pub(crate) mod m5g_census;
#[cfg(test)]
pub(crate) mod m6_migration;
pub(crate) mod pcm;
#[cfg(test)]
pub(crate) mod wp_a;
pub(crate) mod pe;
pub(crate) mod pe_f64;
#[cfg(test)]
pub(crate) mod phase1b;
#[cfg(test)]
pub(crate) mod production_baseline;
pub(crate) mod psy;
// Init-time PSY/TNS configuration snapshots (production: needed by
// `StreamEncoder::new` for table setup).
pub(crate) mod psy_config;
pub(crate) mod q31;
pub(crate) mod quant;
#[allow(unexpected_cfgs)]
#[cfg(target_arch = "x86_64")]
pub(crate) mod quant_avx2;
#[allow(unexpected_cfgs)]
#[cfg(test)]
pub(crate) mod quant_bench;
#[allow(unexpected_cfgs)]
#[cfg(target_arch = "aarch64")]
pub(crate) mod quant_neon;
pub(crate) mod quant_tables;
pub(crate) mod rate;
pub(crate) mod scf;
pub(crate) mod sfb;
pub(crate) mod sfb_tables;
pub(crate) mod static_bits;
// M6.1: production module. Test-only harnesses, fixtures, and census
// instrumentation inside remain individually `#[cfg(test)]`-gated (verified
// by `cargo build` passing without test code); the
// encoder path itself (`StreamEncoder`, snapshots, helpers) carries no
// test-only behavior.
pub(crate) mod stream_driver;
#[cfg(test)]
pub(crate) mod testdata;
pub(crate) mod threshold_vbr;
// Phase 2 P2.5a-3: native f64 S2 threshold adaptation (parallel definition).
pub(crate) mod threshold_vbr_f64;
pub(crate) mod thresholds;
pub(crate) mod tns;
pub(crate) mod transform;

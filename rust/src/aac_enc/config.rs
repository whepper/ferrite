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
//! AAC-LC encoder configuration: VBR-1 through VBR-7 plus CBR target
//! bitrate ([`BitrateMode::Cbr`]).
//!
//! Mirrors the parameter plane enforced by `FDKaacEnc_AdjustEncSettings`
//! (`cpp/libAACenc/src/aacenc_lib.cpp:544-682`) and the sanity checks in
//! `FDKaacEnc_Initialize` (`cpp/libAACenc/src/aacenc.cpp:442-514`): AAC-LC
//! only, VBR modes 1–5 from upstream FDK v3.0.0 plus Ferrite VBR-6/VBR-7,
//! afterburner always on, ADTS/RAW transport only.
//! On the VBR path the user bitrate is ignored, exactly like the C++ VBR
//! path (`aacenc_lib.cpp:618-622`).
//!
//! VBR-6 is a Ferrite extension: it inherits every VBR-5 setting except the
//! configured bandwidth (20 000 Hz instead of 19 293 Hz). It is the default
//! when no profile is explicitly selected. VBR-5 remains available unchanged
//! as the upstream-compatible baseline.
//!
//! VBR-7 is a second Ferrite extension and an opt-in top tier: it inherits
//! every VBR-6 setting except the quality factor (0.035 instead of 0.070,
//! tuned to centre the stereo music average near 256 kbit/s), so it spends
//! substantially more bits at the same nominal rate and reservoir cap. It
//! is deliberately excluded from [`VbrMode::ALL`] (so it is never a
//! nearest-profile candidate and the public `[VbrMode; 6]` type is
//! unchanged); the FPE CBR rule in [`BitrateMode::psy_profile`] resolves
//! high CBR targets to it directly. It is not a VBR default anywhere.
//!
//! CBR mode ([`EncoderConfig::new_cbr`]) is a variant of the
//! `#[non_exhaustive]` [`BitrateMode`] type, so existing downstream
//! matches on the mode type keep compiling and every
//! VBR constructor/accessor keeps its original meaning: the mapped VBR
//! profile a CBR configuration resolves to for psychoacoustic setup is
//! exposed through [`EncoderConfig::vbr_mode`] /
//! [`EncoderConfig::profile`], while [`EncoderConfig::bitrate_mode`] is the
//! authoritative selection. There is still no ABR mode.

use super::channel_map::ChannelMode;
use core::fmt;

use super::adts::{sample_rate_index, AdtsError};

/// Audio object type: AAC-LC only (`aacenc_lib.cpp:557-560`).
pub const AOT_AAC_LC: u32 = 2;
/// VBR-6 configured bandwidth in Hz (Ferrite extension; VBR-5 is 19 293 Hz).
pub const VBR_6_BANDWIDTH_HZ: u32 = 20_000;
/// Long frame length for AAC-LC (`aacenc_lib.cpp:608-613`).
///
/// Note: `AdjustEncSettings` also passes 960 through, but
/// `FDKaacEnc_Initialize` rejects it for non-low-delay AOTs
/// (`aacenc.cpp:496-514`), so only 1024 is constructible here.
pub const FRAME_LENGTH: usize = 1024;
/// Sample rates accepted for AAC-LC (`aacenc.cpp:452-468`).
pub const SUPPORTED_SAMPLE_RATES: [u32; 12] = [
    8000, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000, 64000, 88200, 96000,
];
/// Minimum CBR target bitrate per effective (non-LFE) channel, in bit/s.
/// Mono therefore starts at 16 000 bit/s and stereo at 32 000 bit/s.
pub const CBR_MIN_BITRATE_PER_CHANNEL: u32 = 16_000;
/// Maximum CBR target bitrate per effective channel for multichannel
/// configurations, in bit/s (stereo therefore tops out at 320 000 bit/s).
pub const CBR_MAX_BITRATE_PER_CHANNEL: u32 = 160_000;
/// Maximum CBR target bitrate for mono, in bit/s. Mono admits the higher
/// per-channel ceiling because single-channel AAC-LC at 192/256 kbit/s is a
/// supported operating point of the validated 44.1/48 kHz matrix.
pub const CBR_MAX_BITRATE_MONO: u32 = 256_000;

/// Output transport. The stripped encoder supports ADTS and RAW only;
/// LATM/LOAS/ADIF are rejected (`aacenc_lib.cpp:593-607`).
///
/// With [`TransportType::Raw`], each emitted frame is a raw AAC-LC access
/// unit without a 7-byte ADTS header, suitable for MP4/M4A (`mp4a`/`esds`),
/// HLS/fMP4, WebCodecs, and RTP muxers, which carry the configuration
/// out-of-band via [`audio_specific_config`](EncoderConfig::audio_specific_config)
/// (or `Encoder::audio_specific_config`). The raw payload is byte-identical
/// to the corresponding ADTS frame's payload: rate-control decisions are
/// transport-independent, so a Raw frame is exactly `adts_frame[7..]`.
/// [`TransportType::Adts`] remains the default and is byte-unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TransportType {
    /// Raw AAC access units (ASC out-of-band).
    ///
    /// Each emitted frame is one raw-data block with no ADTS header; pair
    /// it with the two-byte AudioSpecificConfig from
    /// [`audio_specific_config`](EncoderConfig::audio_specific_config).
    Raw,
    /// ADTS framing (default, as in `aac-enc.c`).
    Adts,
}

/// Configuration rejection reasons. Each maps to an `AACENC_INVALID_CONFIG`
/// return on the corresponding C++ path cited per variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConfigError {
    /// Not in the `aacenc.cpp:452-468` whitelist.
    UnsupportedSampleRate(u32),
    /// No channel-mode row for this count (`aacenc_lib.cpp:668-671`).
    UnsupportedChannelCount(u32),
    /// Not 1024 (`aacenc_lib.cpp:611-613`, `aacenc.cpp:496-514`).
    UnsupportedFrameLength(usize),
    /// ADTS CRC was requested for a non-ADTS transport; the CRC only exists
    /// in the ADTS header, so the combination is rejected rather than
    /// silently ignored.
    AdtsCrcRequiresAdts,
    /// CBR target bitrate outside the supported range for the channel
    /// count. Carries the requested bitrate, the channel count it was
    /// requested for, and the inclusive supported range, so the rejection
    /// is self-describing.
    UnsupportedBitrate {
        /// Requested total CBR target bitrate in bit/s.
        bitrate_bps: u32,
        /// Channel count the bitrate was requested for.
        channels: u32,
        /// Inclusive minimum supported total bitrate in bit/s.
        min_bps: u32,
        /// Inclusive maximum supported total bitrate in bit/s.
        max_bps: u32,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::UnsupportedSampleRate(rate) => {
                write!(f, "unsupported sample rate: {rate}")
            }
            ConfigError::UnsupportedChannelCount(ch) => {
                write!(f, "unsupported channel count: {ch}")
            }
            ConfigError::UnsupportedFrameLength(fl) => {
                write!(f, "unsupported frame length: {fl}")
            }
            ConfigError::AdtsCrcRequiresAdts => {
                write!(f, "ADTS CRC requires ADTS transport (got Raw)")
            }
            ConfigError::UnsupportedBitrate {
                bitrate_bps,
                channels,
                min_bps,
                max_bps,
            } => write!(
                f,
                "unsupported CBR bitrate {bitrate_bps} bit/s for {channels} channel(s) \
                 (supported range {min_bps}..={max_bps} bit/s)"
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

/// VBR profile identifier. VBR-1 through VBR-5 are the upstream FDK AAC
/// modes (`aacenc.h:189-197`, `qc_data.h:114-124`, v3.0.0 tables);
/// VBR-6 is a Ferrite extension (VBR-5 settings with 20 kHz bandwidth) and
/// VBR-7 is a further Ferrite extension (VBR-6 settings with quality
/// factor 0.035; opt-in top tier, excluded from [`VbrMode::ALL`]).
/// Discriminants match the C enum values (`AACENC_BR_MODE_VBR_*`) for
/// VBR-1..=6; VBR-7's discriminant 7 has no upstream counterpart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum VbrMode {
    /// Upstream FDK VBR-1 (very low bitrate).
    Vbr1 = 1,
    /// Upstream FDK VBR-2.
    Vbr2 = 2,
    /// Upstream FDK VBR-3.
    Vbr3 = 3,
    /// Upstream FDK VBR-4.
    Vbr4 = 4,
    /// Upstream FDK VBR-5 (very high bitrate baseline).
    Vbr5 = 5,
    /// Ferrite extension: VBR-5 settings with 20 000 Hz bandwidth.
    /// Default when no profile is explicitly selected.
    Vbr6 = 6,
    /// Ferrite extension: VBR-6 settings with quality factor 0.035 (opt-in
    /// top tier). Deliberately not part of [`VbrMode::ALL`], so it is
    /// never a nearest-profile candidate; FPE CBR targets at or above
    /// 96 kbit/s per effective channel resolve to it directly (see
    /// [`BitrateMode::psy_profile`]).
    Vbr7 = 7,
}

impl VbrMode {
    /// Profiles 1–6 in order. VBR-7 is intentionally absent: this list is
    /// the candidate set for the CBR nearest-profile mapping
    /// ([`BitrateMode::psy_profile`]), and resizing it would silently
    /// change existing CBR encodes and break the public `[VbrMode; 6]`
    /// type. VBR-7 remains selectable explicitly via
    /// [`from_number`](Self::from_number) / [`from_str`](Self::from_str),
    /// and is the direct resolution target of the FPE CBR rule in
    /// `psy_profile` (>= 96 kbit/s per effective channel); the Q31
    /// nearest-profile mapping over this list is unchanged.
    pub const ALL: [VbrMode; 6] = [
        VbrMode::Vbr1,
        VbrMode::Vbr2,
        VbrMode::Vbr3,
        VbrMode::Vbr4,
        VbrMode::Vbr5,
        VbrMode::Vbr6,
    ];

    /// Profile number (1–7) as used by `--vbr` and the C enum.
    pub fn number(self) -> u32 {
        self as u32
    }

    /// Parse a profile number (1–7). Rejects anything else.
    pub fn from_number(n: u32) -> Option<Self> {
        match n {
            1 => Some(VbrMode::Vbr1),
            2 => Some(VbrMode::Vbr2),
            3 => Some(VbrMode::Vbr3),
            4 => Some(VbrMode::Vbr4),
            5 => Some(VbrMode::Vbr5),
            6 => Some(VbrMode::Vbr6),
            7 => Some(VbrMode::Vbr7),
            _ => None,
        }
    }

    /// Central profile definition (see [`VbrProfile`]).
    pub fn profile(self) -> VbrProfile {
        VbrProfile::for_mode(self)
    }
}

impl fmt::Display for VbrMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VBR-{}", self.number())
    }
}

impl core::str::FromStr for VbrMode {
    type Err = VbrParseError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        // Accept "1".."7", "vbr1".."vbr7", "VBR-1".. etc. for CLI convenience.
        let digits = trimmed
            .strip_prefix("VBR-")
            .or_else(|| trimmed.strip_prefix("vbr-"))
            .or_else(|| trimmed.strip_prefix("VBR"))
            .or_else(|| trimmed.strip_prefix("vbr"))
            .unwrap_or(trimmed);
        match digits.parse::<u32>() {
            Ok(n) => VbrMode::from_number(n).ok_or(VbrParseError(n.to_string())),
            Err(_) => Err(VbrParseError(s.to_string())),
        }
    }
}

/// Rejection reason for an invalid VBR profile number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VbrParseError(String);

impl VbrParseError {
    /// The rejected input text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for VbrParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid VBR profile: {} (expected 1 through 7)", self.0)
    }
}

impl std::error::Error for VbrParseError {}

/// Profile origin: upstream FDK AAC vs Ferrite extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum VbrOrigin {
    /// Parameter row from upstream Fraunhofer FDK AAC v3.0.0.
    UpstreamFdk,
    /// Ferrite-specific extension (not an upstream FDK profile).
    FerriteExtension,
}

impl fmt::Display for VbrOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VbrOrigin::UpstreamFdk => write!(f, "FDK"),
            VbrOrigin::FerriteExtension => write!(f, "Ferrite"),
        }
    }
}

/// Central VBR profile definition.
///
/// Mono and stereo values below are total nominal bitrates. In the original
/// FDK configuration table (`aacenc.cpp:199-205`) the stereo values are
/// specified per channel; the effective stereo total is twice that value.
/// This struct preserves that distinction: `stereo_per_channel_bitrate` is
/// the table entry, `stereo_total_bitrate()` derives the total.
///
/// Bandwidth is the configured maximum coding bandwidth in Hz, subject to
/// the sample-rate Nyquist limit (`min(bandwidth, sample_rate/2)`).
/// Quality factor is the internal psychoacoustic threshold-adjustment
/// parameter (`tableVbrQualFactor`, `qc_main.cpp:122-133`), not a user-facing
/// quality score or bitrate multiplier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VbrProfile {
    mode: VbrMode,
    name: &'static str,
    origin: VbrOrigin,
    mono_bitrate: u32,
    stereo_per_channel_bitrate: u32,
    bandwidth_hz: u32,
    qual_factor: f32,
    qual_q31: i32,
}

impl VbrProfile {
    /// Look up the central definition for a mode.
    pub fn for_mode(mode: VbrMode) -> Self {
        match mode {
            VbrMode::Vbr1 => Self {
                mode,
                name: "VBR-1",
                origin: VbrOrigin::UpstreamFdk,
                mono_bitrate: 32_000,
                stereo_per_channel_bitrate: 20_000,
                bandwidth_hz: 13_000,
                qual_factor: 0.150,
                // FL2FXCONST_DBL(0.150f): (float)0.15 * 2^31.
                qual_q31: 0x13333340,
            },
            VbrMode::Vbr2 => Self {
                mode,
                name: "VBR-2",
                origin: VbrOrigin::UpstreamFdk,
                mono_bitrate: 40_000,
                stereo_per_channel_bitrate: 32_000,
                bandwidth_hz: 13_000,
                qual_factor: 0.162,
                // FL2FXCONST_DBL(0.162f).
                qual_q31: 0x14bc6a80,
            },
            VbrMode::Vbr3 => Self {
                mode,
                name: "VBR-3",
                origin: VbrOrigin::UpstreamFdk,
                mono_bitrate: 56_000,
                stereo_per_channel_bitrate: 48_000,
                bandwidth_hz: 15_750,
                qual_factor: 0.176,
                // FL2FXCONST_DBL(0.176f).
                qual_q31: 0x16872b00,
            },
            VbrMode::Vbr4 => Self {
                mode,
                name: "VBR-4",
                origin: VbrOrigin::UpstreamFdk,
                mono_bitrate: 72_000,
                stereo_per_channel_bitrate: 64_000,
                bandwidth_hz: 16_500,
                qual_factor: 0.120,
                // FL2FXCONST_DBL(0.120f).
                qual_q31: 0x0f5c28f0,
            },
            VbrMode::Vbr5 => Self {
                mode,
                name: "VBR-5",
                origin: VbrOrigin::UpstreamFdk,
                mono_bitrate: 112_000,
                stereo_per_channel_bitrate: 96_000,
                bandwidth_hz: 19_293,
                qual_factor: 0.070,
                // FL2FXCONST_DBL(0.070f) = C-probed 0x08f5c290.
                qual_q31: 0x08f5c290,
            },
            VbrMode::Vbr6 => Self {
                mode,
                name: "VBR-6",
                origin: VbrOrigin::FerriteExtension,
                mono_bitrate: 112_000,
                stereo_per_channel_bitrate: 96_000,
                bandwidth_hz: 20_000,
                qual_factor: 0.070,
                // Same as VBR-5 (inherits all VBR-5 settings except bandwidth).
                qual_q31: 0x08f5c290,
            },
            VbrMode::Vbr7 => Self {
                mode,
                name: "VBR-7",
                origin: VbrOrigin::FerriteExtension,
                mono_bitrate: 112_000,
                stereo_per_channel_bitrate: 96_000,
                bandwidth_hz: 20_000,
                // Ferrite top tier: same as VBR-6 except the quality
                // factor. Tuned (2026-12-18) to centre the stereo music
                // average near 256 kbit/s (measured 257.2 kbit/s on the
                // m7-music+eroica fixtures, defaults off); q=0.0 delivered
                // 353.8 kbit/s at the same nominal rate/cap.
                qual_factor: 0.035,
                // FL2FXCONST_DBL(0.035f).
                qual_q31: 0x047ae148,
            },
        }
    }

    /// Profile identifier.
    pub fn mode(self) -> VbrMode {
        self.mode
    }
    /// Profile name (`VBR-1` … `VBR-7`).
    pub fn name(self) -> &'static str {
        self.name
    }
    /// Origin (upstream FDK vs Ferrite extension).
    pub fn origin(self) -> VbrOrigin {
        self.origin
    }
    /// Mono total nominal bitrate in bit/s.
    pub fn mono_bitrate(self) -> u32 {
        self.mono_bitrate
    }
    /// Stereo per-channel nominal bitrate (FDK table entry) in bit/s.
    pub fn stereo_per_channel_bitrate(self) -> u32 {
        self.stereo_per_channel_bitrate
    }
    /// Stereo total nominal bitrate in bit/s (2 × per-channel entry).
    pub fn stereo_total_bitrate(self) -> u32 {
        self.stereo_per_channel_bitrate * 2
    }
    /// Configured bandwidth limit in Hz (before Nyquist clamping).
    pub fn bandwidth_hz(self) -> u32 {
        self.bandwidth_hz
    }
    /// VBR quality factor (float form).
    pub fn qual_factor(self) -> f32 {
        self.qual_factor
    }
    /// VBR quality factor in Q31 (`FL2FXCONST_DBL` form).
    pub fn qual_q31(self) -> i32 {
        self.qual_q31
    }

    /// FPE-only tuned bandwidth for this profile (Ferrite VBR 1–4 tuning;
    /// see `rust/docs/benchmarks/vbr14-tuning.md`). VBR-1..4 use a raised,
    /// strictly increasing bandwidth ladder (18 250 / 18 500 / 18 750 /
    /// 19 000 Hz) in the FPE engine only; VBR-5/6/7 and the Q31 engine keep
    /// the upstream table value ([`Self::bandwidth_hz`]). The tuned values
    /// sit just above the 48 kHz short-block low-pass line (96) at which
    /// the twelfth short SFB becomes active — the derivations that accompany
    /// bandwidth (active bands, TNS stop band, `meanPe`) are what move.
    pub fn fpe_bandwidth_hz(self) -> u32 {
        match self.mode {
            VbrMode::Vbr1 => 18_250,
            VbrMode::Vbr2 => 18_500,
            VbrMode::Vbr3 => 18_750,
            VbrMode::Vbr4 => 19_000,
            _ => self.bandwidth_hz,
        }
    }

    /// FPE-only tuned VBR quality factor for this profile. VBR-1..4 use a
    /// strictly decreasing ladder (0.250 / 0.225 / 0.200 / 0.170, coarser
    /// than upstream at the low end) in the FPE engine only; VBR-5/6/7 keep
    /// the upstream value. A larger factor lifts thresholds more (chaos
    /// reduction) and therefore spends fewer bits; the ladder restores a
    /// monotonic quality/rate ordering that the upstream non-monotonic
    /// table (0.150 / 0.162 / 0.176 / 0.120) does not have at VBR-1/2.
    pub fn fpe_qual_factor(self) -> f32 {
        match self.mode {
            VbrMode::Vbr1 => 0.250,
            VbrMode::Vbr2 => 0.225,
            VbrMode::Vbr3 => 0.200,
            VbrMode::Vbr4 => 0.170,
            _ => self.qual_factor,
        }
    }

    /// FPE-only tuned VBR quality factor in Q31 form
    /// (`round((f32)qual * 2^31)`, the `FL2FXCONST_DBL` rule; this rounding
    /// reproduces every upstream table constant in [`Self::qual_q31`]).
    pub fn fpe_qual_q31(self) -> i32 {
        match self.mode {
            VbrMode::Vbr1 => 0x2000_0000,
            VbrMode::Vbr2 => 0x1ccc_ccc0,
            VbrMode::Vbr3 => 0x1999_99a0,
            VbrMode::Vbr4 => 0x15c2_8f60,
            _ => self.qual_q31,
        }
    }

    /// Per-channel nominal bitrate for a mono (`true`) or stereo (`false`)
    /// configuration. Multichannel configurations use the stereo per-channel
    /// entry, matching `FDKaacEnc_GetVBRBitrate` (`aacenc.cpp:216-246`).
    pub fn channel_bitrate(self, is_mono: bool) -> u32 {
        if is_mono {
            self.mono_bitrate
        } else {
            self.stereo_per_channel_bitrate
        }
    }
}

/// Inclusive supported total-bitrate range (min, max) in bit/s for a CBR
/// target on `channels` channels: 16 000 bit/s per effective channel at
/// the low end, capped at [`CBR_MAX_BITRATE_MONO`] for mono and at
/// [`CBR_MAX_BITRATE_PER_CHANNEL`] per effective channel otherwise.
pub(crate) fn cbr_bitrate_range(channels: u32) -> (u32, u32) {
    let effective = ChannelMode::from_channel_count(channels)
        .and_then(|mode| mode.info())
        .map(|info| info.effective_channels())
        .unwrap_or_else(|| channels.max(1));
    let min_bps = CBR_MIN_BITRATE_PER_CHANNEL * effective;
    let max_bps = if channels == 1 {
        CBR_MAX_BITRATE_MONO
    } else {
        CBR_MAX_BITRATE_PER_CHANNEL * effective
    };
    (min_bps, max_bps)
}

/// Validate a CBR target bitrate for `channels` channels.
pub(crate) fn validate_cbr_bitrate(bitrate_bps: u32, channels: u32) -> Result<(), ConfigError> {
    let (min_bps, max_bps) = cbr_bitrate_range(channels);
    if bitrate_bps < min_bps || bitrate_bps > max_bps {
        return Err(ConfigError::UnsupportedBitrate {
            bitrate_bps,
            channels,
            min_bps,
            max_bps,
        });
    }
    Ok(())
}

/// Encoder rate-control mode: a VBR profile or a CBR target bitrate.
///
/// This is the authoritative mode selection on [`EncoderConfig`] (see
/// [`EncoderConfig::bitrate_mode`]). As a `#[non_exhaustive]` enum,
/// existing downstream matches keep compiling when variants are added,
/// and every VBR constructor keeps its original meaning.
///
/// # CBR semantics
///
/// [`Cbr`](Self::Cbr) carries the **total** target bitrate in bit/s for the
/// whole stream (all channels; e.g. `128_000` for a 128 kbit/s encode,
/// mono or stereo). The delivered average bitrate — complete ADTS frames
/// (header included) over encoded samples — tracks the target within a
/// few percent on any programme material and any duration of a second or
/// more:
///
/// - Each frame's bits are budgeted from the target by the same
///   `adjust_bitrate` cumulative rounding the VBR path uses for its
///   padding remainder, so fractional bits-per-frame targets accumulate
///   exactly instead of being truncated per frame.
/// - The rate control (`aac_enc::rate`) works against that per-frame
///   average plus a small bounded bit reservoir
///   (see `CBR_RESERVOIR_BITS_PER_EFF_CHANNEL` in `rate.rs`: 1024 bits per
///   effective channel, starting half full). Quiet frames may underspend
///   and save reservoir bits; loud frames may borrow them. Frames are
///   fill-padded (AAC `FIL` elements) up to at least
///   `average − reservoir headroom`, so even silence is delivered at the
///   target rate. The reservoir bound is also the worst-case average-rate
///   residue on short clips: at 64 kbit/s it is at most ~1.6 % of a
///   one-second stereo encode and shrinks with duration.
/// - The 56-bit ADTS header is part of the target budget (the FDK
///   transport-inclusive accounting). M4A output strips that header, so
///   its audio-payload rate sits the header rate (56 bit/frame ≈
///   2.6 kbit/s at 48 kHz) below the target — within the same few-percent
///   band at every supported CBR rate.
/// - Psychoacoustic setup (embedded `minSnr` snapshots, bandwidth,
///   quality factor, `peOffset`) is keyed by bitrate in the FDK tables
///   this encoder ports, and no snapshots exist for arbitrary CBR
///   per-channel bitrates. A CBR configuration therefore resolves to a
///   VBR profile for that channel count and uses that profile's
///   psychoacoustic parameters, while the actual bit budget above is
///   driven by the requested target. Resolution (see
///   [`psy_profile`](Self::psy_profile)): on the FPE engine, targets at
///   or above 96 kbit/s per effective channel resolve to VBR-7 (owner
///   decision 2026-12-18: the tuned top tier also fronts high FPE CBR
///   targets); everywhere else the nearest VBR profile by nominal total
///   bitrate (log-distance; ties resolve to the wider-bandwidth profile,
///   so Q31 192 kbit/s stereo resolves to VBR-6 rather than VBR-5). The
///   resolved profile is what [`EncoderConfig::vbr_mode`] /
///   [`EncoderConfig::profile`] return in CBR mode;
///   [`EncoderConfig::bitrate_mode`] remains the authoritative selection.
///
/// Both psychoacoustic engines (FPE default and the Q31 reference)
/// honour the same CBR budget; the engine choice changes the
/// psychoacoustic decisions, not the rate accounting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BitrateMode {
    /// Variable bitrate with an explicit VBR profile (see [`VbrMode`]).
    Vbr(VbrMode),
    /// Constant/constrained target bitrate: total target in bit/s for the
    /// whole stream (all channels). Validated per channel count by
    /// [`EncoderConfig::new_cbr`] (see the type documentation for the
    /// supported range).
    Cbr(u32),
}

impl BitrateMode {
    /// True for the CBR variant.
    pub fn is_cbr(self) -> bool {
        matches!(self, Self::Cbr(_))
    }

    /// True for the VBR variant.
    pub fn is_vbr(self) -> bool {
        matches!(self, Self::Vbr(_))
    }

    /// The CBR target bitrate in bit/s, or `None` in VBR mode.
    pub fn target_bitrate_bps(self) -> Option<u32> {
        match self {
            Self::Cbr(bps) => Some(bps),
            Self::Vbr(_) => None,
        }
    }

    /// The explicit VBR profile, or `None` in CBR mode. (In CBR mode the
    /// *mapped* psychoacoustic profile is available through
    /// [`EncoderConfig::vbr_mode`]; this accessor reports only an explicit
    /// VBR selection.)
    pub fn vbr_mode(self) -> Option<VbrMode> {
        match self {
            Self::Vbr(mode) => Some(mode),
            Self::Cbr(_) => None,
        }
    }

    /// `(is_mono, effective_channels)` for a channel count, with the
    /// fallback [`psy_profile`](Self::psy_profile) has always used for
    /// unmapped counts. Shared by the nearest-profile search and the
    /// FPE CBR threshold below so both count channels identically.
    fn channel_layout(channels: u32) -> (bool, u32) {
        match ChannelMode::from_channel_count(channels) {
            Some(mode) => {
                let eff = mode
                    .info()
                    .map(|info| info.effective_channels())
                    .unwrap_or_else(|| channels.max(1));
                (mode.is_mono(), eff)
            }
            None => (channels == 1, channels.max(1)),
        }
    }

    /// VBR profile whose psychoacoustic parameters this mode resolves to
    /// for `channels` channels under `engine`: the explicit profile in
    /// VBR mode; in CBR mode, VBR-7 when `engine` is FPE and the target
    /// is at least 96 000 bit/s per effective channel, otherwise the
    /// nearest VBR profile by nominal total bitrate (log-distance, ties
    /// to the wider bandwidth) over [`VbrMode::ALL`] (profiles 1–6).
    /// See the type documentation. The Q31 engine never resolves to
    /// VBR-7 via CBR, so its mappings are unchanged.
    pub(crate) fn psy_profile(self, channels: u32, engine: PsyEngineKind) -> VbrMode {
        match self {
            Self::Vbr(mode) => mode,
            Self::Cbr(bps) => {
                let (is_mono, effective) = Self::channel_layout(channels);
                if engine == PsyEngineKind::Fpe && bps >= 96_000u32.saturating_mul(effective) {
                    return VbrMode::Vbr7;
                }
                let target = f64::from(bps.max(1));
                let mut best = VbrMode::Vbr6;
                let mut best_score = f64::INFINITY;
                for candidate in VbrMode::ALL {
                    let profile = candidate.profile();
                    let nominal = f64::from(profile.channel_bitrate(is_mono) * effective);
                    // Log-distance: a 2x miss scores the same up or down
                    // the ladder, matching perceptual rate scaling.
                    let score = (nominal / target).ln().abs();
                    let wider_on_tie = score == best_score
                        && profile.bandwidth_hz() > best.profile().bandwidth_hz();
                    if score < best_score || wider_on_tie {
                        best = candidate;
                        best_score = score;
                    }
                }
                best
            }
        }
    }
}

impl fmt::Display for BitrateMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vbr(mode) => write!(f, "{mode}"),
            Self::Cbr(bps) => write!(f, "CBR {bps} bit/s"),
        }
    }
}

/// Psychoacoustic engine selection (FPE planning ADR-0001,
/// `docs/fpe/06-encoder-integration.md` §1–§2).
///
/// [`PsyEngineKind::Fpe`] is the floating-point psychoacoustic engine under
/// `aac_enc::fpe` and the **production default** as of the OD-12 promotion
/// (owner decision, 2 December 2026 — see
/// `docs/fpe/assessment/FPE-default-promotion-decision-2026-12-02.md`).
/// [`PsyEngineKind::Q31`] is the validated bit-faithful fixed-point engine and
/// remains fully selectable as the **numerical reference**. Runtime enum, not
/// a Cargo feature, so both engines live in one binary for the in-binary
/// Q31↔FPE differential harness.
///
/// Selection is honoured end to end: [`EncoderConfig::new`] and
/// [`EncoderConfig::new_with_mode`] start from the default, and
/// [`EncoderConfig::with_psy_engine`] picks either lane explicitly while
/// [`crate::aac_enc::encoder::Encoder::new`] preserves the caller's choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PsyEngineKind {
    /// Floating-point psychoacoustic engine (FPE) — production default.
    #[default]
    Fpe,
    /// Validated Q31 fixed-point psychoacoustic engine (selectable
    /// numerical reference).
    Q31,
}

/// Validated encoder configuration for the AAC-LC VBR and CBR paths.
///
/// Afterburner is not a field: it is unconditionally on
/// (`aacenc_lib.cpp:564-565,574`, `aacenc.cpp:716` with `invQuant=2`).
/// PNS is effectively off for every VBR profile by FDK's post-configuration
/// logic (`aacenc_lib.cpp:1173-1176`: VBR without PNS; also disabled when
/// TNS is off), even though the AAC-LC defaults initially enable it.
/// TNS, M/S and conditional intensity stereo follow the shared AAC-LC path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EncoderConfig {
    sample_rate: u32,
    channels: u32,
    frame_length: usize,
    transport: TransportType,
    /// Psychoacoustic profile this configuration resolves to: the explicit
    /// VBR profile in VBR mode, the mapped nearest profile in CBR mode
    /// (see [`BitrateMode`]). Stored explicitly so every profile-keyed
    /// derivation below stays a plain table lookup.
    vbr_mode: VbrMode,
    /// Authoritative rate-control selection. Kept in sync with
    /// `vbr_mode` by every constructor/builder: `Vbr(m)` stores `m`, and
    /// `Cbr(bps)` stores the mapped profile in `vbr_mode`.
    bitrate_mode: BitrateMode,
    /// Psychoacoustic engine selection (additive; default is
    /// [`PsyEngineKind::default`], FPE since the OD-12 promotion). Both lanes
    /// remain explicitly selectable through [`Self::with_psy_engine`].
    psy_engine: PsyEngineKind,
    /// ADTS CRC opt-in (`protection_absent = 0`, 9-byte header). Only
    /// meaningful under [`TransportType::Adts`]; rejected with
    /// [`ConfigError::AdtsCrcRequiresAdts`] under Raw. Default off, keeping
    /// the historical 7-byte header.
    adts_crc: bool,
    /// Phase 3 P3.1 tonality-corrected masking strength (ADR-0006). `0.0` — the
    /// library default since OD-42 (2026-12-18, reversing the OD-38 promotion) —
    /// disables the model, skips its measurement entirely, and keeps the
    /// threshold lane bit-identical to the pre-Phase-3 law; `1.0`, the OD-38
    /// default, applies the full Johnston masking deviation. FPE only; the Q31
    /// reference engine ignores it. The OD-38 promotion was accepted under
    /// OD-41 (ADR-0006 §11.5) with listening confirmation (OD-11) outstanding;
    /// OD-42 retains that history and requires corpus validation before any
    /// re-promotion.
    tonality_strength: f64,
    /// Phase 3 P3.2 absolute threshold of hearing (ADR-0006 §3). `false` — the
    /// library default since OD-42 (2026-12-18, reversing the OD-38 promotion) —
    /// skips the conversion and keeps the threshold lane bit-identical to the
    /// pre-Phase-3 law; `true`, the OD-38 default, converts the tabulated
    /// ISO 226 curve and raises the PCM floor with it. FPE only; the Q31
    /// reference engine ignores it.
    ath_enabled: bool,
    /// Playback level reference for the ATH: `0 dBFS ≡ ath_l_ref_db` dB SPL
    /// (decision A-1). Meaningless unless `ath_enabled`.
    ath_l_ref_db: f64,
    /// Upper bound on the ATH floor in dB re full scale. Measured at 48 kHz it
    /// is inert at the ratified `-40.0` (the sampled curve peaks at `-49.9 dB`
    /// re FS in the 47 Hz band) and tightens from `-50` down; see
    /// `fpe/ath.rs` and ADR-0006 §10.2.
    ath_max_db_re_fs: f64,
}

impl EncoderConfig {
    /// Validate and build a configuration with the default profile (VBR-6).
    /// Fails exactly where the C++ paths return `AACENC_INVALID_CONFIG` /
    /// `AAC_ENC_UNSUPPORTED_*`.
    pub fn new(
        sample_rate: u32,
        channels: u32,
        frame_length: usize,
        transport: TransportType,
    ) -> Result<Self, ConfigError> {
        Self::new_with_mode(
            sample_rate,
            channels,
            frame_length,
            transport,
            VbrMode::Vbr6,
        )
    }

    /// Validate and build a configuration with an explicit VBR profile.
    pub fn new_with_mode(
        sample_rate: u32,
        channels: u32,
        frame_length: usize,
        transport: TransportType,
        vbr_mode: VbrMode,
    ) -> Result<Self, ConfigError> {
        Self::new_with_bitrate_mode(
            sample_rate,
            channels,
            frame_length,
            transport,
            BitrateMode::Vbr(vbr_mode),
        )
    }

    /// Validate and build a configuration with an explicit CBR target
    /// bitrate (total bit/s for the whole stream; see [`BitrateMode`] for
    /// the delivered-rate and reservoir semantics).
    ///
    /// Fails with [`ConfigError::UnsupportedBitrate`] when `bitrate_bps`
    /// is outside the supported range for `channels` (16 000 bit/s per
    /// effective channel at the low end; up to 256 000 bit/s mono /
    /// 160 000 bit/s per effective channel otherwise), after the usual
    /// sample-rate/channel/frame-length validation.
    ///
    /// # Examples
    ///
    /// ```
    /// use ferrite_aac::aac_enc::config::{BitrateMode, EncoderConfig, TransportType};
    ///
    /// let cfg = EncoderConfig::new_cbr(48000, 2, 1024, TransportType::Adts, 128_000).unwrap();
    /// assert_eq!(cfg.bitrate_mode(), BitrateMode::Cbr(128_000));
    /// assert_eq!(cfg.nominal_bitrate(), 128_000);
    /// assert!(EncoderConfig::new_cbr(48000, 2, 1024, TransportType::Adts, 8_000).is_err());
    /// ```
    pub fn new_cbr(
        sample_rate: u32,
        channels: u32,
        frame_length: usize,
        transport: TransportType,
        bitrate_bps: u32,
    ) -> Result<Self, ConfigError> {
        Self::new_with_bitrate_mode(
            sample_rate,
            channels,
            frame_length,
            transport,
            BitrateMode::Cbr(bitrate_bps),
        )
    }

    /// Validate and build a configuration with an explicit
    /// [`BitrateMode`]. This is the shared constructor behind
    /// [`new_with_mode`](Self::new_with_mode) and
    /// [`new_cbr`](Self::new_cbr); the validation order (sample rate,
    /// channels, frame length, then CBR bitrate range) is identical for
    /// every path.
    pub fn new_with_bitrate_mode(
        sample_rate: u32,
        channels: u32,
        frame_length: usize,
        transport: TransportType,
        bitrate_mode: BitrateMode,
    ) -> Result<Self, ConfigError> {
        if !SUPPORTED_SAMPLE_RATES.contains(&sample_rate) {
            return Err(ConfigError::UnsupportedSampleRate(sample_rate));
        }
        if ChannelMode::from_channel_count(channels).is_none() {
            return Err(ConfigError::UnsupportedChannelCount(channels));
        }
        if frame_length != FRAME_LENGTH {
            return Err(ConfigError::UnsupportedFrameLength(frame_length));
        }
        if let BitrateMode::Cbr(bps) = bitrate_mode {
            validate_cbr_bitrate(bps, channels)?;
        }
        // Construction starts from the default engine (FPE); the CBR
        // resolution below is engine-aware, and `with_psy_engine`
        // re-resolves it if the caller switches engine afterwards.
        let psy_engine = PsyEngineKind::default();
        let vbr_mode = bitrate_mode.psy_profile(channels, psy_engine);
        Ok(Self {
            // OD-42 (2026-12-18): the FPE perceptual models are off by
            // default again, reversing the OD-38 promotion (ADR-0006;
            // docs/fpe/assessment/
            // ADR0006-OD42-perceptual-defaults-off-2026-12-18.md).
            // Superseded OD-38 default: `tonality_strength: 1.0,
            // ath_enabled: true`. The opt-in path
            // (`with_tonality_strength(1.0).with_ath(true)`) still reproduces
            // the OD-38 FPE output byte-for-byte, and the default now
            // reproduces the pre-OD-38 output.
            tonality_strength: 0.0,
            ath_enabled: false,
            ath_l_ref_db: 96.0,
            ath_max_db_re_fs: -40.0,
            sample_rate,
            channels,
            frame_length,
            transport,
            vbr_mode,
            bitrate_mode,
            psy_engine,
            adts_crc: false,
        })
    }

    /// Primary quality target: stereo music at 48 kHz over ADTS (VBR-6).
    pub fn stereo_48k_adts() -> Self {
        Self {
            // OD-42 (2026-12-18): superseded OD-38 values were
            // `tonality_strength: 1.0, ath_enabled: true` here as well;
            // both models are off by default again.
            tonality_strength: 0.0,
            ath_enabled: false,
            ath_l_ref_db: 96.0,
            ath_max_db_re_fs: -40.0,
            sample_rate: 48000,
            channels: 2,
            frame_length: FRAME_LENGTH,
            transport: TransportType::Adts,
            vbr_mode: VbrMode::Vbr6,
            bitrate_mode: BitrateMode::Vbr(VbrMode::Vbr6),
            psy_engine: PsyEngineKind::default(),
            adts_crc: false,
        }
    }

    /// Builder: return a copy with an explicit VBR profile. This also
    /// switches a CBR configuration back to VBR mode (the authoritative
    /// [`bitrate_mode`](Self::bitrate_mode) becomes
    /// [`BitrateMode::Vbr`]), mirroring how every other builder preserves
    /// the fields it does not name.
    pub fn with_vbr_mode(self, vbr_mode: VbrMode) -> Self {
        Self {
            vbr_mode,
            bitrate_mode: BitrateMode::Vbr(vbr_mode),
            ..self
        }
    }

    /// Builder: return a copy with an explicit [`BitrateMode`].
    ///
    /// Unlike the infallible builders, this one validates: a CBR target
    /// outside the supported range for this configuration's channel count
    /// fails with [`ConfigError::UnsupportedBitrate`] and the original
    /// configuration is left usable by the caller (the builder consumes
    /// by value, so on error the caller keeps any other copy it holds).
    /// [`BitrateMode::Vbr`] is always accepted.
    pub fn with_bitrate_mode(self, bitrate_mode: BitrateMode) -> Result<Self, ConfigError> {
        if let BitrateMode::Cbr(bps) = bitrate_mode {
            validate_cbr_bitrate(bps, self.channels)?;
        }
        let vbr_mode = bitrate_mode.psy_profile(self.channels, self.psy_engine);
        Ok(Self {
            vbr_mode,
            bitrate_mode,
            ..self
        })
    }

    /// Builder: return a copy with an explicit CBR target bitrate (total
    /// bit/s). Convenience form of
    /// [`with_bitrate_mode`](Self::with_bitrate_mode) with
    /// [`BitrateMode::Cbr`]; validates the range exactly as
    /// [`new_cbr`](Self::new_cbr) does.
    pub fn with_cbr_bitrate(self, bitrate_bps: u32) -> Result<Self, ConfigError> {
        self.with_bitrate_mode(BitrateMode::Cbr(bitrate_bps))
    }

    /// Builder: return a copy with an explicit psychoacoustic engine
    /// (mirrors [`EncoderConfig::with_vbr_mode`]). The default is **FPE**
    /// (production default since OD-12); Q31 remains independently
    /// selectable as the validated numerical reference. The selection is
    /// honoured end to end by
    /// [`Encoder::new`](crate::aac_enc::encoder::Encoder::new); the
    /// `aac-convert` CLI exposes the same choice as `--engine fpe|q31`.
    /// Switching engine re-resolves the CBR psychoacoustic profile
    /// (the FPE >= 96 kbit/s-per-channel rule in
    /// [`BitrateMode::psy_profile`]); explicit VBR selections and the
    /// Q31 mapping are unaffected.
    pub fn with_psy_engine(self, psy_engine: PsyEngineKind) -> Self {
        let vbr_mode = self.bitrate_mode.psy_profile(self.channels, psy_engine);
        Self {
            psy_engine,
            vbr_mode,
            ..self
        }
    }

    /// Builder: return a copy with an explicit output transport (mirrors
    /// [`with_psy_engine`](Self::with_psy_engine)). [`TransportType::Adts`]
    /// is the default; [`TransportType::Raw`] emits bare AAC-LC access
    /// units (no 7-byte ADTS header) for MP4/M4A, HLS/fMP4, WebCodecs, and
    /// RTP muxers, paired with
    /// [`audio_specific_config`](Self::audio_specific_config). Every other
    /// field — sample rate, channels, rate-control selection, and the
    /// psychoacoustic-engine selection — is preserved.
    ///
    /// # Examples
    ///
    /// ```
    /// use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType};
    ///
    /// let cfg = EncoderConfig::stereo_48k_adts().with_transport(TransportType::Raw);
    /// assert_eq!(cfg.transport(), TransportType::Raw);
    /// assert_eq!(cfg.audio_specific_config().unwrap(), [0x11, 0x90]);
    /// ```
    pub fn with_transport(self, transport: TransportType) -> Self {
        Self { transport, ..self }
    }

    /// Builder: opt into CRC-protected ADTS frames (`protection_absent = 0`,
    /// 9-byte header with a 16-bit `crc_check` over the header and raw data
    /// block). Default is off, keeping the 7-byte header.
    ///
    /// Fails with [`ConfigError::AdtsCrcRequiresAdts`] when the transport
    /// is [`TransportType::Raw`], where no ADTS header exists to carry the
    /// CRC.
    ///
    /// # Examples
    ///
    /// ```
    /// use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType};
    ///
    /// let cfg = EncoderConfig::stereo_48k_adts().with_adts_crc(true).unwrap();
    /// assert!(cfg.adts_crc());
    /// let raw = EncoderConfig::stereo_48k_adts().with_transport(TransportType::Raw);
    /// assert!(raw.with_adts_crc(true).is_err());
    /// ```
    pub fn with_adts_crc(self, enable: bool) -> Result<Self, ConfigError> {
        if enable && self.transport != TransportType::Adts {
            return Err(ConfigError::AdtsCrcRequiresAdts);
        }
        Ok(Self {
            adts_crc: enable,
            ..self
        })
    }

    /// Builder: return a copy with an explicit Phase 3 tonality strength
    /// (ADR-0006), in `0.0..=1.0`.
    ///
    /// **FPE only.** `1.0` — the OD-38 default, now the explicit opt-in —
    /// applies the full Johnston masking deviation, bounded to ±3 dB by the
    /// model's clamps. `0.0` is the default since OD-42: it skips the
    /// tonality measurement and reproduces the flat `C_RATIO_F` law bit-exactly,
    /// so the pre-OD-38 FPE output is the default output again. Values outside the range
    /// are clamped, and a non-finite value is treated as `0.0`.
    pub fn with_tonality_strength(self, strength: f64) -> Self {
        let strength = if strength.is_finite() {
            strength.clamp(0.0, 1.0)
        } else {
            0.0
        };
        Self {
            tonality_strength: strength,
            ..self
        }
    }

    /// Phase 3 tonality strength (constructor value `0.0` since OD-42;
    /// `1.0` = full strength).
    pub fn tonality_strength(&self) -> f64 {
        self.tonality_strength
    }

    /// Builder: enable the Phase 3 P3.2 absolute threshold of hearing
    /// (ADR-0006 §3), with the owner-ratified `L_ref = 96 dB SPL` and the
    /// `-40 dB` re-full-scale cap.
    ///
    /// **FPE only.** Both constructors leave the model disabled since OD-42
    /// (the OD-38 promotion enabled it by default), so `false` is the default
    /// that skips it entirely and keeps the threshold lane bit-identical to
    /// the pre-Phase-3 law; `true` is the opt-in. Both knobs are sets of the same
    /// builder chain ([`Self::with_ath_level_reference`],
    /// [`Self::with_ath_max_db_re_fs`]).
    pub fn with_ath(self, enabled: bool) -> Self {
        Self {
            ath_enabled: enabled,
            ..self
        }
    }

    /// Builder: playback level reference for the ATH, i.e. the dB SPL assumed
    /// to correspond to 0 dBFS (decision A-1).
    ///
    /// This cannot be derived from the signal — it is a playback assumption — so
    /// it is explicit rather than tuned. A non-finite value falls back to the
    /// ratified `96.0`.
    pub fn with_ath_level_reference(self, l_ref_db: f64) -> Self {
        Self {
            ath_l_ref_db: if l_ref_db.is_finite() { l_ref_db } else { 96.0 },
            ..self
        }
    }

    /// Builder: cap on the ATH floor in dB relative to full scale. Values above
    /// `0.0` are clamped to `0.0` (the curve may never raise a band above full
    /// scale) and a non-finite value falls back to `-40.0`.
    pub fn with_ath_max_db_re_fs(self, max_db_re_fs: f64) -> Self {
        Self {
            ath_max_db_re_fs: if max_db_re_fs.is_finite() {
                max_db_re_fs.min(0.0)
            } else {
                -40.0
            },
            ..self
        }
    }

    /// Whether the Phase 3 P3.2 absolute threshold of hearing is enabled
    /// (constructor value `false` since OD-42).
    pub fn ath_enabled(&self) -> bool {
        self.ath_enabled
    }

    /// ATH playback level reference in dB SPL for `0 dBFS` (default `96.0`).
    pub fn ath_level_reference(&self) -> f64 {
        self.ath_l_ref_db
    }

    /// ATH floor cap in dB re full scale (default `-40.0`).
    pub fn ath_max_db_re_fs(&self) -> f64 {
        self.ath_max_db_re_fs
    }

    /// Selected psychoacoustic engine (default FPE since OD-12; Q31 is the
    /// selectable numerical reference). See
    /// [`EncoderConfig::with_psy_engine`].
    pub fn psy_engine(self) -> PsyEngineKind {
        self.psy_engine
    }

    /// Selected psychoacoustic VBR profile identifier.
    ///
    /// In VBR mode this is the explicit profile. In CBR mode it is the
    /// nearest-profile mapping documented on [`BitrateMode`] (the profile
    /// whose embedded psychoacoustic snapshots, bandwidth and quality
    /// factor drive the encode) — use [`bitrate_mode`](Self::bitrate_mode)
    /// for the authoritative rate-control selection.
    pub fn vbr_mode(self) -> VbrMode {
        self.vbr_mode
    }

    /// Authoritative rate-control selection (VBR profile or CBR target).
    pub fn bitrate_mode(self) -> BitrateMode {
        self.bitrate_mode
    }

    /// CBR target bitrate in bit/s, or `None` in VBR mode.
    pub fn target_bitrate_bps(self) -> Option<u32> {
        self.bitrate_mode.target_bitrate_bps()
    }

    /// Central profile definition for the selected (or, in CBR mode,
    /// mapped) profile.
    pub fn profile(self) -> VbrProfile {
        self.vbr_mode.profile()
    }

    /// Input sample rate in Hz.
    pub fn sample_rate(self) -> u32 {
        self.sample_rate
    }

    /// Input channel count.
    pub fn channels(self) -> u32 {
        self.channels
    }

    /// Frame length in samples per channel (always 1024).
    pub fn frame_length(self) -> usize {
        self.frame_length
    }

    /// Output transport.
    pub fn transport(self) -> TransportType {
        self.transport
    }

    /// Whether ADTS frames carry a CRC (`protection_absent = 0`).
    pub fn adts_crc(self) -> bool {
        self.adts_crc
    }

    /// Channel mode derived from the channel count
    /// (`FDKaacEnc_DetermineEncoderMode`, `channel_map.cpp:157-184`).
    pub fn channel_mode(self) -> ChannelMode {
        ChannelMode::from_channel_count(self.channels)
            .expect("channel count validated at construction")
    }

    /// Two-byte AudioSpecificConfig for this AAC-LC configuration.
    ///
    /// The bytes are `audioObjectType = 2` (AAC-LC), the sampling-frequency
    /// index from the encoder's authoritative rate table, the channel
    /// configuration from [`ChannelMode::channel_config`], and a
    /// `GASpecificConfig` with `frameLengthFlag = 0` (1024-sample frames),
    /// `dependsOnCoreCoder = 0`, and `extensionFlag = 0` — exactly the
    /// configuration this encoder implements.
    ///
    /// This is an out-of-band configuration for raw AAC access units; it is
    /// not the ADTS header. ADTS transport remains unchanged.
    ///
    /// # Errors
    ///
    /// [`AdtsError::UnsupportedSampleRate`] or
    /// [`AdtsError::InvalidChannelConfig`] if the configuration cannot be
    /// expressed in the two-byte form. [`EncoderConfig::new`] already rejects
    /// such values, so a successfully constructed configuration returns
    /// `Ok`.
    ///
    /// # Examples
    ///
    /// ```
    /// use ferrite_aac::aac_enc::config::EncoderConfig;
    ///
    /// let stereo_48k = EncoderConfig::stereo_48k_adts();
    /// assert_eq!(stereo_48k.audio_specific_config().unwrap(), [0x11, 0x90]);
    /// ```
    pub fn audio_specific_config(self) -> Result<[u8; 2], AdtsError> {
        let freq_idx = sample_rate_index(self.sample_rate)?;
        let channel_config = self.channel_mode().channel_config();
        if channel_config == 0 || channel_config > 15 {
            return Err(AdtsError::InvalidChannelConfig(self.channel_mode()));
        }
        let aot = AOT_AAC_LC as u8;
        Ok([
            (aot << 3) | (freq_idx >> 1),
            ((freq_idx & 1) << 7) | ((channel_config as u8) << 3),
        ])
    }

    /// Nominal bitrate in bit/s. In VBR mode: per-channel profile table
    /// entry times the effective (non-LFE) channel count
    /// (`FDKaacEnc_GetVBRBitrate`, `aacenc.cpp:216-246`); stereo total is
    /// twice the per-channel entry (e.g. VBR-5/VBR-6 stereo
    /// 2 × 96 000 = 192 000; mono 112 000). In CBR mode: the requested
    /// total target bitrate (see [`BitrateMode`]).
    pub fn nominal_bitrate(self) -> u32 {
        if let BitrateMode::Cbr(bps) = self.bitrate_mode {
            return bps;
        }
        let mode = self.channel_mode();
        let info = mode.info().expect("channel mode validated at construction");
        let per_channel = self.profile().channel_bitrate(mode.is_mono());
        per_channel * info.effective_channels()
    }

    /// Per-channel nominal bitrate in bit/s. In VBR mode this is the FDK
    /// table entry. In CBR mode it is the total target divided by the
    /// effective channel count; note the psychoacoustic setup itself is
    /// keyed by the *mapped profile's* table entry (see
    /// [`BitrateMode`]), not by this quotient.
    pub fn channel_bitrate(self) -> u32 {
        if let BitrateMode::Cbr(bps) = self.bitrate_mode {
            let mode = self.channel_mode();
            let info = mode.info().expect("channel mode validated at construction");
            return bps / info.effective_channels();
        }
        self.profile()
            .channel_bitrate(self.channel_mode().is_mono())
    }

    /// Active VBR quality factor for rate control. For the Q31 engine and
    /// for VBR-5/6/7 this is the profile table value (`qc_main.cpp:122-133`,
    /// `tableVbrQualFactor` v3.0.0 rows); for the FPE engine at VBR-1..4 it
    /// is the Ferrite tuned ladder (see [`VbrProfile::fpe_qual_factor`]).
    pub fn vbr_qual_factor(self) -> f32 {
        if self.psy_engine == PsyEngineKind::Fpe {
            self.profile().fpe_qual_factor()
        } else {
            self.profile().qual_factor()
        }
    }

    /// Active VBR quality factor in Q31 (`FL2FXCONST_DBL` form); engine-aware
    /// exactly as [`Self::vbr_qual_factor`].
    pub fn vbr_qual_q31(self) -> i32 {
        if self.psy_engine == PsyEngineKind::Fpe {
            self.profile().fpe_qual_q31()
        } else {
            self.profile().qual_q31()
        }
    }

    /// Configured bandwidth in Hz (profile table value, before Nyquist clamp).
    pub fn configured_bandwidth_hz(self) -> u32 {
        self.profile().bandwidth_hz()
    }

    /// Effective bandwidth in Hz: the active bandwidth limited by the
    /// sample-rate Nyquist limit (`min(bandwidth, sample_rate/2)`), mirroring
    /// `SfbConfig` / `DetermineBandWidth` (`bandwidth.cpp:357`).
    /// At 44.1/48 kHz the clamp is inactive for all six profiles. For the
    /// FPE engine at VBR-1..4 the active bandwidth is the Ferrite tuned
    /// ladder ([`VbrProfile::fpe_bandwidth_hz`]); otherwise it is the
    /// upstream profile value ([`Self::configured_bandwidth_hz`]).
    pub fn effective_bandwidth_hz(self) -> u32 {
        let active = if self.psy_engine == PsyEngineKind::Fpe {
            self.profile().fpe_bandwidth_hz()
        } else {
            self.profile().bandwidth_hz()
        };
        active.min(self.sample_rate / 2)
    }

    /// Encoder delay in samples per channel: MDCT plus block-switching
    /// look-ahead, `DELAY_AAC(fl) = fl + 4*(fl/8) + (fl/8)/2`
    /// (`aacenc_lib.cpp:132-137`), i.e. 1024 + 512 + 64 = 1600.
    /// Callers must compensate this many samples for gapless output.
    pub fn encoder_delay(self) -> usize {
        let short = self.frame_length / 8;
        self.frame_length + 4 * short + short / 2
    }

    /// PCM samples per input frame across all channels
    /// (`nSamplesToRead = frameLength * nChannels`, `aacenc_lib.cpp:812`).
    pub fn input_frame_samples(self) -> usize {
        self.frame_length * self.channels as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_target_derivations() {
        // Default is VBR-6 (Ferrite): same bitrate/qual as VBR-5, 20 kHz bandwidth.
        let cfg = EncoderConfig::stereo_48k_adts();
        assert_eq!(cfg.vbr_mode(), VbrMode::Vbr6);
        assert_eq!(cfg.sample_rate(), 48000);
        assert_eq!(cfg.channels(), 2);
        assert_eq!(cfg.channel_mode(), ChannelMode::Stereo);
        assert_eq!(cfg.nominal_bitrate(), 192_000);
        assert_eq!(cfg.vbr_qual_factor(), 0.070);
        assert_eq!(cfg.effective_bandwidth_hz(), 20_000);
        assert_eq!(cfg.configured_bandwidth_hz(), 20_000);
        assert_eq!(cfg.encoder_delay(), 1600);
        assert_eq!(cfg.input_frame_samples(), 2048);
        assert_eq!(cfg.transport(), TransportType::Adts);
        // Explicit VBR-5 baseline is unchanged.
        let vbr5 = EncoderConfig::stereo_48k_adts().with_vbr_mode(VbrMode::Vbr5);
        assert_eq!(vbr5.nominal_bitrate(), 192_000);
        assert_eq!(vbr5.vbr_qual_factor(), 0.070);
        assert_eq!(vbr5.effective_bandwidth_hz(), 19293);
        // `new` also defaults to VBR-6.
        let fresh = EncoderConfig::new(48000, 2, 1024, TransportType::Adts).unwrap();
        assert_eq!(fresh.vbr_mode(), VbrMode::Vbr6);
        assert_eq!(fresh.effective_bandwidth_hz(), 20_000);
    }

    #[test]
    fn nominal_bitrate_uses_effective_channels() {
        let mono = EncoderConfig::new(44100, 1, 1024, TransportType::Raw).unwrap();
        assert_eq!(mono.nominal_bitrate(), 112_000);
        // 5.1: LFE excluded from the effective count (5 * 96000).
        let five_one = EncoderConfig::new(48000, 6, 1024, TransportType::Adts).unwrap();
        assert_eq!(five_one.channel_mode(), ChannelMode::SixChannels51);
        assert_eq!(five_one.nominal_bitrate(), 480_000);
        // 6.1: 6 effective channels.
        let six_one = EncoderConfig::new(48000, 7, 1024, TransportType::Adts).unwrap();
        assert_eq!(six_one.nominal_bitrate(), 576_000);
        // VBR-1 stereo total is 2 × 20 000 = 40 000; mono total is 32 000.
        let vbr1_stereo =
            EncoderConfig::new_with_mode(48000, 2, 1024, TransportType::Adts, VbrMode::Vbr1)
                .unwrap();
        assert_eq!(vbr1_stereo.channel_bitrate(), 20_000);
        assert_eq!(vbr1_stereo.nominal_bitrate(), 40_000);
        let vbr1_mono =
            EncoderConfig::new_with_mode(48000, 1, 1024, TransportType::Adts, VbrMode::Vbr1)
                .unwrap();
        assert_eq!(vbr1_mono.channel_bitrate(), 32_000);
        assert_eq!(vbr1_mono.nominal_bitrate(), 32_000);
    }

    #[test]
    fn rejects_out_of_plane_parameters() {
        assert_eq!(
            EncoderConfig::new(12345, 2, 1024, TransportType::Adts),
            Err(ConfigError::UnsupportedSampleRate(12345))
        );
        // 7350 Hz is a valid ADTS index but not an encoder rate.
        assert_eq!(
            EncoderConfig::new(7350, 2, 1024, TransportType::Adts),
            Err(ConfigError::UnsupportedSampleRate(7350))
        );
        assert_eq!(
            EncoderConfig::new(48000, 0, 1024, TransportType::Adts),
            Err(ConfigError::UnsupportedChannelCount(0))
        );
        assert_eq!(
            EncoderConfig::new(48000, 9, 1024, TransportType::Adts),
            Err(ConfigError::UnsupportedChannelCount(9))
        );
        // 960 passes AdjustEncSettings but Initialize rejects it for LC.
        assert_eq!(
            EncoderConfig::new(48000, 2, 960, TransportType::Adts),
            Err(ConfigError::UnsupportedFrameLength(960))
        );
        assert_eq!(
            EncoderConfig::new(48000, 2, 512, TransportType::Adts),
            Err(ConfigError::UnsupportedFrameLength(512))
        );
    }

    #[test]
    fn accepts_full_sample_rate_whitelist() {
        for rate in SUPPORTED_SAMPLE_RATES {
            let cfg = EncoderConfig::new(rate, 2, FRAME_LENGTH, TransportType::Adts).unwrap();
            assert_eq!(cfg.sample_rate(), rate);
        }
    }

    #[test]
    fn error_display_is_informative() {
        assert_eq!(
            ConfigError::UnsupportedSampleRate(11).to_string(),
            "unsupported sample rate: 11"
        );
        assert_eq!(
            ConfigError::UnsupportedChannelCount(9).to_string(),
            "unsupported channel count: 9"
        );
        assert_eq!(
            ConfigError::UnsupportedFrameLength(960).to_string(),
            "unsupported frame length: 960"
        );
    }

    #[test]
    fn audio_specific_config_matches_m75_cases() {
        let stereo_48k = EncoderConfig::new(48000, 2, 1024, TransportType::Adts).unwrap();
        assert_eq!(stereo_48k.audio_specific_config(), Ok([0x11, 0x90]));

        let mono_441k = EncoderConfig::new(44100, 1, 1024, TransportType::Adts).unwrap();
        assert_eq!(mono_441k.audio_specific_config(), Ok([0x12, 0x08]));

        let mono_48k = EncoderConfig::new(48000, 1, 1024, TransportType::Adts).unwrap();
        assert_eq!(mono_48k.audio_specific_config(), Ok([0x11, 0x88]));

        let stereo_441k = EncoderConfig::new(44100, 2, 1024, TransportType::Adts).unwrap();
        assert_eq!(stereo_441k.audio_specific_config(), Ok([0x12, 0x10]));
    }

    #[test]
    fn audio_specific_config_covers_rate_table() {
        // (rate, expected 2-byte ASC for mono); sfi 0..=11, channel config 1.
        let expected = [
            (96000, [0x10, 0x08]),
            (88200, [0x10, 0x88]),
            (64000, [0x11, 0x08]),
            (48000, [0x11, 0x88]),
            (44100, [0x12, 0x08]),
            (32000, [0x12, 0x88]),
            (24000, [0x13, 0x08]),
            (22050, [0x13, 0x88]),
            (16000, [0x14, 0x08]),
            (12000, [0x14, 0x88]),
            (11025, [0x15, 0x08]),
            (8000, [0x15, 0x88]),
        ];
        for (rate, asc) in expected {
            let cfg = EncoderConfig::new(rate, 1, 1024, TransportType::Adts).unwrap();
            assert_eq!(cfg.audio_specific_config(), Ok(asc), "{rate} Hz");
        }
    }

    #[test]
    fn audio_specific_config_covers_channel_configs() {
        for channels in 1..=8u32 {
            let cfg = EncoderConfig::new(48000, channels, 1024, TransportType::Adts).unwrap();
            let asc = cfg.audio_specific_config().unwrap();
            assert_eq!(asc[0], 0x11, "{channels} channels: AOT/SFI");
            assert_eq!(
                asc[1] & 0x78,
                ((cfg.channel_mode().channel_config() as u8) << 3) & 0x78,
                "{channels} channels: channel configuration"
            );
        }
    }

    #[test]
    fn with_transport_switches_and_preserves_the_rest() {
        let base = EncoderConfig::stereo_48k_adts();
        assert_eq!(base.transport(), TransportType::Adts);
        let raw = base.with_transport(TransportType::Raw);
        assert_eq!(raw.transport(), TransportType::Raw);
        // Every field the builder does not name is preserved.
        assert_eq!(raw.sample_rate(), base.sample_rate());
        assert_eq!(raw.channels(), base.channels());
        assert_eq!(raw.frame_length(), base.frame_length());
        assert_eq!(raw.vbr_mode(), base.vbr_mode());
        assert_eq!(raw.bitrate_mode(), base.bitrate_mode());
        assert_eq!(raw.psy_engine(), base.psy_engine());
        assert_eq!(raw.nominal_bitrate(), base.nominal_bitrate());
        // The AudioSpecificConfig is transport-independent.
        assert_eq!(raw.audio_specific_config(), base.audio_specific_config());
        // Round trip restores the original configuration exactly, and the
        // builder agrees with the constructor-selected Raw configuration.
        assert_eq!(raw.with_transport(TransportType::Adts), base);
        assert_eq!(
            EncoderConfig::new(48000, 2, 1024, TransportType::Raw).unwrap(),
            base.with_transport(TransportType::Raw)
        );
    }

    #[test]
    fn vbr_profiles_match_upstream_table() {
        // (mode, mono total, stereo per-ch, stereo total, bandwidth, qual, origin)
        let cases = [
            (
                VbrMode::Vbr1,
                32_000,
                20_000,
                40_000,
                13_000,
                0.150,
                VbrOrigin::UpstreamFdk,
            ),
            (
                VbrMode::Vbr2,
                40_000,
                32_000,
                64_000,
                13_000,
                0.162,
                VbrOrigin::UpstreamFdk,
            ),
            (
                VbrMode::Vbr3,
                56_000,
                48_000,
                96_000,
                15_750,
                0.176,
                VbrOrigin::UpstreamFdk,
            ),
            (
                VbrMode::Vbr4,
                72_000,
                64_000,
                128_000,
                16_500,
                0.120,
                VbrOrigin::UpstreamFdk,
            ),
            (
                VbrMode::Vbr5,
                112_000,
                96_000,
                192_000,
                19_293,
                0.070,
                VbrOrigin::UpstreamFdk,
            ),
            (
                VbrMode::Vbr6,
                112_000,
                96_000,
                192_000,
                20_000,
                0.070,
                VbrOrigin::FerriteExtension,
            ),
            (
                VbrMode::Vbr7,
                112_000,
                96_000,
                192_000,
                20_000,
                0.035,
                VbrOrigin::FerriteExtension,
            ),
        ];
        for (mode, mono, per_ch, stereo_total, bw, qual, origin) in cases {
            let p = mode.profile();
            assert_eq!(p.mode(), mode, "{mode}");
            assert_eq!(p.name(), format!("VBR-{}", mode.number()).as_str());
            assert_eq!(p.origin(), origin, "{mode}");
            assert_eq!(p.mono_bitrate(), mono, "{mode}");
            assert_eq!(p.stereo_per_channel_bitrate(), per_ch, "{mode}");
            assert_eq!(p.stereo_total_bitrate(), stereo_total, "{mode}");
            assert_eq!(
                p.stereo_total_bitrate(),
                per_ch * 2,
                "{mode} total = 2x per-ch"
            );
            assert_eq!(p.bandwidth_hz(), bw, "{mode}");
            assert!((p.qual_factor() - qual).abs() < 1e-6, "{mode} qual");
            assert_eq!(p.channel_bitrate(true), mono, "{mode} mono per-ch");
            assert_eq!(p.channel_bitrate(false), per_ch, "{mode} stereo per-ch");
            assert_eq!(mode.number(), p.mode() as u32);
        }
    }

    #[test]
    fn vbr6_inherits_vbr5_except_bandwidth() {
        let vbr5 = VbrMode::Vbr5.profile();
        let vbr6 = VbrMode::Vbr6.profile();
        assert_eq!(vbr6.mono_bitrate(), vbr5.mono_bitrate());
        assert_eq!(
            vbr6.stereo_per_channel_bitrate(),
            vbr5.stereo_per_channel_bitrate()
        );
        assert_eq!(vbr6.stereo_total_bitrate(), vbr5.stereo_total_bitrate());
        assert_eq!(vbr6.qual_factor(), vbr5.qual_factor());
        assert_eq!(vbr6.qual_q31(), vbr5.qual_q31());
        assert_eq!(vbr6.origin(), VbrOrigin::FerriteExtension);
        assert_eq!(vbr5.origin(), VbrOrigin::UpstreamFdk);
        assert_eq!(vbr5.bandwidth_hz(), 19_293);
        assert_eq!(vbr6.bandwidth_hz(), 20_000);
        assert_ne!(vbr6.bandwidth_hz(), vbr5.bandwidth_hz());
    }

    #[test]
    fn vbr7_inherits_vbr6_except_qual_factor() {
        let vbr6 = VbrMode::Vbr6.profile();
        let vbr7 = VbrMode::Vbr7.profile();
        assert_eq!(VbrMode::Vbr7.number(), 7);
        assert_eq!(vbr7.name(), "VBR-7");
        assert_eq!(vbr7.mono_bitrate(), vbr6.mono_bitrate());
        assert_eq!(
            vbr7.stereo_per_channel_bitrate(),
            vbr6.stereo_per_channel_bitrate()
        );
        assert_eq!(vbr7.stereo_total_bitrate(), vbr6.stereo_total_bitrate());
        assert_eq!(vbr7.bandwidth_hz(), vbr6.bandwidth_hz());
        assert_eq!(vbr7.qual_factor(), 0.035);
        assert_eq!(vbr7.qual_q31(), 0x047ae148);
        assert_eq!(vbr7.origin(), VbrOrigin::FerriteExtension);
        // Both engines resolve the tuned factor (FPE via the table
        // fallthrough in `fpe_qual_*`, Q31 via `qual_q31`).
        let fpe = EncoderConfig::new_with_mode(
            48000,
            2,
            FRAME_LENGTH,
            TransportType::Adts,
            VbrMode::Vbr7,
        )
        .unwrap();
        assert_eq!(fpe.vbr_mode(), VbrMode::Vbr7);
        assert_eq!(fpe.nominal_bitrate(), 192_000);
        assert_eq!(fpe.vbr_qual_factor(), 0.035);
        assert_eq!(fpe.vbr_qual_q31(), 0x047ae148);
        assert_eq!(fpe.effective_bandwidth_hz(), 20_000);
        let q31 = fpe.with_psy_engine(PsyEngineKind::Q31);
        assert_eq!(q31.vbr_qual_factor(), 0.035);
        assert_eq!(q31.vbr_qual_q31(), 0x047ae148);
        // Opt-in only: the validated default is still VBR-6.
        assert_eq!(EncoderConfig::stereo_48k_adts().vbr_mode(), VbrMode::Vbr6);
    }

    #[test]
    fn fpe_vbr14_tuning_ladders_are_monotonic_and_fpe_only() {
        // Ferrite VBR 1–4 FPE tuning (`docs/benchmarks/vbr14-tuning.md`):
        // bandwidth strictly increasing, quality factor strictly decreasing
        // (coarser at low profiles), joining the untouched VBR-5/6 values.
        let bw: Vec<u32> = VbrMode::ALL.iter().map(|m| m.profile().fpe_bandwidth_hz()).collect();
        assert_eq!(bw, vec![18_250, 18_500, 18_750, 19_000, 19_293, 20_000]);
        let qual: Vec<f32> = VbrMode::ALL.iter().map(|m| m.profile().fpe_qual_factor()).collect();
        assert_eq!(qual, vec![0.250, 0.225, 0.200, 0.170, 0.070, 0.070]);
        let qual_q31: Vec<i32> = VbrMode::ALL.iter().map(|m| m.profile().fpe_qual_q31()).collect();
        assert_eq!(
            qual_q31,
            vec![
                0x2000_0000,
                0x1ccc_ccc0,
                0x1999_99a0,
                0x15c2_8f60,
                0x08f5_c290,
                0x08f5_c290
            ]
        );
        // The Q31/profile table is untouched: upstream values verbatim.
        let upstream_bw: Vec<u32> =
            VbrMode::ALL.iter().map(|m| m.profile().bandwidth_hz()).collect();
        assert_eq!(upstream_bw, vec![13_000, 13_000, 15_750, 16_500, 19_293, 20_000]);
        // FPE tuning must not alias the upstream values at VBR-1..4.
        for mode in [VbrMode::Vbr1, VbrMode::Vbr2, VbrMode::Vbr3, VbrMode::Vbr4] {
            let p = mode.profile();
            assert_ne!(p.fpe_bandwidth_hz(), p.bandwidth_hz(), "{mode}");
            assert_ne!(p.fpe_qual_q31(), p.qual_q31(), "{mode}");
        }
        // VBR-5/6/7 FPE values equal the profile values (byte-identity seam).
        for mode in [VbrMode::Vbr5, VbrMode::Vbr6, VbrMode::Vbr7] {
            let p = mode.profile();
            assert_eq!(p.fpe_bandwidth_hz(), p.bandwidth_hz(), "{mode}");
            assert_eq!(p.fpe_qual_factor(), p.qual_factor(), "{mode}");
            assert_eq!(p.fpe_qual_q31(), p.qual_q31(), "{mode}");
        }
    }

    #[test]
    fn vbr_mode_numbers_and_parsing() {
        assert_eq!(VbrMode::Vbr1.number(), 1);
        assert_eq!(VbrMode::Vbr6.number(), 6);
        assert_eq!(VbrMode::Vbr7.number(), 7);
        assert_eq!(VbrMode::from_number(1), Some(VbrMode::Vbr1));
        assert_eq!(VbrMode::from_number(6), Some(VbrMode::Vbr6));
        assert_eq!(VbrMode::from_number(7), Some(VbrMode::Vbr7));
        assert_eq!(VbrMode::from_number(0), None);
        assert_eq!(VbrMode::from_number(8), None);
        use core::str::FromStr as _;
        assert_eq!(VbrMode::from_str("1").unwrap(), VbrMode::Vbr1);
        assert_eq!(VbrMode::from_str("6").unwrap(), VbrMode::Vbr6);
        assert_eq!(VbrMode::from_str("7").unwrap(), VbrMode::Vbr7);
        assert_eq!(VbrMode::from_str("VBR-5").unwrap(), VbrMode::Vbr5);
        assert_eq!(VbrMode::from_str("VBR-7").unwrap(), VbrMode::Vbr7);
        assert_eq!(VbrMode::from_str("vbr2").unwrap(), VbrMode::Vbr2);
        assert!(VbrMode::from_str("0").is_err());
        assert!(VbrMode::from_str("8").is_err());
        assert!(VbrMode::from_str("vbr").is_err());
        assert_eq!(VbrMode::Vbr6.to_string(), "VBR-6");
        assert_eq!(VbrMode::Vbr7.to_string(), "VBR-7");
        assert_eq!(VbrOrigin::UpstreamFdk.to_string(), "FDK");
        assert_eq!(VbrOrigin::FerriteExtension.to_string(), "Ferrite");
    }

    #[test]
    fn effective_bandwidth_respects_sample_rate() {
        // At 44.1/48 kHz the Nyquist clamp is inactive for all profiles.
        // The default engine is FPE, whose VBR-1..4 bandwidth is the tuned
        // ladder; Q31 (and VBR-5/6 on either engine) use the profile value.
        for mode in VbrMode::ALL {
            for rate in [44100, 48000] {
                let cfg =
                    EncoderConfig::new_with_mode(rate, 2, FRAME_LENGTH, TransportType::Adts, mode)
                        .unwrap();
                assert_eq!(cfg.psy_engine(), PsyEngineKind::Fpe, "{mode} at {rate}");
                assert_eq!(
                    cfg.effective_bandwidth_hz(),
                    mode.profile().fpe_bandwidth_hz(),
                    "FPE {mode} at {rate}"
                );
                let q31 = cfg.with_psy_engine(PsyEngineKind::Q31);
                assert_eq!(
                    q31.effective_bandwidth_hz(),
                    mode.profile().bandwidth_hz(),
                    "Q31 {mode} at {rate}"
                );
            }
        }
        // At low rates the Nyquist limit binds (e.g. 8 kHz -> 4 kHz cap).
        let low =
            EncoderConfig::new_with_mode(8000, 2, FRAME_LENGTH, TransportType::Adts, VbrMode::Vbr6)
                .unwrap();
        assert_eq!(low.effective_bandwidth_hz(), 4000);
        let low5 =
            EncoderConfig::new_with_mode(8000, 2, FRAME_LENGTH, TransportType::Adts, VbrMode::Vbr5)
                .unwrap();
        assert_eq!(low5.effective_bandwidth_hz(), 4000);
    }

    #[test]
    fn explicit_profile_selection_and_defaults() {
        for mode in VbrMode::ALL {
            let cfg =
                EncoderConfig::new_with_mode(48000, 2, FRAME_LENGTH, TransportType::Adts, mode)
                    .unwrap();
            assert_eq!(cfg.vbr_mode(), mode);
            assert_eq!(cfg.profile().mode(), mode);
            // Default engine is FPE: active qual is the tuned ladder at
            // VBR-1..4 and the upstream value at VBR-5/6. The Q31 engine
            // always resolves to the upstream profile value.
            assert_eq!(cfg.vbr_qual_factor(), mode.profile().fpe_qual_factor());
            assert_eq!(cfg.vbr_qual_q31(), mode.profile().fpe_qual_q31());
            let q31 = cfg.with_psy_engine(PsyEngineKind::Q31);
            assert_eq!(q31.vbr_qual_factor(), mode.profile().qual_factor());
            assert_eq!(q31.vbr_qual_q31(), mode.profile().qual_q31());
            assert_eq!(
                cfg.channel_bitrate(),
                mode.profile().stereo_per_channel_bitrate()
            );
            // Mono uses the mono entry.
            let mono =
                EncoderConfig::new_with_mode(48000, 1, FRAME_LENGTH, TransportType::Adts, mode)
                    .unwrap();
            assert_eq!(mono.channel_bitrate(), mode.profile().mono_bitrate());
            assert_eq!(mono.nominal_bitrate(), mode.profile().mono_bitrate());
        }
    }

    #[test]
    fn psy_engine_defaults_to_fpe_in_every_constructor() {
        // OD-12 promotion (2 December 2026): FPE is the production default in
        // every constructor; Q31 stays explicitly selectable.
        assert_eq!(PsyEngineKind::default(), PsyEngineKind::Fpe);
        let new = EncoderConfig::new(48000, 2, FRAME_LENGTH, TransportType::Adts).unwrap();
        assert_eq!(new.psy_engine(), PsyEngineKind::Fpe);
        for mode in VbrMode::ALL {
            let cfg =
                EncoderConfig::new_with_mode(48000, 2, FRAME_LENGTH, TransportType::Adts, mode)
                    .unwrap();
            assert_eq!(cfg.psy_engine(), PsyEngineKind::Fpe, "{mode}");
        }
        assert_eq!(
            EncoderConfig::stereo_48k_adts().psy_engine(),
            PsyEngineKind::Fpe
        );
    }

    #[test]
    fn explicit_q31_selection_still_resolves_in_every_constructor() {
        // Both lanes remain explicitly selectable after the OD-12 promotion.
        assert_eq!(PsyEngineKind::default(), PsyEngineKind::Fpe);
        let q31 = EncoderConfig::new(48000, 2, FRAME_LENGTH, TransportType::Adts)
            .unwrap()
            .with_psy_engine(PsyEngineKind::Q31);
        assert_eq!(q31.psy_engine(), PsyEngineKind::Q31);
        for mode in VbrMode::ALL {
            let cfg =
                EncoderConfig::new_with_mode(48000, 2, FRAME_LENGTH, TransportType::Adts, mode)
                    .unwrap()
                    .with_psy_engine(PsyEngineKind::Q31);
            assert_eq!(cfg.psy_engine(), PsyEngineKind::Q31, "{mode}");
        }
        assert_eq!(
            EncoderConfig::stereo_48k_adts()
                .with_psy_engine(PsyEngineKind::Q31)
                .psy_engine(),
            PsyEngineKind::Q31
        );
    }

    #[test]
    fn with_psy_engine_builder_selects_fpe_and_preserves_other_fields() {
        // Base is the Q31 reference lane selected explicitly, so the builder's
        // FPE switch is observable now that FPE is the production default.
        let base = EncoderConfig::stereo_48k_adts()
            .with_vbr_mode(VbrMode::Vbr5)
            .with_psy_engine(PsyEngineKind::Q31);
        let fpe = base.with_psy_engine(PsyEngineKind::Fpe);
        assert_eq!(fpe.psy_engine(), PsyEngineKind::Fpe);
        // Every other field is preserved (additive builder).
        assert_eq!(fpe.sample_rate(), base.sample_rate());
        assert_eq!(fpe.channels(), base.channels());
        assert_eq!(fpe.frame_length(), base.frame_length());
        assert_eq!(fpe.transport(), base.transport());
        assert_eq!(fpe.vbr_mode(), base.vbr_mode());
        assert_eq!(fpe.nominal_bitrate(), base.nominal_bitrate());
        assert_eq!(fpe.effective_bandwidth_hz(), base.effective_bandwidth_hz());
        // The base copy is untouched (Copy builder semantics).
        assert_eq!(base.psy_engine(), PsyEngineKind::Q31);
        // Selecting Q31 explicitly round-trips to the base config.
        assert_eq!(fpe.with_psy_engine(PsyEngineKind::Q31), base);
    }

    #[test]
    fn cbr_constructors_and_accessors() {
        let cfg =
            EncoderConfig::new_cbr(48000, 2, FRAME_LENGTH, TransportType::Adts, 128_000).unwrap();
        assert_eq!(cfg.bitrate_mode(), BitrateMode::Cbr(128_000));
        assert!(cfg.bitrate_mode().is_cbr());
        assert!(!cfg.bitrate_mode().is_vbr());
        assert_eq!(cfg.target_bitrate_bps(), Some(128_000));
        assert_eq!(cfg.bitrate_mode().vbr_mode(), None);
        assert_eq!(cfg.nominal_bitrate(), 128_000);
        assert_eq!(cfg.channel_bitrate(), 64_000);
        assert_eq!(cfg.psy_engine(), PsyEngineKind::Fpe);
        // The shared mode constructor agrees with the CBR shortcut.
        let via_mode = EncoderConfig::new_with_bitrate_mode(
            48000,
            2,
            FRAME_LENGTH,
            TransportType::Adts,
            BitrateMode::Cbr(128_000),
        )
        .unwrap();
        assert_eq!(cfg, via_mode);
        // VBR accessors report the unmapped/vbr-of-mode side truthfully.
        let vbr = EncoderConfig::new_with_mode(
            48000,
            2,
            FRAME_LENGTH,
            TransportType::Adts,
            VbrMode::Vbr6,
        )
        .unwrap();
        assert_eq!(vbr.bitrate_mode(), BitrateMode::Vbr(VbrMode::Vbr6));
        assert_eq!(vbr.target_bitrate_bps(), None);
        assert_eq!(vbr.bitrate_mode().vbr_mode(), Some(VbrMode::Vbr6));
        assert_eq!(BitrateMode::Cbr(128_000).to_string(), "CBR 128000 bit/s");
        assert_eq!(BitrateMode::Vbr(VbrMode::Vbr6).to_string(), "VBR-6");
    }

    #[test]
    fn cbr_bitrate_bounds_are_channel_aware_and_descriptive() {
        // Mono: 16_000..=256_000. Stereo: 32_000..=320_000.
        for (channels, below, min_ok, max_ok, above) in [
            (1u32, 15_999u32, 16_000u32, 256_000u32, 256_001u32),
            (2u32, 31_999u32, 32_000u32, 320_000u32, 320_001u32),
        ] {
            for bps in [min_ok, max_ok] {
                let cfg =
                    EncoderConfig::new_cbr(48000, channels, FRAME_LENGTH, TransportType::Adts, bps)
                        .unwrap();
                assert_eq!(cfg.nominal_bitrate(), bps, "{channels}ch {bps}");
            }
            for bps in [below, above] {
                let err =
                    EncoderConfig::new_cbr(48000, channels, FRAME_LENGTH, TransportType::Adts, bps)
                        .unwrap_err();
                match err {
                    ConfigError::UnsupportedBitrate {
                        bitrate_bps,
                        channels: err_channels,
                        min_bps,
                        max_bps,
                    } => {
                        assert_eq!(bitrate_bps, bps);
                        assert_eq!(err_channels, channels);
                        assert_eq!(min_bps, min_ok);
                        assert_eq!(max_bps, max_ok);
                    }
                    other => panic!("unexpected error for {bps}: {other:?}"),
                }
                let text = err.to_string();
                assert!(text.contains(&bps.to_string()), "{text}");
                assert!(text.contains(&min_ok.to_string()), "{text}");
                assert!(text.contains(&max_ok.to_string()), "{text}");
            }
        }
        // Zero is rejected like any other below-range value.
        assert!(EncoderConfig::new_cbr(48000, 1, FRAME_LENGTH, TransportType::Adts, 0).is_err());
        // Validation order: sample rate and channels are reported before
        // the bitrate range, exactly as the VBR constructors order them.
        assert_eq!(
            EncoderConfig::new_cbr(12345, 2, FRAME_LENGTH, TransportType::Adts, 1),
            Err(ConfigError::UnsupportedSampleRate(12345))
        );
        assert_eq!(
            EncoderConfig::new_cbr(48000, 0, FRAME_LENGTH, TransportType::Adts, 1),
            Err(ConfigError::UnsupportedChannelCount(0))
        );
    }

    #[test]
    fn cbr_maps_to_nearest_psychoacoustic_profile() {
        // Constructed configs default to FPE, so targets at/above
        // 96 kbit/s per effective channel resolve to VBR-7 (see
        // `cbr_mapping_resolves_vbr7_only_for_fpe_high_targets`); below
        // the threshold the nearest-profile mapping over ALL applies.
        // Stereo nominal totals: 40/64/96/128/192/192 kbit/s.
        let stereo = [
            (64_000, VbrMode::Vbr2),
            (96_000, VbrMode::Vbr3),
            (128_000, VbrMode::Vbr4),
            (192_000, VbrMode::Vbr7), // 96 kbit/s/ch: FPE rule (was VBR-6 tie-break)
            (256_000, VbrMode::Vbr7),
            (32_000, VbrMode::Vbr1),
        ];
        for (bps, want) in stereo {
            let cfg =
                EncoderConfig::new_cbr(48000, 2, FRAME_LENGTH, TransportType::Adts, bps).unwrap();
            assert_eq!(cfg.vbr_mode(), want, "stereo {bps}");
            assert_eq!(cfg.bitrate_mode(), BitrateMode::Cbr(bps));
        }
        // Mono nominal totals: 32/40/56/72/112/112 kbit/s.
        let mono = [
            (64_000, VbrMode::Vbr4),
            (96_000, VbrMode::Vbr7), // 96 kbit/s/ch: FPE rule
            (128_000, VbrMode::Vbr7),
            (256_000, VbrMode::Vbr7),
        ];
        for (bps, want) in mono {
            let cfg =
                EncoderConfig::new_cbr(44100, 1, FRAME_LENGTH, TransportType::Adts, bps).unwrap();
            assert_eq!(cfg.vbr_mode(), want, "mono {bps}");
        }
    }

    #[test]
    fn cbr_mapping_resolves_vbr7_only_for_fpe_high_targets() {
        // `VbrMode::ALL` still stops at VBR-6 (the public `[VbrMode; 6]`
        // type is unchanged); VBR-7 is reached in CBR mode only through
        // the FPE rule in `psy_profile` (>= 96 kbit/s per effective
        // channel). Q31 and below-threshold mappings are unchanged.
        assert_eq!(VbrMode::ALL.len(), 6);
        assert!(!VbrMode::ALL.contains(&VbrMode::Vbr7));
        // FPE: at/above threshold -> VBR-7; below -> nearest as before.
        assert_eq!(
            BitrateMode::Cbr(192_000).psy_profile(2, PsyEngineKind::Fpe),
            VbrMode::Vbr7
        );
        assert_eq!(
            BitrateMode::Cbr(256_000).psy_profile(2, PsyEngineKind::Fpe),
            VbrMode::Vbr7
        );
        assert_eq!(
            BitrateMode::Cbr(128_000).psy_profile(2, PsyEngineKind::Fpe),
            VbrMode::Vbr4
        );
        assert_eq!(
            BitrateMode::Cbr(128_000).psy_profile(1, PsyEngineKind::Fpe),
            VbrMode::Vbr7
        );
        // Q31: nearest-profile mapping over ALL, unchanged.
        assert_eq!(
            BitrateMode::Cbr(192_000).psy_profile(2, PsyEngineKind::Q31),
            VbrMode::Vbr6
        );
        assert_eq!(
            BitrateMode::Cbr(256_000).psy_profile(2, PsyEngineKind::Q31),
            VbrMode::Vbr6
        );
        assert_eq!(
            BitrateMode::Cbr(128_000).psy_profile(1, PsyEngineKind::Q31),
            VbrMode::Vbr6
        );
        // Explicit VBR-7 selection resolves to itself on both engines.
        assert_eq!(
            BitrateMode::Vbr(VbrMode::Vbr7).psy_profile(2, PsyEngineKind::Fpe),
            VbrMode::Vbr7
        );
        assert_eq!(
            BitrateMode::Vbr(VbrMode::Vbr7).psy_profile(2, PsyEngineKind::Q31),
            VbrMode::Vbr7
        );
        // Config-level: construction defaults to FPE (192 kbit/s stereo
        // -> VBR-7), and switching engine re-resolves the mapping.
        let cfg =
            EncoderConfig::new_cbr(48000, 2, FRAME_LENGTH, TransportType::Adts, 192_000).unwrap();
        assert_eq!(cfg.vbr_mode(), VbrMode::Vbr7);
        assert_eq!(
            cfg.with_psy_engine(PsyEngineKind::Q31).vbr_mode(),
            VbrMode::Vbr6
        );
        assert_eq!(
            cfg.with_psy_engine(PsyEngineKind::Q31)
                .with_psy_engine(PsyEngineKind::Fpe)
                .vbr_mode(),
            VbrMode::Vbr7
        );
    }

    #[test]
    fn bitrate_mode_builders_switch_and_validate() {
        let vbr = EncoderConfig::stereo_48k_adts();
        let cbr = vbr.with_cbr_bitrate(96_000).unwrap();
        assert_eq!(cbr.bitrate_mode(), BitrateMode::Cbr(96_000));
        assert_eq!(cbr.nominal_bitrate(), 96_000);
        // Other fields ride along untouched.
        assert_eq!(cbr.sample_rate(), vbr.sample_rate());
        assert_eq!(cbr.psy_engine(), vbr.psy_engine());
        // with_vbr_mode switches back to authoritative VBR.
        let back = cbr.with_vbr_mode(VbrMode::Vbr3);
        assert_eq!(back.bitrate_mode(), BitrateMode::Vbr(VbrMode::Vbr3));
        assert_eq!(
            back,
            EncoderConfig::stereo_48k_adts().with_vbr_mode(VbrMode::Vbr3)
        );
        // with_bitrate_mode round-trips both directions.
        let via = vbr
            .with_bitrate_mode(BitrateMode::Vbr(VbrMode::Vbr2))
            .unwrap();
        assert_eq!(via.vbr_mode(), VbrMode::Vbr2);
        // Out-of-range CBR through the builder is an error, and the
        // (Copy) original remains valid and unchanged.
        assert!(matches!(
            vbr.with_cbr_bitrate(8_000),
            Err(ConfigError::UnsupportedBitrate { .. })
        ));
        assert_eq!(vbr.bitrate_mode(), BitrateMode::Vbr(VbrMode::Vbr6));
    }
}

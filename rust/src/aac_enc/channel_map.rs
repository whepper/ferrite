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
//! Channel modes, channel counts, and ADTS channel configurations.
//!
//! Ports the mode table from `cpp/libAACenc/src/channel_map.cpp:139-155`
//! (`channelModeConfig`) with `CHANNEL_MODE` discriminants from
//! `cpp/libSYS/include/FDK_audio.h:232-252`, and the channel-configuration
//! mapping from `cpp/libMpegTPEnc/src/tpenc_asc.cpp:289-333`
//! (`getChannelConfig`).

/// Channel mode. Discriminants match `CHANNEL_MODE` in `FDK_audio.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
#[non_exhaustive]
pub enum ChannelMode {
    /// `MODE_INVALID`.
    Invalid = -1,
    /// `MODE_UNKNOWN`.
    Unknown = 0,
    /// `MODE_1`: center (SCE).
    Mono = 1,
    /// `MODE_2`: left + right (CPE).
    Stereo = 2,
    /// `MODE_1_2`: center, left + right (SCE, CPE).
    ThreeChannels = 3,
    /// `MODE_1_2_1`: + rear (SCE, CPE, SCE).
    FourChannels = 4,
    /// `MODE_1_2_2`: + left/right surround (SCE, CPE, CPE).
    FiveChannels = 5,
    /// `MODE_1_2_2_1`: 5.1 (SCE, CPE, CPE, LFE).
    SixChannels51 = 6,
    /// `MODE_1_2_2_2_1`: 7.1 (SCE, CPE, CPE, CPE, LFE).
    EightChannels71 = 7,
    /// `MODE_6_1`: 6.1 (SCE, CPE, CPE, SCE, LFE).
    SevenChannels61 = 11,
    /// `MODE_7_1_BACK`: 7.1 rear (SCE, CPE, CPE, CPE, LFE).
    EightChannels71Back = 12,
    /// `MODE_7_1_TOP_FRONT`: 7.1 top-front (SCE, CPE, CPE, LFE, CPE).
    EightChannels71TopFront = 14,
}

/// Static description of a channel mode: total channels, bit-reservoir
/// effective channels (LFE excluded), and bitstream element count.
/// Rows mirror `channelModeConfig` (`channel_map.cpp:139-155`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelModeInfo {
    mode: ChannelMode,
    channels: u32,
    effective_channels: u32,
    elements: u32,
}

/// AAC bitstream element kind (`MP4_ELEMENT_ID`, `FDK_audio.h:423-431`).
///
/// The discriminants equal the raw element IDs written to the bitstream
/// (`ID_SCE = 0`, `ID_CPE = 1`, `ID_LFE = 3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ElementKind {
    /// Single-channel element (`ID_SCE`).
    Sce = 0,
    /// Channel-pair element (`ID_CPE`).
    Cpe = 1,
    /// Low-frequency effects element (`ID_LFE`; shares SCE syntax).
    Lfe = 3,
}

impl ElementKind {
    /// Raw 3-bit element ID (`ID_SCE`/`ID_CPE`/`ID_LFE`).
    pub fn id(self) -> u32 {
        self as u32
    }

    /// `true` for [`ElementKind::Lfe`].
    pub fn is_lfe(self) -> bool {
        matches!(self, ElementKind::Lfe)
    }
}

/// One bitstream element in frame write order.
///
/// `channels` holds the global coder-channel indices belonging to this
/// element (numbered `0..nChannels` in element write order, matching the
/// `counter` in `FDKaacEnc_initElement`, `channel_map.cpp:186-221`). The
/// input WAV channel for each coder channel `c` is given by
/// [`ChannelMode::map_cfg`]`()[c]`.
///
/// `relative_bits_q31` is the upstream FDK Q31 fraction
/// (`ELEMENT_INFO.relativeBits`), used by `InitElementBits` (see spec §4.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ElementDesc {
    /// Element kind / ID.
    pub kind: ElementKind,
    /// Global coder-channel indices in element order.
    pub channels: &'static [usize],
    /// `true` for the LFE element (always matches `kind == Lfe`).
    pub is_lfe: bool,
    /// Per-element relative bit budget, Q31 (`MAXVAL_DBL` = 1.0).
    pub relative_bits_q31: i32,
}

// Exact `FL2FXCONST_DBL(<float literal>f)` values from upstream
// `channel_map.cpp:260-350` (computed with the C macro's float-to-Q31
// rounding). `MAXVAL_DBL` is `0x7FFFFFFF`.
const REL_ONE: i32 = 0x7FFF_FFFF; // MAXVAL_DBL / FL2FXCONST_DBL(1.0f)
const REL_0_40: i32 = 0x3333_3340; // FL2FXCONST_DBL(0.4f)
const REL_0_60: i32 = 0x4CCC_CD00; // FL2FXCONST_DBL(0.6f)
const REL_0_30: i32 = 0x2666_6680; // FL2FXCONST_DBL(0.3f)
const REL_0_26: i32 = 0x2147_AE00; // FL2FXCONST_DBL(0.26f)
const REL_0_37: i32 = 0x2F5C_2900; // FL2FXCONST_DBL(0.37f)
const REL_0_24: i32 = 0x1EB8_51E0; // FL2FXCONST_DBL(0.24f)
const REL_0_35: i32 = 0x2CCC_CCC0; // FL2FXCONST_DBL(0.35f)
const REL_0_06: i32 = 0x07AE_1478; // FL2FXCONST_DBL(0.06f)
const REL_0_20: i32 = 0x1999_99A0; // FL2FXCONST_DBL(0.2f)
const REL_0_275: i32 = 0x2333_3340; // FL2FXCONST_DBL(0.275f)
const REL_0_05: i32 = 0x0666_6668; // FL2FXCONST_DBL(0.05f)
const REL_0_18: i32 = 0x170A_3D80; // FL2FXCONST_DBL(0.18f)
const REL_0_04: i32 = 0x051E_B850; // FL2FXCONST_DBL(0.04f)

const fn el(kind: ElementKind, channels: &'static [usize], relative_bits_q31: i32) -> ElementDesc {
    let is_lfe = match kind {
        ElementKind::Lfe => true,
        _ => false,
    };
    ElementDesc {
        kind,
        channels,
        is_lfe,
        relative_bits_q31,
    }
}

const ELEMENTS_MONO: [ElementDesc; 1] = [el(ElementKind::Sce, &[0], REL_ONE)];
const ELEMENTS_STEREO: [ElementDesc; 1] = [el(ElementKind::Cpe, &[0, 1], REL_ONE)];
const ELEMENTS_THREE: [ElementDesc; 2] = [
    el(ElementKind::Sce, &[0], REL_0_40),
    el(ElementKind::Cpe, &[1, 2], REL_0_60),
];
const ELEMENTS_FOUR: [ElementDesc; 3] = [
    el(ElementKind::Sce, &[0], REL_0_30),
    el(ElementKind::Cpe, &[1, 2], REL_0_40),
    el(ElementKind::Sce, &[3], REL_0_30),
];
const ELEMENTS_FIVE: [ElementDesc; 3] = [
    el(ElementKind::Sce, &[0], REL_0_26),
    el(ElementKind::Cpe, &[1, 2], REL_0_37),
    el(ElementKind::Cpe, &[3, 4], REL_0_37),
];
const ELEMENTS_51: [ElementDesc; 4] = [
    el(ElementKind::Sce, &[0], REL_0_24),
    el(ElementKind::Cpe, &[1, 2], REL_0_35),
    el(ElementKind::Cpe, &[3, 4], REL_0_35),
    el(ElementKind::Lfe, &[5], REL_0_06),
];
const ELEMENTS_61: [ElementDesc; 5] = [
    el(ElementKind::Sce, &[0], REL_0_20),
    el(ElementKind::Cpe, &[1, 2], REL_0_275),
    el(ElementKind::Cpe, &[3, 4], REL_0_275),
    el(ElementKind::Sce, &[5], REL_0_20),
    el(ElementKind::Lfe, &[6], REL_0_05),
];
const ELEMENTS_71: [ElementDesc; 5] = [
    el(ElementKind::Sce, &[0], REL_0_18),
    el(ElementKind::Cpe, &[1, 2], REL_0_26),
    el(ElementKind::Cpe, &[3, 4], REL_0_26),
    el(ElementKind::Cpe, &[5, 6], REL_0_26),
    el(ElementKind::Lfe, &[7], REL_0_04),
];
const ELEMENTS_71_TOP: [ElementDesc; 5] = [
    el(ElementKind::Sce, &[0], REL_0_18),
    el(ElementKind::Cpe, &[1, 2], REL_0_26),
    el(ElementKind::Cpe, &[3, 4], REL_0_26),
    el(ElementKind::Lfe, &[5], REL_0_04),
    el(ElementKind::Cpe, &[6, 7], REL_0_26),
];

impl ChannelModeInfo {
    /// Channel mode of this row.
    pub fn mode(self) -> ChannelMode {
        self.mode
    }

    /// Total input channels (`nChannels`).
    pub fn channels(self) -> u32 {
        self.channels
    }

    /// Effective channels for bitrate math; LFE excluded (`nChannelsEff`).
    pub fn effective_channels(self) -> u32 {
        self.effective_channels
    }

    /// Number of single/channel/LFE elements (`nElements`).
    pub fn elements(self) -> u32 {
        self.elements
    }
}

/// Full mode table in `channelModeConfig` order (`channel_map.cpp:139-155`).
/// The two extra 8-channel rows mirror the `MODE_7_1_REAR_SURROUND` (33) and
/// `MODE_7_1_FRONT_CENTER` (34) aliases, which share counts with the rows
/// below; they are intentionally not separate `ChannelMode` variants yet.
pub const CHANNEL_MODE_TABLE: [ChannelModeInfo; 10] = [
    ChannelModeInfo {
        mode: ChannelMode::Mono,
        channels: 1,
        effective_channels: 1,
        elements: 1,
    },
    ChannelModeInfo {
        mode: ChannelMode::Stereo,
        channels: 2,
        effective_channels: 2,
        elements: 1,
    },
    ChannelModeInfo {
        mode: ChannelMode::ThreeChannels,
        channels: 3,
        effective_channels: 3,
        elements: 2,
    },
    ChannelModeInfo {
        mode: ChannelMode::FourChannels,
        channels: 4,
        effective_channels: 4,
        elements: 3,
    },
    ChannelModeInfo {
        mode: ChannelMode::FiveChannels,
        channels: 5,
        effective_channels: 5,
        elements: 3,
    },
    ChannelModeInfo {
        mode: ChannelMode::SixChannels51,
        channels: 6,
        effective_channels: 5,
        elements: 4,
    },
    ChannelModeInfo {
        mode: ChannelMode::EightChannels71,
        channels: 8,
        effective_channels: 7,
        elements: 5,
    },
    ChannelModeInfo {
        mode: ChannelMode::SevenChannels61,
        channels: 7,
        effective_channels: 6,
        elements: 5,
    },
    ChannelModeInfo {
        mode: ChannelMode::EightChannels71Back,
        channels: 8,
        effective_channels: 7,
        elements: 5,
    },
    ChannelModeInfo {
        mode: ChannelMode::EightChannels71TopFront,
        channels: 8,
        effective_channels: 7,
        elements: 5,
    },
];

impl ChannelMode {
    /// Row for this mode, or `None` for `Invalid`/`Unknown` and the two
    /// unmapped 8-channel aliases (33/34).
    pub fn info(self) -> Option<ChannelModeInfo> {
        CHANNEL_MODE_TABLE
            .iter()
            .find(|row| row.mode == self)
            .copied()
    }

    /// Derive the encoder mode from a channel count: first table row whose
    /// channel count matches, mirroring `FDKaacEnc_DetermineEncoderMode`
    /// (`channel_map.cpp:157-184`) for `MODE_UNKNOWN` input.
    pub fn from_channel_count(channels: u32) -> Option<ChannelMode> {
        CHANNEL_MODE_TABLE
            .iter()
            .find(|row| row.channels == channels)
            .map(|row| row.mode)
    }

    /// Mono/stereo classification for rate tables: only `MODE_1` is mono,
    /// everything else is stereo (`FDKaacEnc_GetMonoStereoMode`,
    /// `channel_map.cpp:619-630`).
    pub fn is_mono(self) -> bool {
        self == ChannelMode::Mono
    }

    /// ADTS/ASC channel configuration (`getChannelConfig`,
    /// `tpenc_asc.cpp:289-333`). Returns 0 for modes without a defined
    /// configuration, exactly like the C++ `default` branch.
    pub fn channel_config(self) -> u32 {
        match self {
            ChannelMode::Mono => 1,
            ChannelMode::Stereo => 2,
            ChannelMode::ThreeChannels => 3,
            ChannelMode::FourChannels => 4,
            ChannelMode::FiveChannels => 5,
            ChannelMode::SixChannels51 => 6,
            ChannelMode::EightChannels71 => 7,
            ChannelMode::SevenChannels61 => 11,
            ChannelMode::EightChannels71Back => 12,
            ChannelMode::EightChannels71TopFront => 14,
            ChannelMode::Invalid | ChannelMode::Unknown => 0,
        }
    }

    /// Ordered frame elements for this mode, matching
    /// `FDKaacEnc_InitChannelMapping` (`channel_map.cpp:260-350`); see spec
    /// §4.1. Element order is also the bitstream write order before the
    /// global fill element and `ID_END`.
    ///
    /// Coder-channel indices in [`ElementDesc::channels`] run `0..channels`
    /// across the flattened list; use [`ChannelMode::map_cfg`] to map a coder
    /// channel to its input WAV channel.
    pub fn elements(self) -> &'static [ElementDesc] {
        match self {
            ChannelMode::Mono => &ELEMENTS_MONO,
            ChannelMode::Stereo => &ELEMENTS_STEREO,
            ChannelMode::ThreeChannels => &ELEMENTS_THREE,
            ChannelMode::FourChannels => &ELEMENTS_FOUR,
            ChannelMode::FiveChannels => &ELEMENTS_FIVE,
            ChannelMode::SixChannels51 => &ELEMENTS_51,
            ChannelMode::SevenChannels61 => &ELEMENTS_61,
            ChannelMode::EightChannels71 | ChannelMode::EightChannels71Back => &ELEMENTS_71,
            ChannelMode::EightChannels71TopFront => &ELEMENTS_71_TOP,
            ChannelMode::Invalid | ChannelMode::Unknown => &[],
        }
    }

    /// Input WAV-order channel map for this mode, ported from the default
    /// `mapCfg*` tables in `syslib_channelMapDescr.cpp:119-156`
    /// (`CHANNEL_MAP_INFO` indices matching [`ChannelMode::channel_config`],
    /// i.e. FDK `AACENC_CHANNELORDER = CH_ORDER_WAV`).
    ///
    /// Entry `[c]` is the **input WAV channel index** read for **coder
    /// channel `c`**, where coder channels run in element write order
    /// ([`ChannelMode::elements`]). Example 5.1 (`mapCfg6 = {2,0,1,4,5,3}`):
    /// coder ch 0 (SCE) = WAV 2 (C), coder ch 1/2 (CPE) = WAV 0/1 (L/R),
    /// coder ch 3/4 (CPE) = WAV 4/5 (LS/RS), coder ch 5 (LFE) = WAV 3.
    ///
    /// Slices are truncated to the channel count actually consumed by the
    /// mode (upstream `mapCfg1`/`mapCfg2` are `{0,1}`; mono consumes only
    /// entry 0).
    pub fn map_cfg(self) -> &'static [usize] {
        match self {
            ChannelMode::Mono => &[0],
            ChannelMode::Stereo => &[0, 1],
            ChannelMode::ThreeChannels => &[2, 0, 1],
            ChannelMode::FourChannels => &[2, 0, 1, 3],
            ChannelMode::FiveChannels => &[2, 0, 1, 3, 4],
            ChannelMode::SixChannels51 => &[2, 0, 1, 4, 5, 3],
            ChannelMode::SevenChannels61 => &[2, 0, 1, 4, 5, 6, 3],
            ChannelMode::EightChannels71 => &[2, 6, 7, 0, 1, 4, 5, 3],
            ChannelMode::EightChannels71Back => &[2, 0, 1, 6, 7, 4, 5, 3],
            ChannelMode::EightChannels71TopFront => &[2, 0, 1, 4, 5, 3, 6, 7],
            ChannelMode::Invalid | ChannelMode::Unknown => &[],
        }
    }

    /// Alias for [`ChannelMode::map_cfg`]: the WAV-input routing table whose
    /// index is the coder channel and value is the WAV input channel.
    pub fn wav_to_coder_map(self) -> &'static [usize] {
        self.map_cfg()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_table_matches_channel_map_cpp() {
        let expected = [
            (ChannelMode::Mono, 1, 1, 1),
            (ChannelMode::Stereo, 2, 2, 1),
            (ChannelMode::ThreeChannels, 3, 3, 2),
            (ChannelMode::FourChannels, 4, 4, 3),
            (ChannelMode::FiveChannels, 5, 5, 3),
            (ChannelMode::SixChannels51, 6, 5, 4),
            (ChannelMode::EightChannels71, 8, 7, 5),
            (ChannelMode::SevenChannels61, 7, 6, 5),
            (ChannelMode::EightChannels71Back, 8, 7, 5),
            (ChannelMode::EightChannels71TopFront, 8, 7, 5),
        ];
        assert_eq!(CHANNEL_MODE_TABLE.len(), expected.len());
        for (row, (mode, ch, eff, el)) in CHANNEL_MODE_TABLE.iter().zip(expected) {
            assert_eq!(row.mode, mode);
            assert_eq!(row.channels, ch);
            assert_eq!(row.effective_channels, eff);
            assert_eq!(row.elements, el);
            assert_eq!(mode.info(), Some(*row));
        }
    }

    #[test]
    fn from_channel_count_picks_first_matching_row() {
        assert_eq!(ChannelMode::from_channel_count(1), Some(ChannelMode::Mono));
        assert_eq!(
            ChannelMode::from_channel_count(2),
            Some(ChannelMode::Stereo)
        );
        assert_eq!(
            ChannelMode::from_channel_count(3),
            Some(ChannelMode::ThreeChannels)
        );
        assert_eq!(
            ChannelMode::from_channel_count(4),
            Some(ChannelMode::FourChannels)
        );
        assert_eq!(
            ChannelMode::from_channel_count(5),
            Some(ChannelMode::FiveChannels)
        );
        assert_eq!(
            ChannelMode::from_channel_count(6),
            Some(ChannelMode::SixChannels51)
        );
        assert_eq!(
            ChannelMode::from_channel_count(7),
            Some(ChannelMode::SevenChannels61)
        );
        // First 8-channel row wins, as in the C++ linear scan.
        assert_eq!(
            ChannelMode::from_channel_count(8),
            Some(ChannelMode::EightChannels71)
        );
        assert_eq!(ChannelMode::from_channel_count(0), None);
        assert_eq!(ChannelMode::from_channel_count(9), None);
    }

    #[test]
    fn channel_config_matches_get_channel_config() {
        let expected = [
            (ChannelMode::Mono, 1),
            (ChannelMode::Stereo, 2),
            (ChannelMode::ThreeChannels, 3),
            (ChannelMode::FourChannels, 4),
            (ChannelMode::FiveChannels, 5),
            (ChannelMode::SixChannels51, 6),
            (ChannelMode::EightChannels71, 7),
            (ChannelMode::SevenChannels61, 11),
            (ChannelMode::EightChannels71Back, 12),
            (ChannelMode::EightChannels71TopFront, 14),
            (ChannelMode::Unknown, 0),
            (ChannelMode::Invalid, 0),
        ];
        for (mode, cfg) in expected {
            assert_eq!(mode.channel_config(), cfg, "{mode:?}");
        }
    }

    #[test]
    fn only_mono_mode_is_mono() {
        assert!(ChannelMode::Mono.is_mono());
        for mode in [
            ChannelMode::Stereo,
            ChannelMode::ThreeChannels,
            ChannelMode::FourChannels,
            ChannelMode::FiveChannels,
            ChannelMode::SixChannels51,
            ChannelMode::EightChannels71,
        ] {
            assert!(!mode.is_mono(), "{mode:?}");
        }
    }

    #[test]
    fn discriminants_match_fdk_audio_h() {
        assert_eq!(ChannelMode::Invalid as i32, -1);
        assert_eq!(ChannelMode::Unknown as i32, 0);
        assert_eq!(ChannelMode::Mono as i32, 1);
        assert_eq!(ChannelMode::Stereo as i32, 2);
        assert_eq!(ChannelMode::ThreeChannels as i32, 3);
        assert_eq!(ChannelMode::FourChannels as i32, 4);
        assert_eq!(ChannelMode::FiveChannels as i32, 5);
        assert_eq!(ChannelMode::SixChannels51 as i32, 6);
        assert_eq!(ChannelMode::EightChannels71 as i32, 7);
        assert_eq!(ChannelMode::SevenChannels61 as i32, 11);
        assert_eq!(ChannelMode::EightChannels71Back as i32, 12);
        assert_eq!(ChannelMode::EightChannels71TopFront as i32, 14);
    }

    #[test]
    fn element_kind_ids_match_fdk_element_ids() {
        assert_eq!(ElementKind::Sce.id(), 0); // ID_SCE
        assert_eq!(ElementKind::Cpe.id(), 1); // ID_CPE
        assert_eq!(ElementKind::Lfe.id(), 3); // ID_LFE
        assert!(!ElementKind::Sce.is_lfe());
        assert!(!ElementKind::Cpe.is_lfe());
        assert!(ElementKind::Lfe.is_lfe());
    }

    #[test]
    fn elements_match_upstream_init_channel_mapping() {
        // `FDKaacEnc_InitChannelMapping` (`channel_map.cpp:260-350`,
        // commit 99356b5). Q31 values are exact `FL2FXCONST_DBL` results.
        let expected: [(ChannelMode, &[(ElementKind, &[usize], bool, i32)]); 10] = [
            (
                ChannelMode::Mono,
                &[(ElementKind::Sce, &[0], false, 0x7FFF_FFFF)],
            ),
            (
                ChannelMode::Stereo,
                &[(ElementKind::Cpe, &[0, 1], false, 0x7FFF_FFFF)],
            ),
            (
                ChannelMode::ThreeChannels,
                &[
                    (ElementKind::Sce, &[0], false, 0x3333_3340),
                    (ElementKind::Cpe, &[1, 2], false, 0x4CCC_CD00),
                ],
            ),
            (
                ChannelMode::FourChannels,
                &[
                    (ElementKind::Sce, &[0], false, 0x2666_6680),
                    (ElementKind::Cpe, &[1, 2], false, 0x3333_3340),
                    (ElementKind::Sce, &[3], false, 0x2666_6680),
                ],
            ),
            (
                ChannelMode::FiveChannels,
                &[
                    (ElementKind::Sce, &[0], false, 0x2147_AE00),
                    (ElementKind::Cpe, &[1, 2], false, 0x2F5C_2900),
                    (ElementKind::Cpe, &[3, 4], false, 0x2F5C_2900),
                ],
            ),
            (
                ChannelMode::SixChannels51,
                &[
                    (ElementKind::Sce, &[0], false, 0x1EB8_51E0),
                    (ElementKind::Cpe, &[1, 2], false, 0x2CCC_CCC0),
                    (ElementKind::Cpe, &[3, 4], false, 0x2CCC_CCC0),
                    (ElementKind::Lfe, &[5], true, 0x07AE_1478),
                ],
            ),
            (
                ChannelMode::SevenChannels61,
                &[
                    (ElementKind::Sce, &[0], false, 0x1999_99A0),
                    (ElementKind::Cpe, &[1, 2], false, 0x2333_3340),
                    (ElementKind::Cpe, &[3, 4], false, 0x2333_3340),
                    (ElementKind::Sce, &[5], false, 0x1999_99A0),
                    (ElementKind::Lfe, &[6], true, 0x0666_6668),
                ],
            ),
            (
                ChannelMode::EightChannels71,
                &[
                    (ElementKind::Sce, &[0], false, 0x170A_3D80),
                    (ElementKind::Cpe, &[1, 2], false, 0x2147_AE00),
                    (ElementKind::Cpe, &[3, 4], false, 0x2147_AE00),
                    (ElementKind::Cpe, &[5, 6], false, 0x2147_AE00),
                    (ElementKind::Lfe, &[7], true, 0x051E_B850),
                ],
            ),
            (
                ChannelMode::EightChannels71Back,
                &[
                    (ElementKind::Sce, &[0], false, 0x170A_3D80),
                    (ElementKind::Cpe, &[1, 2], false, 0x2147_AE00),
                    (ElementKind::Cpe, &[3, 4], false, 0x2147_AE00),
                    (ElementKind::Cpe, &[5, 6], false, 0x2147_AE00),
                    (ElementKind::Lfe, &[7], true, 0x051E_B850),
                ],
            ),
            (
                ChannelMode::EightChannels71TopFront,
                &[
                    (ElementKind::Sce, &[0], false, 0x170A_3D80),
                    (ElementKind::Cpe, &[1, 2], false, 0x2147_AE00),
                    (ElementKind::Cpe, &[3, 4], false, 0x2147_AE00),
                    (ElementKind::Lfe, &[5], true, 0x051E_B850),
                    (ElementKind::Cpe, &[6, 7], false, 0x2147_AE00),
                ],
            ),
        ];
        assert_eq!(expected.len(), 10);
        for (mode, els) in expected {
            let got = mode.elements();
            assert_eq!(got.len(), els.len(), "{mode:?} element count");
            let mut next = 0usize;
            let mut total = 0usize;
            for (desc, &(kind, channels, is_lfe, relative_bits_q31)) in got.iter().zip(els) {
                assert_eq!(desc.kind, kind, "{mode:?} kind");
                assert_eq!(desc.channels, channels, "{mode:?} channels");
                assert_eq!(desc.is_lfe, is_lfe, "{mode:?} is_lfe");
                assert_eq!(desc.relative_bits_q31, relative_bits_q31, "{mode:?} rel");
                assert_eq!(desc.is_lfe, desc.kind.is_lfe(), "{mode:?} flag/kind");
                for &c in desc.channels {
                    assert_eq!(c, next, "{mode:?} coder index");
                    next += 1;
                }
                total += desc.channels.len();
            }
            let info = mode.info().expect("valid mode");
            assert_eq!(total as u32, info.channels(), "{mode:?} channel total");
            assert_eq!(got.len() as u32, info.elements(), "{mode:?} element total");
        }
        assert!(ChannelMode::Invalid.elements().is_empty());
        assert!(ChannelMode::Unknown.elements().is_empty());
    }

    #[test]
    fn map_cfg_matches_upstream_syslib_tables() {
        // `syslib_channelMapDescr.cpp:105-152` (commit 99356b5), indexed by
        // `channel_config()`; slices truncated to consumed channels.
        let expected: [(ChannelMode, &[usize]); 10] = [
            (ChannelMode::Mono, &[0]),
            (ChannelMode::Stereo, &[0, 1]),
            (ChannelMode::ThreeChannels, &[2, 0, 1]),
            (ChannelMode::FourChannels, &[2, 0, 1, 3]),
            (ChannelMode::FiveChannels, &[2, 0, 1, 3, 4]),
            (ChannelMode::SixChannels51, &[2, 0, 1, 4, 5, 3]),
            (ChannelMode::SevenChannels61, &[2, 0, 1, 4, 5, 6, 3]),
            (ChannelMode::EightChannels71, &[2, 6, 7, 0, 1, 4, 5, 3]),
            (ChannelMode::EightChannels71Back, &[2, 0, 1, 6, 7, 4, 5, 3]),
            (
                ChannelMode::EightChannels71TopFront,
                &[2, 0, 1, 4, 5, 3, 6, 7],
            ),
        ];
        assert_eq!(expected.len(), 10);
        for (mode, map) in expected {
            assert_eq!(mode.map_cfg(), map, "{mode:?} mapCfg");
            assert_eq!(mode.wav_to_coder_map(), map, "{mode:?} alias");
            let n = mode.info().expect("valid mode").channels() as usize;
            assert_eq!(map.len(), n, "{mode:?} map length");
            // Every consumed mapCfg is a permutation of the input channels.
            let mut seen = vec![false; n];
            for &wav in map {
                assert!(wav < n, "{mode:?} WAV index {wav}");
                assert!(!seen[wav], "{mode:?} duplicate WAV index {wav}");
                seen[wav] = true;
            }
        }
        assert!(ChannelMode::Invalid.map_cfg().is_empty());
        assert!(ChannelMode::Unknown.map_cfg().is_empty());
    }

    #[test]
    fn map_cfg_5_1_routes_documented_wav_channels() {
        // mapCfg6 = {2,0,1,4,5,3}: SCE=C(2), CPE=L/R(0,1), CPE=LS/RS(4,5),
        // LFE=3. Verify through the element table.
        let mode = ChannelMode::SixChannels51;
        let map = mode.map_cfg();
        let els = mode.elements();
        assert_eq!(els.len(), 4);
        assert_eq!(map[els[0].channels[0]], 2);
        assert_eq!(map[els[1].channels[0]], 0);
        assert_eq!(map[els[1].channels[1]], 1);
        assert_eq!(map[els[2].channels[0]], 4);
        assert_eq!(map[els[2].channels[1]], 5);
        assert_eq!(map[els[3].channels[0]], 3);
    }
}

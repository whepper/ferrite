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
//! MDCT implementation
//!
//! The module provides the forward MDCT used by the encoder analysis
//! path. It uses the `dct` module's DCT-IV at the production lengths
//! (1024 lines, or eight 128-line short blocks).

extern crate num_complex;

use super::dct::dctiv;
use itertools::izip;
use num_complex::Complex;

/// Forward MDCT state. Only the previous right window slope is carried
/// between blocks; the former inverse-MDCT overlap state had no caller
/// in the encoder and was removed.
#[derive(Default, Debug)]
#[repr(C)]
pub struct Mdct {
    pub prev_wrs: Option<&'static [Complex<f32>]>, // reference to previous right window slope
}

impl Mdct {
    /// Create an MDCT instance. The size argument is retained for
    /// call-site compatibility; the forward kernel needs no overlap buffer.
    pub fn new(_overlap_max_size: usize) -> Option<Mdct> {
        Some(Mdct::default())
    }

    /// Perform forward MDCT on a block
    ///
    /// This function implements the forward MDCT transform on an input block of data.
    /// The input block is in a form (A,B,C,D) where A,B,C and D are the respective
    /// 1/4th segments of the block. The program takes the input block and folds it in
    /// the form: (-D-Cr,A-Br).
    /// This block is twice shorter and here the 'r' suffix denotes flipping of the
    /// sequence (reversing the order of the samples). While folding the
    /// input block in the above mentioned shorter block the program windows the data.
    /// Because the two operations (windowing and folding) are not implemented
    /// sequentially, but together the program's structure is not easy to understand.
    /// Once the output (already windowed) block (-D-Cr,A-Br) is ready it is passed to
    /// the DCT IV for processing.
    pub fn mdct(
        &mut self,
        time_data: &mut [f32],
        mdct_data: &mut [f32],
        n_spec: usize,
        right_window_part: &'static [Complex<f32>],
    ) -> i32 {
        const MDCT_FAC_FL: f32 = 2.0;

        // Derive length information
        let no_in_samples = time_data.len() / 2;
        let tl = mdct_data.len() / n_spec;
        let fr: usize = right_window_part.len() * 2;
        let mut prev_fr = match self.prev_wrs {
            Some(slice) => slice.len() * 2,
            None => 0,
        };

        let wrs = right_window_part;

        // Detect FRprevious / FL mismatches and override parameters accordingly
        if prev_fr == 0 {
            // At start just initialize and pass parameters as they are
            prev_fr = fr;
            self.prev_wrs = Some(wrs);
        }

        // Derive NR
        let nr: usize = (tl - fr) >> 1;

        // Skip input samples if tl is smaller than block size
        let input = &mut time_data[((no_in_samples - tl) >> 1)..];

        // windowing
        for (input_current, output_current) in izip!(
            input.windows(2 * tl).step_by(tl).take(n_spec),
            mdct_data.chunks_exact_mut(tl).take(n_spec)
        ) {
            let wls = self.prev_wrs.unwrap_or(wrs);
            let fl = prev_fr;
            let nl = (tl - fl) >> 1;

            // Here we implement a simplified version of what happens after this
            // piece of code (see the comments below). We implement the folding of A and B
            // segments to (A-Br) but A is zero, because in this part of the MDCT sequence
            // the window coefficients with which A must be multiplied are zero.
            let input_neg_rev_b = &input_current[(tl - nl)..tl];
            let mdct_neg_rev_b = &mut output_current[(tl / 2)..((tl / 2) + nl)];
            for (output_nr_b, &input_nr_b) in
                izip!(mdct_neg_rev_b.iter_mut(), input_neg_rev_b.iter().rev())
            {
                *output_nr_b = -input_nr_b * MDCT_FAC_FL;
            }

            // Implements the folding and windowing of the left part of the sequence,
            // that is segments A and B. The A segment is multiplied by the respective left
            // window coefficient and placed in a temporary variable.
            // After this the B segment taken in reverse order is multiplied by the left
            // window and subtracted from the previously derived temporary variable, so
            // that finally we implement the A-Br operation. This output is written to the
            // right part of the MDCT output : (-D-Cr,A-Br).
            // The (A-Br) data is written to the output buffer (mdct_data) without being
            // flipped.
            let mdct_fold_win_a_b =
                &mut output_current[((tl / 2) + nl)..((tl / 2) + nl + (fl / 2))];
            let input_fold_win_a_b_forward = &input_current[nl..(nl + (fl / 2))];
            let input_fold_win_a_b_backward = &input_current[(tl - nl - (fl / 2))..(tl - nl)];
            let wls_fold_win_a_b: &[Complex<f32>] = &wls[0..(fl / 2)];

            for (output_fw_ab, &input_fw_ab_f, &input_fw_ab_b, &wls_fw_ab) in izip!(
                mdct_fold_win_a_b.iter_mut(),
                input_fold_win_a_b_forward.iter(),
                input_fold_win_a_b_backward.iter().rev(),
                wls_fold_win_a_b.iter()
            ) {
                *output_fw_ab =
                    (input_fw_ab_f * wls_fw_ab.im - input_fw_ab_b * wls_fw_ab.re) * MDCT_FAC_FL;
            }

            // Right window slope offset
            // Here we implement a simplified version of what happens after the this
            // piece of code (see the comments below). We implement the folding of C and D
            // segments to (-D-Cr) but D is zero, because in this part of the MDCT sequence
            // the window coefficients with which D must be multiplied are zero.
            let input_neg_rev_c = &input_current[tl..(tl + nr)];
            let output_neg_rev_c = &mut output_current[((tl / 2) - nr)..(tl / 2)];

            for (output_nr_c, &input_nr_c) in
                izip!(output_neg_rev_c.iter_mut(), input_neg_rev_c.iter().rev())
            {
                *output_nr_c = -input_nr_c * MDCT_FAC_FL;
            }

            // Implements the folding and windowing of the right part of the sequence,
            // that is, segments C and D. The C segment is multiplied by the respective
            // right window coefficient and placed in a temporary variable.
            // After this the D segment taken in reverse order is multiplied by the right
            // window and added from the previously derived temporary variable, so that we
            // get (C+Dr) operation. This output is negated to get (-C-Dr) and written to
            // the left part of the MDCT output while being reversed (flipped) at the same
            // time, so that from (-C-Dr) we get (-D-Cr)=> (-D-Cr,A-Br).
            let mdct_fold_win_c_d =
                &mut output_current[((tl / 2) - nr - (fr / 2))..((tl / 2) - nr)];
            let input_fold_win_c_d_forward = &input_current[(tl + nr)..(tl + nr + (fr / 2))];
            let input_fold_win_c_d_backward =
                &input_current[((tl * 2) - nr - (fr / 2))..((tl * 2) - nr)];
            let wrs_fold_win_c_d: &[Complex<f32>] = &wrs[0..(fr / 2)];

            for (output_fw_cd, &input_fw_cd_f, &input_fw_cd_b, &wrs_fw_cd) in izip!(
                mdct_fold_win_c_d.iter_mut().rev(),
                input_fold_win_c_d_forward.iter(),
                input_fold_win_c_d_backward.iter().rev(),
                wrs_fold_win_c_d.iter()
            ) {
                *output_fw_cd =
                    -(input_fw_cd_b * wrs_fw_cd.im + input_fw_cd_f * wrs_fw_cd.re) * MDCT_FAC_FL;
            }

            // We pass the shortened folded data (-D-Cr,A-Br) to the MDCT function
            dctiv(&mut output_current[..]);

            self.prev_wrs = Some(wrs);
        }

        (n_spec * tl) as i32
    }
}

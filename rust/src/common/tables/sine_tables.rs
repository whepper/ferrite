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
//! Sine tables

use num_complex::Complex;

pub fn get_table(length: u16, sin_step: &mut usize) -> Option<&'static [Complex<f32>]> {
    // Get ld2 of length - 2 + 1
    // -2: because first table entry is window of size 4
    // +1: because we already include +1 because of ceil(log2(length))
    let ld2_length = u16::BITS - 1 - length.leading_zeros() - 2 + 1;
    let sin_twiddle_table: Option<&[Complex<f32>]>;

    // Determine table type
    match (length) >> (ld2_length - 1) {
        0x4 =>
        // radix 2
        {
            sin_twiddle_table = Some(&SINE_TABLE_1024);
            *sin_step = 1 << (10 - ld2_length);
        }
        _ => {
            sin_twiddle_table = None;
            *sin_step = 0;
        }
    }

    assert!(*sin_step > 0);

    sin_twiddle_table
}

#[rustfmt::skip]
pub static SINE_TABLE_512: [Complex<f32>; 257] = [

  Complex { re: 1.000000000, im: 0.000000000 }, Complex { re: 0.999995294, im: 0.003067957 }, Complex { re: 0.999981175, im: 0.006135885 }, Complex { re: 0.999957645, im: 0.009203755 },
  Complex { re: 0.999924702, im: 0.012271538 }, Complex { re: 0.999882347, im: 0.015339206 }, Complex { re: 0.999830582, im: 0.018406730 }, Complex { re: 0.999769405, im: 0.021474080 },
  Complex { re: 0.999698819, im: 0.024541229 }, Complex { re: 0.999618822, im: 0.027608146 }, Complex { re: 0.999529418, im: 0.030674803 }, Complex { re: 0.999430605, im: 0.033741172 },
  Complex { re: 0.999322385, im: 0.036807223 }, Complex { re: 0.999204759, im: 0.039872928 }, Complex { re: 0.999077728, im: 0.042938257 }, Complex { re: 0.998941293, im: 0.046003182 },
  Complex { re: 0.998795456, im: 0.049067674 }, Complex { re: 0.998640218, im: 0.052131705 }, Complex { re: 0.998475581, im: 0.055195244 }, Complex { re: 0.998301545, im: 0.058258265 },
  Complex { re: 0.998118113, im: 0.061320736 }, Complex { re: 0.997925286, im: 0.064382631 }, Complex { re: 0.997723067, im: 0.067443920 }, Complex { re: 0.997511456, im: 0.070504573 },
  Complex { re: 0.997290457, im: 0.073564564 }, Complex { re: 0.997060070, im: 0.076623861 }, Complex { re: 0.996820299, im: 0.079682438 }, Complex { re: 0.996571146, im: 0.082740265 },
  Complex { re: 0.996312612, im: 0.085797312 }, Complex { re: 0.996044701, im: 0.088853553 }, Complex { re: 0.995767414, im: 0.091908956 }, Complex { re: 0.995480755, im: 0.094963495 },
  Complex { re: 0.995184727, im: 0.098017140 }, Complex { re: 0.994879331, im: 0.101069863 }, Complex { re: 0.994564571, im: 0.104121634 }, Complex { re: 0.994240449, im: 0.107172425 },
  Complex { re: 0.993906970, im: 0.110222207 }, Complex { re: 0.993564136, im: 0.113270952 }, Complex { re: 0.993211949, im: 0.116318631 }, Complex { re: 0.992850414, im: 0.119365215 },
  Complex { re: 0.992479535, im: 0.122410675 }, Complex { re: 0.992099313, im: 0.125454983 }, Complex { re: 0.991709754, im: 0.128498111 }, Complex { re: 0.991310860, im: 0.131540029 },
  Complex { re: 0.990902635, im: 0.134580709 }, Complex { re: 0.990485084, im: 0.137620122 }, Complex { re: 0.990058210, im: 0.140658239 }, Complex { re: 0.989622017, im: 0.143695033 },
  Complex { re: 0.989176510, im: 0.146730474 }, Complex { re: 0.988721692, im: 0.149764535 }, Complex { re: 0.988257568, im: 0.152797185 }, Complex { re: 0.987784142, im: 0.155828398 },
  Complex { re: 0.987301418, im: 0.158858143 }, Complex { re: 0.986809402, im: 0.161886394 }, Complex { re: 0.986308097, im: 0.164913120 }, Complex { re: 0.985797509, im: 0.167938295 },
  Complex { re: 0.985277642, im: 0.170961889 }, Complex { re: 0.984748502, im: 0.173983873 }, Complex { re: 0.984210092, im: 0.177004220 }, Complex { re: 0.983662419, im: 0.180022901 },
  Complex { re: 0.983105487, im: 0.183039888 }, Complex { re: 0.982539302, im: 0.186055152 }, Complex { re: 0.981963869, im: 0.189068664 }, Complex { re: 0.981379193, im: 0.192080397 },
  Complex { re: 0.980785280, im: 0.195090322 }, Complex { re: 0.980182136, im: 0.198098411 }, Complex { re: 0.979569766, im: 0.201104635 }, Complex { re: 0.978948175, im: 0.204108966 },
  Complex { re: 0.978317371, im: 0.207111376 }, Complex { re: 0.977677358, im: 0.210111837 }, Complex { re: 0.977028143, im: 0.213110320 }, Complex { re: 0.976369731, im: 0.216106797 },
  Complex { re: 0.975702130, im: 0.219101240 }, Complex { re: 0.975025345, im: 0.222093621 }, Complex { re: 0.974339383, im: 0.225083911 }, Complex { re: 0.973644250, im: 0.228072083 },
  Complex { re: 0.972939952, im: 0.231058108 }, Complex { re: 0.972226497, im: 0.234041959 }, Complex { re: 0.971503891, im: 0.237023606 }, Complex { re: 0.970772141, im: 0.240003022 },
  Complex { re: 0.970031253, im: 0.242980180 }, Complex { re: 0.969281235, im: 0.245955050 }, Complex { re: 0.968522094, im: 0.248927606 }, Complex { re: 0.967753837, im: 0.251897818 },
  Complex { re: 0.966976471, im: 0.254865660 }, Complex { re: 0.966190003, im: 0.257831102 }, Complex { re: 0.965394442, im: 0.260794118 }, Complex { re: 0.964589793, im: 0.263754679 },
  Complex { re: 0.963776066, im: 0.266712757 }, Complex { re: 0.962953267, im: 0.269668326 }, Complex { re: 0.962121404, im: 0.272621355 }, Complex { re: 0.961280486, im: 0.275571819 },
  Complex { re: 0.960430519, im: 0.278519689 }, Complex { re: 0.959571513, im: 0.281464938 }, Complex { re: 0.958703475, im: 0.284407537 }, Complex { re: 0.957826413, im: 0.287347460 },
  Complex { re: 0.956940336, im: 0.290284677 }, Complex { re: 0.956045251, im: 0.293219163 }, Complex { re: 0.955141168, im: 0.296150888 }, Complex { re: 0.954228095, im: 0.299079826 },
  Complex { re: 0.953306040, im: 0.302005949 }, Complex { re: 0.952375013, im: 0.304929230 }, Complex { re: 0.951435021, im: 0.307849640 }, Complex { re: 0.950486074, im: 0.310767153 },
  Complex { re: 0.949528181, im: 0.313681740 }, Complex { re: 0.948561350, im: 0.316593376 }, Complex { re: 0.947585591, im: 0.319502031 }, Complex { re: 0.946600913, im: 0.322407679 },
  Complex { re: 0.945607325, im: 0.325310292 }, Complex { re: 0.944604837, im: 0.328209844 }, Complex { re: 0.943593458, im: 0.331106306 }, Complex { re: 0.942573198, im: 0.333999651 },
  Complex { re: 0.941544065, im: 0.336889853 }, Complex { re: 0.940506071, im: 0.339776884 }, Complex { re: 0.939459224, im: 0.342660717 }, Complex { re: 0.938403534, im: 0.345541325 },
  Complex { re: 0.937339012, im: 0.348418680 }, Complex { re: 0.936265667, im: 0.351292756 }, Complex { re: 0.935183510, im: 0.354163525 }, Complex { re: 0.934092550, im: 0.357030961 },
  Complex { re: 0.932992799, im: 0.359895037 }, Complex { re: 0.931884266, im: 0.362755724 }, Complex { re: 0.930766961, im: 0.365612998 }, Complex { re: 0.929640896, im: 0.368466830 },
  Complex { re: 0.928506080, im: 0.371317194 }, Complex { re: 0.927362526, im: 0.374164063 }, Complex { re: 0.926210242, im: 0.377007410 }, Complex { re: 0.925049241, im: 0.379847209 },
  Complex { re: 0.923879533, im: 0.382683432 }, Complex { re: 0.922701128, im: 0.385516054 }, Complex { re: 0.921514039, im: 0.388345047 }, Complex { re: 0.920318277, im: 0.391170384 },
  Complex { re: 0.919113852, im: 0.393992040 }, Complex { re: 0.917900776, im: 0.396809987 }, Complex { re: 0.916679060, im: 0.399624200 }, Complex { re: 0.915448716, im: 0.402434651 },
  Complex { re: 0.914209756, im: 0.405241314 }, Complex { re: 0.912962190, im: 0.408044163 }, Complex { re: 0.911706032, im: 0.410843171 }, Complex { re: 0.910441292, im: 0.413638312 },
  Complex { re: 0.909167983, im: 0.416429560 }, Complex { re: 0.907886116, im: 0.419216888 }, Complex { re: 0.906595705, im: 0.422000271 }, Complex { re: 0.905296759, im: 0.424779681 },
  Complex { re: 0.903989293, im: 0.427555093 }, Complex { re: 0.902673318, im: 0.430326481 }, Complex { re: 0.901348847, im: 0.433093819 }, Complex { re: 0.900015892, im: 0.435857080 },
  Complex { re: 0.898674466, im: 0.438616239 }, Complex { re: 0.897324581, im: 0.441371269 }, Complex { re: 0.895966250, im: 0.444122145 }, Complex { re: 0.894599486, im: 0.446868840 },
  Complex { re: 0.893224301, im: 0.449611330 }, Complex { re: 0.891840709, im: 0.452349587 }, Complex { re: 0.890448723, im: 0.455083587 }, Complex { re: 0.889048356, im: 0.457813304 },
  Complex { re: 0.887639620, im: 0.460538711 }, Complex { re: 0.886222530, im: 0.463259784 }, Complex { re: 0.884797098, im: 0.465976496 }, Complex { re: 0.883363339, im: 0.468688822 },
  Complex { re: 0.881921264, im: 0.471396737 }, Complex { re: 0.880470889, im: 0.474100215 }, Complex { re: 0.879012226, im: 0.476799230 }, Complex { re: 0.877545290, im: 0.479493758 },
  Complex { re: 0.876070094, im: 0.482183772 }, Complex { re: 0.874586652, im: 0.484869248 }, Complex { re: 0.873094978, im: 0.487550160 }, Complex { re: 0.871595087, im: 0.490226483 },
  Complex { re: 0.870086991, im: 0.492898192 }, Complex { re: 0.868570706, im: 0.495565262 }, Complex { re: 0.867046246, im: 0.498227667 }, Complex { re: 0.865513624, im: 0.500885383 },
  Complex { re: 0.863972856, im: 0.503538384 }, Complex { re: 0.862423956, im: 0.506186645 }, Complex { re: 0.860866939, im: 0.508830143 }, Complex { re: 0.859301818, im: 0.511468850 },
  Complex { re: 0.857728610, im: 0.514102744 }, Complex { re: 0.856147328, im: 0.516731799 }, Complex { re: 0.854557988, im: 0.519355990 }, Complex { re: 0.852960605, im: 0.521975293 },
  Complex { re: 0.851355193, im: 0.524589683 }, Complex { re: 0.849741768, im: 0.527199135 }, Complex { re: 0.848120345, im: 0.529803625 }, Complex { re: 0.846490939, im: 0.532403128 },
  Complex { re: 0.844853565, im: 0.534997620 }, Complex { re: 0.843208240, im: 0.537587076 }, Complex { re: 0.841554977, im: 0.540171473 }, Complex { re: 0.839893794, im: 0.542750785 },
  Complex { re: 0.838224706, im: 0.545324988 }, Complex { re: 0.836547727, im: 0.547894059 }, Complex { re: 0.834862875, im: 0.550457973 }, Complex { re: 0.833170165, im: 0.553016706 },
  Complex { re: 0.831469612, im: 0.555570233 }, Complex { re: 0.829761234, im: 0.558118531 }, Complex { re: 0.828045045, im: 0.560661576 }, Complex { re: 0.826321063, im: 0.563199344 },
  Complex { re: 0.824589303, im: 0.565731811 }, Complex { re: 0.822849781, im: 0.568258953 }, Complex { re: 0.821102515, im: 0.570780746 }, Complex { re: 0.819347520, im: 0.573297167 },
  Complex { re: 0.817584813, im: 0.575808191 }, Complex { re: 0.815814411, im: 0.578313796 }, Complex { re: 0.814036330, im: 0.580813958 }, Complex { re: 0.812250587, im: 0.583308653 },
  Complex { re: 0.810457198, im: 0.585797857 }, Complex { re: 0.808656182, im: 0.588281548 }, Complex { re: 0.806847554, im: 0.590759702 }, Complex { re: 0.805031331, im: 0.593232295 },
  Complex { re: 0.803207531, im: 0.595699304 }, Complex { re: 0.801376172, im: 0.598160707 }, Complex { re: 0.799537269, im: 0.600616479 }, Complex { re: 0.797690841, im: 0.603066599 },
  Complex { re: 0.795836905, im: 0.605511041 }, Complex { re: 0.793975478, im: 0.607949785 }, Complex { re: 0.792106577, im: 0.610382806 }, Complex { re: 0.790230221, im: 0.612810082 },
  Complex { re: 0.788346428, im: 0.615231591 }, Complex { re: 0.786455214, im: 0.617647308 }, Complex { re: 0.784556597, im: 0.620057212 }, Complex { re: 0.782650596, im: 0.622461279 },
  Complex { re: 0.780737229, im: 0.624859488 }, Complex { re: 0.778816512, im: 0.627251815 }, Complex { re: 0.776888466, im: 0.629638239 }, Complex { re: 0.774953107, im: 0.632018736 },
  Complex { re: 0.773010453, im: 0.634393284 }, Complex { re: 0.771060524, im: 0.636761861 }, Complex { re: 0.769103338, im: 0.639124445 }, Complex { re: 0.767138912, im: 0.641481013 },
  Complex { re: 0.765167266, im: 0.643831543 }, Complex { re: 0.763188417, im: 0.646176013 }, Complex { re: 0.761202385, im: 0.648514401 }, Complex { re: 0.759209189, im: 0.650846685 },
  Complex { re: 0.757208847, im: 0.653172843 }, Complex { re: 0.755201377, im: 0.655492853 }, Complex { re: 0.753186799, im: 0.657806693 }, Complex { re: 0.751165132, im: 0.660114342 },
  Complex { re: 0.749136395, im: 0.662415778 }, Complex { re: 0.747100606, im: 0.664710978 }, Complex { re: 0.745057785, im: 0.666999922 }, Complex { re: 0.743007952, im: 0.669282588 },
  Complex { re: 0.740951125, im: 0.671558955 }, Complex { re: 0.738887324, im: 0.673829000 }, Complex { re: 0.736816569, im: 0.676092704 }, Complex { re: 0.734738878, im: 0.678350043 },
  Complex { re: 0.732654272, im: 0.680600998 }, Complex { re: 0.730562769, im: 0.682845546 }, Complex { re: 0.728464390, im: 0.685083668 }, Complex { re: 0.726359155, im: 0.687315341 },
  Complex { re: 0.724247083, im: 0.689540545 }, Complex { re: 0.722128194, im: 0.691759258 }, Complex { re: 0.720002508, im: 0.693971461 }, Complex { re: 0.717870045, im: 0.696177131 },
  Complex { re: 0.715730825, im: 0.698376249 }, Complex { re: 0.713584869, im: 0.700568794 }, Complex { re: 0.711432196, im: 0.702754744 }, Complex { re: 0.709272826, im: 0.704934080 },
  Complex { re: 0.707106781, im: 0.707106781 },
];
#[rustfmt::skip]
pub static SINE_TABLE_1024: [Complex<f32>; 513] = [

  Complex { re: 1.000000000, im: 0.000000000 }, Complex { re: 0.999998823, im: 0.001533980 }, Complex { re: 0.999995294, im: 0.003067957 }, Complex { re: 0.999989411, im: 0.004601926 },
  Complex { re: 0.999981175, im: 0.006135885 }, Complex { re: 0.999970586, im: 0.007669829 }, Complex { re: 0.999957645, im: 0.009203755 }, Complex { re: 0.999942350, im: 0.010737659 },
  Complex { re: 0.999924702, im: 0.012271538 }, Complex { re: 0.999904701, im: 0.013805389 }, Complex { re: 0.999882347, im: 0.015339206 }, Complex { re: 0.999857641, im: 0.016872988 },
  Complex { re: 0.999830582, im: 0.018406730 }, Complex { re: 0.999801170, im: 0.019940429 }, Complex { re: 0.999769405, im: 0.021474080 }, Complex { re: 0.999735288, im: 0.023007681 },
  Complex { re: 0.999698819, im: 0.024541229 }, Complex { re: 0.999659997, im: 0.026074718 }, Complex { re: 0.999618822, im: 0.027608146 }, Complex { re: 0.999575296, im: 0.029141509 },
  Complex { re: 0.999529418, im: 0.030674803 }, Complex { re: 0.999481187, im: 0.032208025 }, Complex { re: 0.999430605, im: 0.033741172 }, Complex { re: 0.999377670, im: 0.035274239 },
  Complex { re: 0.999322385, im: 0.036807223 }, Complex { re: 0.999264747, im: 0.038340120 }, Complex { re: 0.999204759, im: 0.039872928 }, Complex { re: 0.999142419, im: 0.041405641 },
  Complex { re: 0.999077728, im: 0.042938257 }, Complex { re: 0.999010686, im: 0.044470772 }, Complex { re: 0.998941293, im: 0.046003182 }, Complex { re: 0.998869550, im: 0.047535484 },
  Complex { re: 0.998795456, im: 0.049067674 }, Complex { re: 0.998719012, im: 0.050599749 }, Complex { re: 0.998640218, im: 0.052131705 }, Complex { re: 0.998559074, im: 0.053663538 },
  Complex { re: 0.998475581, im: 0.055195244 }, Complex { re: 0.998389737, im: 0.056726821 }, Complex { re: 0.998301545, im: 0.058258265 }, Complex { re: 0.998211003, im: 0.059789571 },
  Complex { re: 0.998118113, im: 0.061320736 }, Complex { re: 0.998022874, im: 0.062851758 }, Complex { re: 0.997925286, im: 0.064382631 }, Complex { re: 0.997825350, im: 0.065913353 },
  Complex { re: 0.997723067, im: 0.067443920 }, Complex { re: 0.997618435, im: 0.068974328 }, Complex { re: 0.997511456, im: 0.070504573 }, Complex { re: 0.997402130, im: 0.072034653 },
  Complex { re: 0.997290457, im: 0.073564564 }, Complex { re: 0.997176437, im: 0.075094301 }, Complex { re: 0.997060070, im: 0.076623861 }, Complex { re: 0.996941358, im: 0.078153242 },
  Complex { re: 0.996820299, im: 0.079682438 }, Complex { re: 0.996696895, im: 0.081211447 }, Complex { re: 0.996571146, im: 0.082740265 }, Complex { re: 0.996443051, im: 0.084268888 },
  Complex { re: 0.996312612, im: 0.085797312 }, Complex { re: 0.996179829, im: 0.087325535 }, Complex { re: 0.996044701, im: 0.088853553 }, Complex { re: 0.995907229, im: 0.090381361 },
  Complex { re: 0.995767414, im: 0.091908956 }, Complex { re: 0.995625256, im: 0.093436336 }, Complex { re: 0.995480755, im: 0.094963495 }, Complex { re: 0.995333912, im: 0.096490431 },
  Complex { re: 0.995184727, im: 0.098017140 }, Complex { re: 0.995033199, im: 0.099543619 }, Complex { re: 0.994879331, im: 0.101069863 }, Complex { re: 0.994723121, im: 0.102595869 },
  Complex { re: 0.994564571, im: 0.104121634 }, Complex { re: 0.994403680, im: 0.105647154 }, Complex { re: 0.994240449, im: 0.107172425 }, Complex { re: 0.994074879, im: 0.108697444 },
  Complex { re: 0.993906970, im: 0.110222207 }, Complex { re: 0.993736722, im: 0.111746711 }, Complex { re: 0.993564136, im: 0.113270952 }, Complex { re: 0.993389211, im: 0.114794927 },
  Complex { re: 0.993211949, im: 0.116318631 }, Complex { re: 0.993032350, im: 0.117842062 }, Complex { re: 0.992850414, im: 0.119365215 }, Complex { re: 0.992666142, im: 0.120888087 },
  Complex { re: 0.992479535, im: 0.122410675 }, Complex { re: 0.992290591, im: 0.123932975 }, Complex { re: 0.992099313, im: 0.125454983 }, Complex { re: 0.991905700, im: 0.126976696 },
  Complex { re: 0.991709754, im: 0.128498111 }, Complex { re: 0.991511473, im: 0.130019223 }, Complex { re: 0.991310860, im: 0.131540029 }, Complex { re: 0.991107914, im: 0.133060525 },
  Complex { re: 0.990902635, im: 0.134580709 }, Complex { re: 0.990695025, im: 0.136100575 }, Complex { re: 0.990485084, im: 0.137620122 }, Complex { re: 0.990272812, im: 0.139139344 },
  Complex { re: 0.990058210, im: 0.140658239 }, Complex { re: 0.989841278, im: 0.142176804 }, Complex { re: 0.989622017, im: 0.143695033 }, Complex { re: 0.989400428, im: 0.145212925 },
  Complex { re: 0.989176510, im: 0.146730474 }, Complex { re: 0.988950265, im: 0.148247679 }, Complex { re: 0.988721692, im: 0.149764535 }, Complex { re: 0.988490793, im: 0.151281038 },
  Complex { re: 0.988257568, im: 0.152797185 }, Complex { re: 0.988022017, im: 0.154312973 }, Complex { re: 0.987784142, im: 0.155828398 }, Complex { re: 0.987543942, im: 0.157343456 },
  Complex { re: 0.987301418, im: 0.158858143 }, Complex { re: 0.987056571, im: 0.160372457 }, Complex { re: 0.986809402, im: 0.161886394 }, Complex { re: 0.986559910, im: 0.163399949 },
  Complex { re: 0.986308097, im: 0.164913120 }, Complex { re: 0.986053963, im: 0.166425904 }, Complex { re: 0.985797509, im: 0.167938295 }, Complex { re: 0.985538735, im: 0.169450291 },
  Complex { re: 0.985277642, im: 0.170961889 }, Complex { re: 0.985014231, im: 0.172473084 }, Complex { re: 0.984748502, im: 0.173983873 }, Complex { re: 0.984480455, im: 0.175494253 },
  Complex { re: 0.984210092, im: 0.177004220 }, Complex { re: 0.983937413, im: 0.178513771 }, Complex { re: 0.983662419, im: 0.180022901 }, Complex { re: 0.983385110, im: 0.181531608 },
  Complex { re: 0.983105487, im: 0.183039888 }, Complex { re: 0.982823551, im: 0.184547737 }, Complex { re: 0.982539302, im: 0.186055152 }, Complex { re: 0.982252741, im: 0.187562129 },
  Complex { re: 0.981963869, im: 0.189068664 }, Complex { re: 0.981672686, im: 0.190574755 }, Complex { re: 0.981379193, im: 0.192080397 }, Complex { re: 0.981083391, im: 0.193585587 },
  Complex { re: 0.980785280, im: 0.195090322 }, Complex { re: 0.980484862, im: 0.196594598 }, Complex { re: 0.980182136, im: 0.198098411 }, Complex { re: 0.979877104, im: 0.199601758 },
  Complex { re: 0.979569766, im: 0.201104635 }, Complex { re: 0.979260123, im: 0.202607039 }, Complex { re: 0.978948175, im: 0.204108966 }, Complex { re: 0.978633924, im: 0.205610413 },
  Complex { re: 0.978317371, im: 0.207111376 }, Complex { re: 0.977998515, im: 0.208611852 }, Complex { re: 0.977677358, im: 0.210111837 }, Complex { re: 0.977353900, im: 0.211611327 },
  Complex { re: 0.977028143, im: 0.213110320 }, Complex { re: 0.976700086, im: 0.214608811 }, Complex { re: 0.976369731, im: 0.216106797 }, Complex { re: 0.976037079, im: 0.217604275 },
  Complex { re: 0.975702130, im: 0.219101240 }, Complex { re: 0.975364885, im: 0.220597690 }, Complex { re: 0.975025345, im: 0.222093621 }, Complex { re: 0.974683511, im: 0.223589029 },
  Complex { re: 0.974339383, im: 0.225083911 }, Complex { re: 0.973992962, im: 0.226578264 }, Complex { re: 0.973644250, im: 0.228072083 }, Complex { re: 0.973293246, im: 0.229565366 },
  Complex { re: 0.972939952, im: 0.231058108 }, Complex { re: 0.972584369, im: 0.232550307 }, Complex { re: 0.972226497, im: 0.234041959 }, Complex { re: 0.971866337, im: 0.235533059 },
  Complex { re: 0.971503891, im: 0.237023606 }, Complex { re: 0.971139158, im: 0.238513595 }, Complex { re: 0.970772141, im: 0.240003022 }, Complex { re: 0.970402839, im: 0.241491885 },
  Complex { re: 0.970031253, im: 0.242980180 }, Complex { re: 0.969657385, im: 0.244467903 }, Complex { re: 0.969281235, im: 0.245955050 }, Complex { re: 0.968902805, im: 0.247441619 },
  Complex { re: 0.968522094, im: 0.248927606 }, Complex { re: 0.968139105, im: 0.250413007 }, Complex { re: 0.967753837, im: 0.251897818 }, Complex { re: 0.967366292, im: 0.253382037 },
  Complex { re: 0.966976471, im: 0.254865660 }, Complex { re: 0.966584374, im: 0.256348682 }, Complex { re: 0.966190003, im: 0.257831102 }, Complex { re: 0.965793359, im: 0.259312915 },
  Complex { re: 0.965394442, im: 0.260794118 }, Complex { re: 0.964993253, im: 0.262274707 }, Complex { re: 0.964589793, im: 0.263754679 }, Complex { re: 0.964184064, im: 0.265234030 },
  Complex { re: 0.963776066, im: 0.266712757 }, Complex { re: 0.963365800, im: 0.268190857 }, Complex { re: 0.962953267, im: 0.269668326 }, Complex { re: 0.962538468, im: 0.271145160 },
  Complex { re: 0.962121404, im: 0.272621355 }, Complex { re: 0.961702077, im: 0.274096910 }, Complex { re: 0.961280486, im: 0.275571819 }, Complex { re: 0.960856633, im: 0.277046080 },
  Complex { re: 0.960430519, im: 0.278519689 }, Complex { re: 0.960002146, im: 0.279992643 }, Complex { re: 0.959571513, im: 0.281464938 }, Complex { re: 0.959138622, im: 0.282936570 },
  Complex { re: 0.958703475, im: 0.284407537 }, Complex { re: 0.958266071, im: 0.285877835 }, Complex { re: 0.957826413, im: 0.287347460 }, Complex { re: 0.957384501, im: 0.288816408 },
  Complex { re: 0.956940336, im: 0.290284677 }, Complex { re: 0.956493919, im: 0.291752263 }, Complex { re: 0.956045251, im: 0.293219163 }, Complex { re: 0.955594334, im: 0.294685372 },
  Complex { re: 0.955141168, im: 0.296150888 }, Complex { re: 0.954685755, im: 0.297615707 }, Complex { re: 0.954228095, im: 0.299079826 }, Complex { re: 0.953768190, im: 0.300543241 },
  Complex { re: 0.953306040, im: 0.302005949 }, Complex { re: 0.952841648, im: 0.303467947 }, Complex { re: 0.952375013, im: 0.304929230 }, Complex { re: 0.951906137, im: 0.306389795 },
  Complex { re: 0.951435021, im: 0.307849640 }, Complex { re: 0.950961666, im: 0.309308760 }, Complex { re: 0.950486074, im: 0.310767153 }, Complex { re: 0.950008245, im: 0.312224814 },
  Complex { re: 0.949528181, im: 0.313681740 }, Complex { re: 0.949045882, im: 0.315137929 }, Complex { re: 0.948561350, im: 0.316593376 }, Complex { re: 0.948074586, im: 0.318048077 },
  Complex { re: 0.947585591, im: 0.319502031 }, Complex { re: 0.947094366, im: 0.320955232 }, Complex { re: 0.946600913, im: 0.322407679 }, Complex { re: 0.946105232, im: 0.323859367 },
  Complex { re: 0.945607325, im: 0.325310292 }, Complex { re: 0.945107193, im: 0.326760452 }, Complex { re: 0.944604837, im: 0.328209844 }, Complex { re: 0.944100258, im: 0.329658463 },
  Complex { re: 0.943593458, im: 0.331106306 }, Complex { re: 0.943084437, im: 0.332553370 }, Complex { re: 0.942573198, im: 0.333999651 }, Complex { re: 0.942059740, im: 0.335445147 },
  Complex { re: 0.941544065, im: 0.336889853 }, Complex { re: 0.941026175, im: 0.338333767 }, Complex { re: 0.940506071, im: 0.339776884 }, Complex { re: 0.939983753, im: 0.341219202 },
  Complex { re: 0.939459224, im: 0.342660717 }, Complex { re: 0.938932484, im: 0.344101426 }, Complex { re: 0.938403534, im: 0.345541325 }, Complex { re: 0.937872376, im: 0.346980411 },
  Complex { re: 0.937339012, im: 0.348418680 }, Complex { re: 0.936803442, im: 0.349856130 }, Complex { re: 0.936265667, im: 0.351292756 }, Complex { re: 0.935725689, im: 0.352728556 },
  Complex { re: 0.935183510, im: 0.354163525 }, Complex { re: 0.934639130, im: 0.355597662 }, Complex { re: 0.934092550, im: 0.357030961 }, Complex { re: 0.933543773, im: 0.358463421 },
  Complex { re: 0.932992799, im: 0.359895037 }, Complex { re: 0.932439629, im: 0.361325806 }, Complex { re: 0.931884266, im: 0.362755724 }, Complex { re: 0.931326709, im: 0.364184790 },
  Complex { re: 0.930766961, im: 0.365612998 }, Complex { re: 0.930205023, im: 0.367040346 }, Complex { re: 0.929640896, im: 0.368466830 }, Complex { re: 0.929074581, im: 0.369892447 },
  Complex { re: 0.928506080, im: 0.371317194 }, Complex { re: 0.927935395, im: 0.372741067 }, Complex { re: 0.927362526, im: 0.374164063 }, Complex { re: 0.926787474, im: 0.375586178 },
  Complex { re: 0.926210242, im: 0.377007410 }, Complex { re: 0.925630831, im: 0.378427755 }, Complex { re: 0.925049241, im: 0.379847209 }, Complex { re: 0.924465474, im: 0.381265769 },
  Complex { re: 0.923879533, im: 0.382683432 }, Complex { re: 0.923291417, im: 0.384100195 }, Complex { re: 0.922701128, im: 0.385516054 }, Complex { re: 0.922108669, im: 0.386931006 },
  Complex { re: 0.921514039, im: 0.388345047 }, Complex { re: 0.920917242, im: 0.389758174 }, Complex { re: 0.920318277, im: 0.391170384 }, Complex { re: 0.919717146, im: 0.392581674 },
  Complex { re: 0.919113852, im: 0.393992040 }, Complex { re: 0.918508394, im: 0.395401479 }, Complex { re: 0.917900776, im: 0.396809987 }, Complex { re: 0.917290997, im: 0.398217562 },
  Complex { re: 0.916679060, im: 0.399624200 }, Complex { re: 0.916064966, im: 0.401029897 }, Complex { re: 0.915448716, im: 0.402434651 }, Complex { re: 0.914830312, im: 0.403838458 },
  Complex { re: 0.914209756, im: 0.405241314 }, Complex { re: 0.913587048, im: 0.406643217 }, Complex { re: 0.912962190, im: 0.408044163 }, Complex { re: 0.912335185, im: 0.409444149 },
  Complex { re: 0.911706032, im: 0.410843171 }, Complex { re: 0.911074734, im: 0.412241227 }, Complex { re: 0.910441292, im: 0.413638312 }, Complex { re: 0.909805708, im: 0.415034424 },
  Complex { re: 0.909167983, im: 0.416429560 }, Complex { re: 0.908528119, im: 0.417823716 }, Complex { re: 0.907886116, im: 0.419216888 }, Complex { re: 0.907241978, im: 0.420609074 },
  Complex { re: 0.906595705, im: 0.422000271 }, Complex { re: 0.905947298, im: 0.423390474 }, Complex { re: 0.905296759, im: 0.424779681 }, Complex { re: 0.904644091, im: 0.426167889 },
  Complex { re: 0.903989293, im: 0.427555093 }, Complex { re: 0.903332368, im: 0.428941292 }, Complex { re: 0.902673318, im: 0.430326481 }, Complex { re: 0.902012144, im: 0.431710658 },
  Complex { re: 0.901348847, im: 0.433093819 }, Complex { re: 0.900683429, im: 0.434475961 }, Complex { re: 0.900015892, im: 0.435857080 }, Complex { re: 0.899346237, im: 0.437237174 },
  Complex { re: 0.898674466, im: 0.438616239 }, Complex { re: 0.898000580, im: 0.439994271 }, Complex { re: 0.897324581, im: 0.441371269 }, Complex { re: 0.896646470, im: 0.442747228 },
  Complex { re: 0.895966250, im: 0.444122145 }, Complex { re: 0.895283921, im: 0.445496017 }, Complex { re: 0.894599486, im: 0.446868840 }, Complex { re: 0.893912945, im: 0.448240612 },
  Complex { re: 0.893224301, im: 0.449611330 }, Complex { re: 0.892533555, im: 0.450980989 }, Complex { re: 0.891840709, im: 0.452349587 }, Complex { re: 0.891145765, im: 0.453717121 },
  Complex { re: 0.890448723, im: 0.455083587 }, Complex { re: 0.889749586, im: 0.456448982 }, Complex { re: 0.889048356, im: 0.457813304 }, Complex { re: 0.888345033, im: 0.459176548 },
  Complex { re: 0.887639620, im: 0.460538711 }, Complex { re: 0.886932119, im: 0.461899791 }, Complex { re: 0.886222530, im: 0.463259784 }, Complex { re: 0.885510856, im: 0.464618686 },
  Complex { re: 0.884797098, im: 0.465976496 }, Complex { re: 0.884081259, im: 0.467333209 }, Complex { re: 0.883363339, im: 0.468688822 }, Complex { re: 0.882643340, im: 0.470043332 },
  Complex { re: 0.881921264, im: 0.471396737 }, Complex { re: 0.881197113, im: 0.472749032 }, Complex { re: 0.880470889, im: 0.474100215 }, Complex { re: 0.879742593, im: 0.475450282 },
  Complex { re: 0.879012226, im: 0.476799230 }, Complex { re: 0.878279792, im: 0.478147056 }, Complex { re: 0.877545290, im: 0.479493758 }, Complex { re: 0.876808724, im: 0.480839331 },
  Complex { re: 0.876070094, im: 0.482183772 }, Complex { re: 0.875329403, im: 0.483527079 }, Complex { re: 0.874586652, im: 0.484869248 }, Complex { re: 0.873841843, im: 0.486210276 },
  Complex { re: 0.873094978, im: 0.487550160 }, Complex { re: 0.872346059, im: 0.488888897 }, Complex { re: 0.871595087, im: 0.490226483 }, Complex { re: 0.870842063, im: 0.491562916 },
  Complex { re: 0.870086991, im: 0.492898192 }, Complex { re: 0.869329871, im: 0.494232309 }, Complex { re: 0.868570706, im: 0.495565262 }, Complex { re: 0.867809497, im: 0.496897049 },
  Complex { re: 0.867046246, im: 0.498227667 }, Complex { re: 0.866280954, im: 0.499557113 }, Complex { re: 0.865513624, im: 0.500885383 }, Complex { re: 0.864744258, im: 0.502212474 },
  Complex { re: 0.863972856, im: 0.503538384 }, Complex { re: 0.863199422, im: 0.504863109 }, Complex { re: 0.862423956, im: 0.506186645 }, Complex { re: 0.861646461, im: 0.507508991 },
  Complex { re: 0.860866939, im: 0.508830143 }, Complex { re: 0.860085390, im: 0.510150097 }, Complex { re: 0.859301818, im: 0.511468850 }, Complex { re: 0.858516224, im: 0.512786401 },
  Complex { re: 0.857728610, im: 0.514102744 }, Complex { re: 0.856938977, im: 0.515417878 }, Complex { re: 0.856147328, im: 0.516731799 }, Complex { re: 0.855353665, im: 0.518044504 },
  Complex { re: 0.854557988, im: 0.519355990 }, Complex { re: 0.853760301, im: 0.520666254 }, Complex { re: 0.852960605, im: 0.521975293 }, Complex { re: 0.852158902, im: 0.523283103 },
  Complex { re: 0.851355193, im: 0.524589683 }, Complex { re: 0.850549481, im: 0.525895027 }, Complex { re: 0.849741768, im: 0.527199135 }, Complex { re: 0.848932055, im: 0.528502002 },
  Complex { re: 0.848120345, im: 0.529803625 }, Complex { re: 0.847306639, im: 0.531104001 }, Complex { re: 0.846490939, im: 0.532403128 }, Complex { re: 0.845673247, im: 0.533701002 },
  Complex { re: 0.844853565, im: 0.534997620 }, Complex { re: 0.844031895, im: 0.536292979 }, Complex { re: 0.843208240, im: 0.537587076 }, Complex { re: 0.842382600, im: 0.538879909 },
  Complex { re: 0.841554977, im: 0.540171473 }, Complex { re: 0.840725375, im: 0.541461766 }, Complex { re: 0.839893794, im: 0.542750785 }, Complex { re: 0.839060237, im: 0.544038527 },
  Complex { re: 0.838224706, im: 0.545324988 }, Complex { re: 0.837387202, im: 0.546610167 }, Complex { re: 0.836547727, im: 0.547894059 }, Complex { re: 0.835706284, im: 0.549176662 },
  Complex { re: 0.834862875, im: 0.550457973 }, Complex { re: 0.834017501, im: 0.551737988 }, Complex { re: 0.833170165, im: 0.553016706 }, Complex { re: 0.832320868, im: 0.554294121 },
  Complex { re: 0.831469612, im: 0.555570233 }, Complex { re: 0.830616400, im: 0.556845037 }, Complex { re: 0.829761234, im: 0.558118531 }, Complex { re: 0.828904115, im: 0.559390712 },
  Complex { re: 0.828045045, im: 0.560661576 }, Complex { re: 0.827184027, im: 0.561931121 }, Complex { re: 0.826321063, im: 0.563199344 }, Complex { re: 0.825456154, im: 0.564466242 },
  Complex { re: 0.824589303, im: 0.565731811 }, Complex { re: 0.823720511, im: 0.566996049 }, Complex { re: 0.822849781, im: 0.568258953 }, Complex { re: 0.821977115, im: 0.569520519 },
  Complex { re: 0.821102515, im: 0.570780746 }, Complex { re: 0.820225983, im: 0.572039629 }, Complex { re: 0.819347520, im: 0.573297167 }, Complex { re: 0.818467130, im: 0.574553355 },
  Complex { re: 0.817584813, im: 0.575808191 }, Complex { re: 0.816700573, im: 0.577061673 }, Complex { re: 0.815814411, im: 0.578313796 }, Complex { re: 0.814926329, im: 0.579564559 },
  Complex { re: 0.814036330, im: 0.580813958 }, Complex { re: 0.813144415, im: 0.582061990 }, Complex { re: 0.812250587, im: 0.583308653 }, Complex { re: 0.811354847, im: 0.584553943 },
  Complex { re: 0.810457198, im: 0.585797857 }, Complex { re: 0.809557642, im: 0.587040394 }, Complex { re: 0.808656182, im: 0.588281548 }, Complex { re: 0.807752818, im: 0.589521319 },
  Complex { re: 0.806847554, im: 0.590759702 }, Complex { re: 0.805940391, im: 0.591996695 }, Complex { re: 0.805031331, im: 0.593232295 }, Complex { re: 0.804120377, im: 0.594466499 },
  Complex { re: 0.803207531, im: 0.595699304 }, Complex { re: 0.802292796, im: 0.596930708 }, Complex { re: 0.801376172, im: 0.598160707 }, Complex { re: 0.800457662, im: 0.599389298 },
  Complex { re: 0.799537269, im: 0.600616479 }, Complex { re: 0.798614995, im: 0.601842247 }, Complex { re: 0.797690841, im: 0.603066599 }, Complex { re: 0.796764810, im: 0.604289531 },
  Complex { re: 0.795836905, im: 0.605511041 }, Complex { re: 0.794907126, im: 0.606731127 }, Complex { re: 0.793975478, im: 0.607949785 }, Complex { re: 0.793041960, im: 0.609167012 },
  Complex { re: 0.792106577, im: 0.610382806 }, Complex { re: 0.791169330, im: 0.611597164 }, Complex { re: 0.790230221, im: 0.612810082 }, Complex { re: 0.789289253, im: 0.614021559 },
  Complex { re: 0.788346428, im: 0.615231591 }, Complex { re: 0.787401747, im: 0.616440175 }, Complex { re: 0.786455214, im: 0.617647308 }, Complex { re: 0.785506830, im: 0.618852988 },
  Complex { re: 0.784556597, im: 0.620057212 }, Complex { re: 0.783604519, im: 0.621259977 }, Complex { re: 0.782650596, im: 0.622461279 }, Complex { re: 0.781694832, im: 0.623661118 },
  Complex { re: 0.780737229, im: 0.624859488 }, Complex { re: 0.779777788, im: 0.626056388 }, Complex { re: 0.778816512, im: 0.627251815 }, Complex { re: 0.777853404, im: 0.628445767 },
  Complex { re: 0.776888466, im: 0.629638239 }, Complex { re: 0.775921699, im: 0.630829230 }, Complex { re: 0.774953107, im: 0.632018736 }, Complex { re: 0.773982691, im: 0.633206755 },
  Complex { re: 0.773010453, im: 0.634393284 }, Complex { re: 0.772036397, im: 0.635578320 }, Complex { re: 0.771060524, im: 0.636761861 }, Complex { re: 0.770082837, im: 0.637943904 },
  Complex { re: 0.769103338, im: 0.639124445 }, Complex { re: 0.768122029, im: 0.640303482 }, Complex { re: 0.767138912, im: 0.641481013 }, Complex { re: 0.766153990, im: 0.642657034 },
  Complex { re: 0.765167266, im: 0.643831543 }, Complex { re: 0.764178741, im: 0.645004537 }, Complex { re: 0.763188417, im: 0.646176013 }, Complex { re: 0.762196298, im: 0.647345969 },
  Complex { re: 0.761202385, im: 0.648514401 }, Complex { re: 0.760206682, im: 0.649681307 }, Complex { re: 0.759209189, im: 0.650846685 }, Complex { re: 0.758209910, im: 0.652010531 },
  Complex { re: 0.757208847, im: 0.653172843 }, Complex { re: 0.756206001, im: 0.654333618 }, Complex { re: 0.755201377, im: 0.655492853 }, Complex { re: 0.754194975, im: 0.656650546 },
  Complex { re: 0.753186799, im: 0.657806693 }, Complex { re: 0.752176850, im: 0.658961293 }, Complex { re: 0.751165132, im: 0.660114342 }, Complex { re: 0.750151646, im: 0.661265838 },
  Complex { re: 0.749136395, im: 0.662415778 }, Complex { re: 0.748119380, im: 0.663564159 }, Complex { re: 0.747100606, im: 0.664710978 }, Complex { re: 0.746080074, im: 0.665856234 },
  Complex { re: 0.745057785, im: 0.666999922 }, Complex { re: 0.744033744, im: 0.668142041 }, Complex { re: 0.743007952, im: 0.669282588 }, Complex { re: 0.741980412, im: 0.670421560 },
  Complex { re: 0.740951125, im: 0.671558955 }, Complex { re: 0.739920095, im: 0.672694769 }, Complex { re: 0.738887324, im: 0.673829000 }, Complex { re: 0.737852815, im: 0.674961646 },
  Complex { re: 0.736816569, im: 0.676092704 }, Complex { re: 0.735778589, im: 0.677222170 }, Complex { re: 0.734738878, im: 0.678350043 }, Complex { re: 0.733697438, im: 0.679476320 },
  Complex { re: 0.732654272, im: 0.680600998 }, Complex { re: 0.731609381, im: 0.681724074 }, Complex { re: 0.730562769, im: 0.682845546 }, Complex { re: 0.729514438, im: 0.683965412 },
  Complex { re: 0.728464390, im: 0.685083668 }, Complex { re: 0.727412629, im: 0.686200312 }, Complex { re: 0.726359155, im: 0.687315341 }, Complex { re: 0.725303972, im: 0.688428753 },
  Complex { re: 0.724247083, im: 0.689540545 }, Complex { re: 0.723188489, im: 0.690650714 }, Complex { re: 0.722128194, im: 0.691759258 }, Complex { re: 0.721066199, im: 0.692866175 },
  Complex { re: 0.720002508, im: 0.693971461 }, Complex { re: 0.718937122, im: 0.695075114 }, Complex { re: 0.717870045, im: 0.696177131 }, Complex { re: 0.716801279, im: 0.697277511 },
  Complex { re: 0.715730825, im: 0.698376249 }, Complex { re: 0.714658688, im: 0.699473345 }, Complex { re: 0.713584869, im: 0.700568794 }, Complex { re: 0.712509371, im: 0.701662595 },
  Complex { re: 0.711432196, im: 0.702754744 }, Complex { re: 0.710353347, im: 0.703845241 }, Complex { re: 0.709272826, im: 0.704934080 }, Complex { re: 0.708190637, im: 0.706021261 },
  Complex { re: 0.707106781, im: 0.707106781 },
];

//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! FPE pre-echo temporal masking.
//!
//! **Current state (M6, OD-27 seam cleanup):** the kernel is implemented in
//! [`super::thresholds::FpePreEchoState`] (`control`, `reset_for_transition`,
//! `set_enabled`) and driven by `thresholds::preecho_control_f` inside
//! [`super::thresholds::advance_thresholds_f`]. The persistent per-channel
//! fraction state lives in [`super::FpeChannel::preecho`] and the nm1/m_nm1/
//! calc_pre_echo readout is consumed by [`super::output::assemble_channel_f`]
//! (`docs/fpe/05` §6.5). Attack detection (block switching) is reused
//! unchanged (`docs/fpe/03` §4.8).
//!
//! This module is kept as the roadmap-named home and intentionally contains
//! no code; `thresholds.rs` owns the kernel.
//!
//! Upstream: `pre_echo_control.cpp:106-176` (`FDKaacEnc_InitPreEchoControl`,
//! `FDKaacEnc_PreEchoControl`), resets `psy_main.cpp:975-985/996-1006`.
//! Q31 mirror (read-only): `thresholds.rs:184-267`.

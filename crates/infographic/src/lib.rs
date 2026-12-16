//! Infographic generator module for VectorCraft (plans/PRD.md v0.6).
//!
//! Fase 0 was the scaffold + SVG gate. Fase 1 adds the data side: tabular
//! sources (csv/tsv/xlsx import with type inference, see [`data`]), the
//! pivot engine with column-keyed related filters (see [`pivot`]). Table and
//! chart objects (Fases 2–3) will render from a [`pivot::PivotQuery`] plus a
//! design, never from a data snapshot. Keeping the logic in its own crate
//! keeps the upstream diff minimal: only the panel wiring in
//! `crates/ui-egui` touches existing files, so `git merge upstream/main`
//! stays clean.
//!
//! Layer note: registered at L4 in `xtask/src/layers.rs` (same band as
//! `tools`, below `engine` L5). It may depend on L0-L3 crates (color, doc,
//! svg, ...) but never on egui/eframe/winit/rfd, which are L6-only.
#![forbid(unsafe_code)]
#![doc(test(attr(forbid(unsafe_code))))]

pub mod data;
pub mod pivot;

/// PRD version this module was created against.
pub const PRD_VERSION: &str = "0.6";

/// Implementation stage marker. Fase 1 = data & pivot (import csv/tsv/xlsx,
/// pivot engine, column-keyed filters); the panel's Pivot page uses this so
/// a placeholder is never mistaken for a working feature (AGENTS.md rule 15).
pub const PHASE: u32 = 1;

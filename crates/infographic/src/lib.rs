//! Infographic generator module for VectorCraft (plans/PRD.md v0.6).
//!
//! Fase 0 scaffold: this crate is intentionally empty of behaviour. Later
//! phases add the tabular model here — sources (csv/xlsx), pivot queries,
//! related filters keyed by column name, and table/chart objects rendered
//! from query + design (see `plans/`). Keeping the logic in its own crate
//! keeps the upstream diff minimal: only the panel wiring in
//! `crates/ui-egui` touches existing files, so
//! `git merge upstream/main` stays clean.
//!
//! Layer note: registered at L4 in `xtask/src/layers.rs` (same band as
//! `tools`, below `engine` L5). It may depend on L0-L3 crates (color, doc,
//! svg, ...) but never on egui/eframe/winit/rfd, which are L6-only.
#![forbid(unsafe_code)]
#![doc(test(attr(forbid(unsafe_code))))]

/// PRD version this scaffold was created against.
pub const PRD_VERSION: &str = "0.6";

/// Implementation stage marker. Fase 0 = scaffold + SVG gate only; no data,
/// pivot or canvas behaviour yet. The panel shows this so a placeholder is
/// never mistaken for a working feature (AGENTS.md rule 15).
pub const PHASE: u32 = 0;

Fase 0 of the infographic module (plans/PRD.md v0.6): new crate
`vectorcraft-infographic` (`crates/infographic/`, layer L4 in
`xtask/src/layers.rs`), registered without editing the workspace root
`Cargo.toml` (the `crates/*` glob picks it up). A placeholder Infographic
panel (`crates/ui-egui/src/panels/infographic.rs`) is wired through
`panels.rs`, `state.rs` `ICON_PANELS`, and the Window menu in
`menus/tree.rs`; it changes no engine state and says so on screen
(AGENTS.md rule 15). The Fase-0 SVG gate passes: three original CC0
illustration fixtures (`crates/infographic/tests/fixtures/`) import
headlessly via `vectorcraft_svg::import_with_report` with paths, groups,
live text, gradients, pattern, clip and symbol instances intact and zero
warnings (record: `plans/fase-0-svg-gate.md`, harness:
`crates/infographic/tests/svg_gate.rs`).

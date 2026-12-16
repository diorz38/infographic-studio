//! Infographic panel (Window › Infographic / `window.panel {panel: "infographic"}`):
//! Fase 0 placeholder for the infographic generator module (plans/PRD.md v0.6).
//!
//! This is scaffolding only: it draws no engine state and changes nothing.
//! It exists so the module has a visible home that can grow into the Pivot
//! and Infographic pages without touching upstream structure. Per AGENTS.md
//! rule 15 it says plainly that it is a placeholder, not a working feature.

use craft::ui::contract::Show as _;
use craft::ui::display::{Shade, Text};
use craft::ui::style::TypeRole;
use egui::Ui;

use crate::VectorcraftApp;

pub const ID: &str = "infographic";

pub fn show(_app: &mut VectorcraftApp, ui: &mut Ui) {
    Text::new(tl!("Infographic")).role(TypeRole::Heading).show(ui);
    Text::new(tl!("Fase 0 scaffold — panel placeholder (PRD v0.6).")).shade(Shade::Muted).show(ui);
    Text::new(tl!(
        "Data import, pivot, linked filters and table/chart objects arrive in later phases. This panel intentionally does not read or change the document yet."
    ))
    .show(ui);
    Text::new(format!("vectorcraft-infographic · PRD v{} · phase {}", vectorcraft_infographic::PRD_VERSION, vectorcraft_infographic::PHASE))
        .shade(Shade::Muted)
        .show(ui);
}

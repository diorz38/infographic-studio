//! Fase-0 SVG gate (plans/fase-0-scaffold.md task 5): import three original
//! CC0 illustration samples headlessly and record what survives.
//!
//! The test asserts the gate contract — import succeeds, art exists, bounds
//! are sane, groups/paths/text/kinds are present, and solid colours are not
//! silently flattened away. Warnings are printed (run with `--nocapture`)
//! because they are the gate input: unsupported SVG features become
//! warnings here. The full feature-by-feature record lives in
//! `plans/fase-0-svg-gate.md`.

use vectorcraft_color::Paint;
use vectorcraft_doc::{Document, Node, NodeKind};

#[derive(Default)]
struct Counts {
    total: usize,
    paths: usize,
    groups: usize,
    layers: usize,
    texts: usize,
    images: usize,
    symbols: usize,
    others: usize,
    solid_paints: usize,
    gradient_paints: usize,
    pattern_paints: usize,
    names: Vec<String>,
}

fn walk(node: &Node, c: &mut Counts) {
    c.total += 1;
    if let Some(name) = &node.name {
        c.names.push(name.clone());
    }
    for item in &node.appearance.items {
        match item.paint() {
            Paint::Solid { .. } => c.solid_paints += 1,
            Paint::Gradient(_) => c.gradient_paints += 1,
            Paint::Pattern { .. } => c.pattern_paints += 1,
            Paint::None => {}
        }
    }
    match &node.kind {
        NodeKind::Layer { children, .. } => {
            c.layers += 1;
            for ch in children {
                walk(ch, c);
            }
        }
        NodeKind::Group { children, .. } => {
            c.groups += 1;
            for ch in children {
                walk(ch, c);
            }
        }
        NodeKind::Path { .. } => c.paths += 1,
        NodeKind::Compound { children, .. } => {
            c.others += 1;
            for ch in children {
                walk(ch, c);
            }
        }
        NodeKind::Text(_) => c.texts += 1,
        NodeKind::Image(_) => c.images += 1,
        NodeKind::SymbolInstance { .. } => c.symbols += 1,
        _ => c.others += 1,
    }
}

fn count_doc(doc: &Document) -> Counts {
    let mut c = Counts::default();
    for layer in &doc.layers {
        walk(layer, &mut c);
    }
    c
}

fn import_fixture(name: &str) -> Option<(Document, Vec<String>, Counts)> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
    let text = std::fs::read_to_string(format!("{path}{name}")).ok()?;
    let (doc, warnings) = vectorcraft_svg::import_with_report(&text).ok()?;
    let counts = count_doc(&doc);
    Some((doc, warnings, counts))
}

fn check(name: &str) -> Option<(Document, Vec<String>, Counts)> {
    let (doc, warnings, c) = import_fixture(name)?;
    println!(
        "\n=== {name} ===\nnodes={} paths={} groups={} layers={} texts={} images={} symbols={} others={}\nsolid={} gradient={} pattern={}\nnames={:?}\nwarnings={} {:?}",
        c.total,
        c.paths,
        c.groups,
        c.layers,
        c.texts,
        c.images,
        c.symbols,
        c.others,
        c.solid_paints,
        c.gradient_paints,
        c.pattern_paints,
        c.names,
        warnings.len(),
        warnings
    );
    let bounds = doc.art_bounds()?;
    println!(
        "bounds: x0={:.2} y0={:.2} x1={:.2} y1={:.2} w={:.2} h={:.2}",
        bounds.x0,
        bounds.y0,
        bounds.x1,
        bounds.y1,
        bounds.x1 - bounds.x0,
        bounds.y1 - bounds.y0
    );
    assert!(c.total > 0, "{name}: no nodes");
    assert!(c.paths > 0, "{name}: no paths survived");
    assert!(bounds.x1 > bounds.x0 && bounds.y1 > bounds.y0, "{name}: degenerate bounds");
    assert!(c.solid_paints + c.gradient_paints + c.pattern_paints > 0, "{name}: all paints lost");
    Some((doc, warnings, c))
}

#[test]
fn gate_basic_shapes_groups_transforms_gradient_text() {
    let result = check("sample-basic.svg");
    assert!(result.is_some(), "basic sample imports");
    let Some((_doc, warnings, c)) = result else { return };
    println!("basic warnings: {warnings:?}");
    assert!(c.groups >= 1, "basic: landscape/house groups preserved");
    assert!(c.texts >= 1, "basic: <text> survives as live text");
    assert!(c.gradient_paints >= 1, "basic: linear/radial gradient survives");
    assert!(c.solid_paints >= 3, "basic: solid colours survive");
}

#[test]
fn gate_advanced_clip_mask_pattern() {
    let result = check("sample-advanced.svg");
    assert!(result.is_some(), "advanced sample imports");
    let Some((_doc, warnings, c)) = result else { return };
    println!("advanced warnings: {warnings:?}");
    assert!(c.paths >= 3, "advanced: paths survive");
    // clip/mask/pattern may surface as groups, effects, patterns or
    // warnings; the counts above plus the printed warnings are the record.
}

#[test]
fn gate_icon_symbol_evenodd() {
    let result = check("sample-icon.svg");
    assert!(result.is_some(), "icon sample imports");
    let Some((_doc, warnings, c)) = result else { return };
    println!("icon warnings: {warnings:?}");
    assert!(c.paths >= 2, "icon: donut/card paths survive");
    assert!(c.texts >= 1, "icon: KPI text survives");
}

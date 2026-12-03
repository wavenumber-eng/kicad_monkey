# Practical Rust Cookbook

Four focused, API-verified recipes for embedding `kicad-monkey-core`, `kicad-monkey-fab`, and `kicad-monkey-svg` in Rust applications. Every type, method, and field below matches the current workspace crates directly.

---

## 1. Parse a `.kicad_pcb` with `PcbView::parse` and Inspect Footprints, Pads, Nets & Stackup

`PcbView::parse` indexes top-level forms directly over `&str` without cloning untouched S-expressions, exposing lazy typed iterators for footprints, pads, nets, segments, vias, zones, and board stackup:

```rust
use kicad_monkey_core::{PcbLimits, PcbView};
use std::path::Path;

pub fn inspect_board(pcb_path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let source = std::fs::read_to_string(pcb_path)?;
    let view = PcbView::parse(&source, PcbLimits::default())?;

    let meta = view.metadata()?;
    let counts = view.counts();
    println!(
        "KiCad PCB v{} ({}) | Thickness: {:.2} mm | Footprints: {} | Nets: {}",
        meta.version, meta.generator, meta.thickness, counts.footprints, counts.nets,
    );

    // Physical stackup (when present under `(setup (stackup ...))`)
    if let Some(setup) = view.setup()?
        && let Some(stackup) = setup.stackup
    {
        println!("Finish: {} | Stackup rows: {}", stackup.copper_finish, stackup.layers.len());
        for row in &stackup.layers {
            println!("  - {:<12} {:<12} {:.3} mm", row.name, row.type_name, row.thickness);
        }
    }

    // Nets
    let mut net_count = 0usize;
    for net in view.nets() {
        let net = net?;
        if !net.name.is_empty() {
            net_count += 1;
        }
    }
    println!("Named nets: {net_count}");

    // Footprints and pads
    for fp in view.footprints() {
        let fp = fp?;
        println!(
            "  {} = {} ({}) on {}",
            fp.reference.as_deref().unwrap_or("?"),
            fp.value.as_deref().unwrap_or(""),
            fp.library_link,
            fp.layer.as_deref().unwrap_or("?"),
        );
    }

    let smd_pads = view
        .pads()
        .filter_map(Result::ok)
        .filter(|pad| pad.kind == "smd")
        .count();
    println!("SMD pads: {smd_pads}");
    Ok(())
}
```

KiCad 11 board additions are available on `PcbView` through the same lazy iterators: `.constraints()`, `.footprint_constraints()`, `.net_chains()`, `.extruded_models()`, `.stackup_tables()`, `.drill_charts()`, `.drill_maps()`, and `.footprint_transforms()`.

---

## 2. Lossless Byte-Range Editing Without Disturbing Untouched KiCad 10/11 Syntax

Because KiCad evolves across minor releases, rewriting an entire `.kicad_pcb` or `.kicad_mod` from an AST risks reformatting comments or dropping new KiCad 10/11 tokens. `kicad-monkey-core` edits files via **byte-range patches** so every untouched byte stays identical:

```rust
use kicad_monkey_core::sexpr::{Patch, apply_patches};
use kicad_monkey_core::{FootprintLimits, FootprintView, PcbDocument, PcbLimits};
use std::borrow::Cow;

/// 1. High-level board & footprint property edits (auto-reparsed before commit)
pub fn update_properties(
    pcb_source: String,
    mod_source: &str,
) -> Result<(String, String), Box<dyn std::error::Error>> {
    let mut doc = PcbDocument::parse(pcb_source, PcbLimits::default())?;
    doc.upsert_property("Revision", "RevC")?;

    let fp_view = FootprintView::parse(mod_source, FootprintLimits::default())?;
    let fp_edit = fp_view.set_property("MPN", "RC0402FR-0710KL", usize::MAX)?;
    Ok((doc.into_source(), fp_edit.source))
}

/// 2. Low-level byte-range Patch over any indexed `source_range`
pub fn rename_net_losslessly(
    pcb_source: &str,
    old_name: &str,
    new_name: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let view = kicad_monkey_core::PcbView::parse(pcb_source, PcbLimits::default())?;
    let mut patches = Vec::new();
    for net in view.nets() {
        let net = net?;
        if net.name == old_name {
            patches.push(Patch {
                start_offset: net.source_range.start,
                end_offset: net.source_range.end,
                replacement: Cow::Owned(format!("(net {} \"{new_name}\")", net.code)),
            });
        }
    }
    Ok(apply_patches(pcb_source, &patches)?)
}
```

Every byte outside `patch.start_offset..patch.end_offset` — including unrecognized future syntax, embedded 3D models, and existing indentation — stays untouched byte-for-byte.

---

## 3. Emit Gerber X2, NC Drill, IPC-2581B & Micro-STEP with `kicad-monkey-fab`

Load a `.kicad_pcb` once into `KiCadFab` to share a single normalized whole-nanometre `FabViewData` across all manufacturing writers and virtual fab layers:

```rust
use kicad_monkey_fab::{FabAllOptions, KiCadFab};
use std::path::Path;

pub fn build_fab_release(pcb_path: &Path, out_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let fab = KiCadFab::from_pcb_file(pcb_path)?;

    let output = fab.write_all(
        out_dir,
        &FabAllOptions {
            gerbers: true,
            drill: true,
            ipc2581: true,
            micro_step: true,
            pnp: true,
            bom: true,
            svg: true,
            virtual_layers: vec![
                "CUTOUTS".into(),
                "PIN1_TOP".into(),
                "DIODES_TOP".into(),
                "ASSEMBLY_OUTLINES_TOP".into(),
                "ASSEMBLY_DESIGNATORS_TOP".into(),
            ],
            ..FabAllOptions::default()
        },
    )?;

    println!("Wrote {} fabrication file(s) to {}", output.files.len(), out_dir.display());
    Ok(())
}
```

Need in-memory bytes instead of disk writes (for an HTTP API or archive builder)? Call `fab.to_gerbers(&GerberOptions::default())`, `fab.to_nc_drill(&DrillOptions::default())`, `fab.to_ipc2581()`, and `fab.to_micro_step()` directly.

---

## 4. Direct Typed SVG Rendering (`kicad-monkey-svg`) for Boards, Footprints, Symbols & Schematics

`kicad-monkey-svg` turns Plotter IR documents straight from `kicad-monkey-core` into reproducible SVG strings — no JSON round-trip, no browser, and no `kicad-cli`:

```rust
use kicad_monkey_core::{
    BoardPlotContractLimits, BoardPlotLimits, FootprintPlotLimits, PlotDocumentMetadata,
    SchematicPlotContext, board_plot_document, footprint_plot_document,
    project_board_plot_document_a0, project_footprint_plot_document_a0,
    project_schematic_plot_document_a0, project_symbol_plot_document_a0,
    schematic_plot_document, symbol_plot_document,
};
use kicad_monkey_svg::{
    SvgFitOptions, ValidatedSvgRenderContextA1, ViewportPolicy, render_board_document_svg,
    render_footprint_svg, render_schematic_svg, render_symbol_svg,
};

fn fit_1mm() -> ViewportPolicy {
    ViewportPolicy::Fit(SvgFitOptions {
        padding_nm: 1_000_000,
        min_extent_nm: 1_000_000,
        fallback: None,
    })
}

/// 1. Full PCB board (.kicad_pcb)
pub fn board_to_svg(pcb_source: &str) -> Result<String, Box<dyn std::error::Error>> {
    let plot_doc = board_plot_document(pcb_source, BoardPlotLimits::default())?;
    let contract = project_board_plot_document_a0(
        plot_doc,
        None,
        "board".to_owned(),
        BoardPlotContractLimits::default(),
    )?;
    let rendered =
        render_board_document_svg(&contract, fit_1mm(), &ValidatedSvgRenderContextA1::defaults())?;
    Ok(rendered.svg)
}

/// 2. Standalone footprint (.kicad_mod)
pub fn footprint_to_svg(mod_source: &str) -> Result<String, Box<dyn std::error::Error>> {
    let plot_doc = footprint_plot_document(mod_source, FootprintPlotLimits::default())?;
    let contract = project_footprint_plot_document_a0(
        plot_doc,
        PlotDocumentMetadata {
            document_id: "R_0402".to_owned(),
            source_path: None,
        },
    )?;
    let rendered = render_footprint_svg(&contract, fit_1mm(), &ValidatedSvgRenderContextA1::defaults())?;
    Ok(rendered.svg)
}

/// 3. Library symbol (.kicad_sym)
pub fn symbol_to_svg(sym_lib_source: &str, symbol_name: &str) -> Result<String, Box<dyn std::error::Error>> {
    let plot_doc = symbol_plot_document(sym_lib_source, symbol_name, None, 1)?;
    let contract = project_symbol_plot_document_a0(
        plot_doc,
        PlotDocumentMetadata {
            document_id: symbol_name.to_owned(),
            source_path: None,
        },
    )?;
    let rendered = render_symbol_svg(&contract, fit_1mm(), &ValidatedSvgRenderContextA1::defaults())?;
    Ok(rendered.svg)
}

/// 4. Schematic page (.kicad_sch)
pub fn schematic_to_svg(sch_source: &str) -> Result<String, Box<dyn std::error::Error>> {
    let plot_doc = schematic_plot_document(sch_source, &SchematicPlotContext::default())?;
    let contract = project_schematic_plot_document_a0(&plot_doc)?;
    let rendered = render_schematic_svg(&contract, fit_1mm(), &ValidatedSvgRenderContextA1::defaults())?;
    Ok(rendered.svg)
}
```

Inspect `rendered.metrics`, `rendered.visible_bounds`, and `rendered.warnings` on every returned `SvgArtifact` to audit work budgets and viewport bounds in CI.

---

## Related

- [Rust Workspace Overview](index.md) — dependency DAG and workspace build commands.
- [Crate-by-Crate Reference](crates.md) — full entry points for all 6 crates.
- [Fabrication & Virtual Layers (`kicad-monkey-fab`)](fab.md) — `FabViewData`, virtual layers, and `vdoc` baking.
- [Native Rust CLI (`k3`) Guide](../cli/k3.md) — ready-to-run CLI workflows built on these crates.

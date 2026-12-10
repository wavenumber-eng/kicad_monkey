//! IPC-2581 Rev B (`.cvg`) single-file manufacturing archive writer.

use crate::FabViewData;
use crate::geom::{
    AreaShape, CoordNm, FabLayer, FabLayerItems, FabProfile, LayerRole, LayerSide, Placement2D,
    Ring2D, StrokePath,
};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Render a complete IPC-2581 Rev B XML document for `view`.
#[must_use]
pub fn write_ipc2581(view: &FabViewData) -> String {
    let mut out = String::with_capacity(16_384);
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<IPC-2581 revision=\"B\" xmlns=\"http://webstds.ipc.org/2581\">\n");
    write_content_section(&mut out, view);
    write_logistic_and_history(&mut out, view);
    write_bom_section(&mut out, view);
    write_ecad_section(&mut out, view);
    out.push_str("</IPC-2581>\n");
    out
}

fn write_content_section(out: &mut String, view: &FabViewData) {
    let name = xml_escape(&view.name);
    let _ = writeln!(out, "  <Content roleRef=\"Owner\">");
    let _ = writeln!(out, "    <FunctionMode mode=\"FULL\" level=\"1\"/>");
    let _ = writeln!(out, "    <StepRef name=\"{name}\"/>");
    for layer in &view.layers {
        let _ = writeln!(out, "    <LayerRef name=\"{}\"/>", xml_escape(&layer.key));
    }
    let _ = writeln!(out, "    <BomRef name=\"BOM\"/>");
    out.push_str("  </Content>\n");
}

fn write_logistic_and_history(out: &mut String, view: &FabViewData) {
    let name = xml_escape(&view.name);
    out.push_str("  <LogisticHeader>\n");
    out.push_str("    <Role id=\"Owner\" roleFunction=\"DESIGNER\"/>\n");
    out.push_str("    <Enterprise id=\"ENT1\" code=\"WN\" name=\"KiCad Monkey\"/>\n");
    out.push_str(
        "    <Person name=\"kicad-monkey-fab\" enterpriseRef=\"ENT1\" roleRef=\"Owner\"/>\n",
    );
    out.push_str("  </LogisticHeader>\n");
    let _ = writeln!(
        out,
        "  <HistoryRecord number=\"1\" origination=\"2026-01-01T00:00:00Z\" software=\"kicad-monkey-fab\" lastChange=\"2026-01-01T00:00:00Z\" comment=\"Generated for {name}\"/>"
    );
}

fn write_bom_section(out: &mut String, view: &FabViewData) {
    let mut grouped: BTreeMap<(String, String), Vec<(&str, &str)>> = BTreeMap::new();
    for comp in &view.components {
        if !comp.fitted || comp.exclude_from_bom || comp.board_only {
            continue;
        }
        grouped
            .entry((comp.value.clone(), comp.footprint.clone()))
            .or_default()
            .push((comp.designator.as_str(), comp.description.as_str()));
    }
    out.push_str("  <Bom name=\"BOM\">\n");
    out.push_str("    <BomHeader assembly=\"MAIN\" revision=\"1\"/>\n");
    for ((val, fp), refs) in grouped {
        let oem = xml_escape(&format!("{val}::{fp}"));
        let desc = xml_escape(refs.first().map_or("", |r| r.1));
        let _ = writeln!(
            out,
            "    <BomItem OEMDesignNumberRef=\"{oem}\" quantity=\"{}\" category=\"ELECTRICAL\" description=\"{desc}\">",
            refs.len()
        );
        for (des, _) in refs {
            let _ = writeln!(
                out,
                "      <RefDes name=\"{}\" populate=\"true\"/>",
                xml_escape(des)
            );
        }
        out.push_str("    </BomItem>\n");
    }
    out.push_str("  </Bom>\n");
}

fn write_ecad_section(out: &mut String, view: &FabViewData) {
    let step_name = xml_escape(&view.name);
    out.push_str("  <Ecad name=\"ECAD\">\n");
    out.push_str("    <CadHeader units=\"MILLIMETER\"/>\n");
    out.push_str("    <CadData>\n");
    for layer in &view.layers {
        let (fn_name, side_name) = ipc_layer_attrs(layer);
        let pol = if layer.positive {
            "POSITIVE"
        } else {
            "NEGATIVE"
        };
        let _ = writeln!(
            out,
            "      <Layer name=\"{}\" layerFunction=\"{fn_name}\" side=\"{side_name}\" polarity=\"{pol}\"/>",
            xml_escape(&layer.key)
        );
    }
    write_stackup(out, view);
    let _ = writeln!(out, "      <Step name=\"{step_name}\">");
    if let Some(profile) = view.profile.as_ref() {
        write_profile(out, profile);
    }
    write_components(out, view);
    for layer in &view.layers {
        if let Some(items) = view.layers_items.get(&layer.key)
            && !items.is_empty()
        {
            write_layer_features(out, &layer.key, items);
        }
    }
    write_drill_features(out, view);
    out.push_str("      </Step>\n");
    out.push_str("    </CadData>\n");
    out.push_str("  </Ecad>\n");
}

fn write_stackup(out: &mut String, view: &FabViewData) {
    let total_mm = view.thickness_nm as f64 / 1e6;
    let _ = writeln!(
        out,
        "      <Stackup name=\"PRIMARY\" overallThickness=\"{total_mm:.4}\" tolPlus=\"0.1\" tolMinus=\"0.1\" whereMeasured=\"METAL\">"
    );
    let _ = writeln!(
        out,
        "        <StackupGroup name=\"GROUP1\" thickness=\"{total_mm:.4}\" tolPlus=\"0.1\" tolMinus=\"0.1\">"
    );
    for (idx, row) in view.stackup.iter().enumerate() {
        let lref = row.layer_key.as_deref().unwrap_or(row.name.as_str());
        let _ = writeln!(
            out,
            "          <StackupLayer layerOrGroupRef=\"{}\" thickness=\"{:.4}\" sequence=\"{}\"/>",
            xml_escape(lref),
            row.thickness_nm as f64 / 1e6,
            idx + 1
        );
    }
    out.push_str("        </StackupGroup>\n");
    out.push_str("      </Stackup>\n");
}

fn write_profile(out: &mut String, profile: &FabProfile) {
    out.push_str("        <Profile>\n");
    write_polygon_xml(out, "          ", &profile.outer, Placement2D::identity());
    for cutout in &profile.cutouts {
        out.push_str("          <Cutout>\n");
        write_polygon_xml(out, "            ", cutout, Placement2D::identity());
        out.push_str("          </Cutout>\n");
    }
    out.push_str("        </Profile>\n");
}

fn write_components(out: &mut String, view: &FabViewData) {
    for comp in &view.components {
        if comp.board_only {
            continue;
        }
        let side = if comp.side == LayerSide::Bottom {
            "BOTTOM"
        } else {
            "TOP"
        };
        let _ = writeln!(
            out,
            "        <Component refDes=\"{}\" packageRef=\"{}\" part=\"{}\" layerRef=\"{side}\">",
            xml_escape(&comp.designator),
            xml_escape(&comp.footprint),
            xml_escape(&comp.value),
        );
        let _ = writeln!(
            out,
            "          <Xform rotation=\"{:.3}\"/>",
            comp.rotation_deg
        );
        let _ = writeln!(
            out,
            "          <Location x=\"{:.4}\" y=\"{:.4}\"/>",
            comp.center.x as f64 / 1e6,
            comp.center.y as f64 / 1e6
        );
        out.push_str("        </Component>\n");
    }
}

fn write_layer_features(out: &mut String, key: &str, items: &FabLayerItems) {
    let _ = writeln!(
        out,
        "        <LayerFeature layerRef=\"{}\">",
        xml_escape(key)
    );
    out.push_str("          <Set>\n");
    for area in &items.areas {
        match &area.shape {
            AreaShape::Region { outer, holes } => {
                if outer.flatten_polygon(24).len() < 3 {
                    continue;
                }
                out.push_str("            <Features>\n");
                if holes.is_empty() {
                    write_polygon_xml(out, "              ", outer, area.placement);
                } else {
                    out.push_str("              <Contour>\n");
                    write_ring_xml(out, "                ", "Polygon", outer, area.placement);
                    for hole in holes {
                        write_ring_xml(out, "                ", "Cutout", hole, area.placement);
                    }
                    out.push_str("              </Contour>\n");
                }
                out.push_str("            </Features>\n");
            }
            AreaShape::Disk { radius } if *radius > 0 => {
                let _ = writeln!(
                    out,
                    "            <Features><Location x=\"{:.4}\" y=\"{:.4}\"/><Circle diameter=\"{:.4}\"/></Features>",
                    area.placement.tx as f64 / 1e6,
                    area.placement.ty as f64 / 1e6,
                    (*radius as f64 * 2.0) / 1e6
                );
            }
            _ => {}
        }
    }
    for stroke in &items.strokes {
        let w = (stroke.width.max(10_000) as f64) / 1e6;
        match stroke.path {
            StrokePath::Line { start, end } => {
                let _ = writeln!(
                    out,
                    "            <Features><Line startX=\"{:.4}\" startY=\"{:.4}\" endX=\"{:.4}\" endY=\"{:.4}\"><LineDesc lineEnd=\"ROUND\" lineWidth=\"{w:.4}\"/></Line></Features>",
                    start.x as f64 / 1e6,
                    start.y as f64 / 1e6,
                    end.x as f64 / 1e6,
                    end.y as f64 / 1e6
                );
            }
            StrokePath::Arc {
                start,
                end,
                center,
                ccw,
                ..
            } => {
                let cw = if ccw { "false" } else { "true" };
                let _ = writeln!(
                    out,
                    "            <Features><Arc startX=\"{:.4}\" startY=\"{:.4}\" endX=\"{:.4}\" endY=\"{:.4}\" centerX=\"{:.4}\" centerY=\"{:.4}\" clockwise=\"{cw}\"><LineDesc lineEnd=\"ROUND\" lineWidth=\"{w:.4}\"/></Arc></Features>",
                    start.x as f64 / 1e6,
                    start.y as f64 / 1e6,
                    end.x as f64 / 1e6,
                    end.y as f64 / 1e6,
                    center.x as f64 / 1e6,
                    center.y as f64 / 1e6
                );
            }
            StrokePath::FullCircle { center, radius } => {
                let _ = writeln!(
                    out,
                    "            <Features><Circle diameter=\"{:.4}\"><LineDesc lineEnd=\"ROUND\" lineWidth=\"{w:.4}\"/><Location x=\"{:.4}\" y=\"{:.4}\"/></Circle></Features>",
                    (radius * 2) as f64 / 1e6,
                    center.x as f64 / 1e6,
                    center.y as f64 / 1e6
                );
            }
        }
    }
    for land in &items.lands {
        let _ = writeln!(
            out,
            "            <Pad><Location x=\"{:.4}\" y=\"{:.4}\"/><Xform rotation=\"{:.3}\"/>{}</Pad>",
            land.placement.tx as f64 / 1e6,
            land.placement.ty as f64 / 1e6,
            land.placement.angle_deg,
            ipc_pad_primitive(&land.shape)
        );
    }
    out.push_str("          </Set>\n");
    out.push_str("        </LayerFeature>\n");
}

fn write_drill_features(out: &mut String, view: &FabViewData) {
    if view.holes.is_empty() {
        return;
    }
    out.push_str("        <LayerFeature layerRef=\"DRILL\">\n");
    out.push_str("          <Set>\n");
    for hole in &view.holes {
        let status = if hole.plated { "PLATED" } else { "NONPLATED" };
        let _ = writeln!(
            out,
            "            <Hole name=\"{}\" diameter=\"{:.4}\" platingStatus=\"{status}\" plusTol=\"0.05\" minusTol=\"0.05\" x=\"{:.4}\" y=\"{:.4}\"/>",
            xml_escape(&hole.id),
            hole.diameter as f64 / 1e6,
            hole.center.x as f64 / 1e6,
            hole.center.y as f64 / 1e6
        );
    }
    out.push_str("          </Set>\n");
    out.push_str("        </LayerFeature>\n");
}

fn write_polygon_xml(out: &mut String, indent: &str, ring: &Ring2D, pl: Placement2D) {
    write_ring_xml(out, indent, "Polygon", ring, pl);
}

fn write_ring_xml(out: &mut String, indent: &str, tag: &str, ring: &Ring2D, pl: Placement2D) {
    let pts = ring.flatten_polygon(24);
    if pts.len() < 3 {
        return;
    }
    let first = pts[0];
    let f = pl.transform(first.x as f64, first.y as f64);
    let _ = writeln!(out, "{indent}<{tag}>");
    let _ = writeln!(
        out,
        "{indent}  <PolyBegin x=\"{:.4}\" y=\"{:.4}\"/>",
        f.x as f64 / 1e6,
        f.y as f64 / 1e6
    );
    for &pt in pts.iter().skip(1) {
        let p: CoordNm = pl.transform(pt.x as f64, pt.y as f64);
        let _ = writeln!(
            out,
            "{indent}  <PolyStepSegment x=\"{:.4}\" y=\"{:.4}\"/>",
            p.x as f64 / 1e6,
            p.y as f64 / 1e6
        );
    }
    let _ = writeln!(
        out,
        "{indent}  <PolyStepSegment x=\"{:.4}\" y=\"{:.4}\"/>",
        f.x as f64 / 1e6,
        f.y as f64 / 1e6
    );
    let _ = writeln!(out, "{indent}</{tag}>");
}

fn ipc_pad_primitive(shape: &AreaShape) -> String {
    match shape {
        AreaShape::Disk { radius } => {
            format!("<Circle diameter=\"{:.4}\"/>", (*radius * 2) as f64 / 1e6)
        }
        AreaShape::Rect { width, height } | AreaShape::Trapezoid { width, height, .. } => {
            format!(
                "<RectCenter width=\"{:.4}\" height=\"{:.4}\"/>",
                *width as f64 / 1e6,
                *height as f64 / 1e6
            )
        }
        AreaShape::Capsule { length, width } => {
            format!(
                "<Oval width=\"{:.4}\" height=\"{:.4}\"/>",
                *length as f64 / 1e6,
                *width as f64 / 1e6
            )
        }
        AreaShape::RoundedRect {
            width,
            height,
            radius,
        } => {
            format!(
                "<RectRound width=\"{:.4}\" height=\"{:.4}\" radius=\"{:.4}\"/>",
                *width as f64 / 1e6,
                *height as f64 / 1e6,
                *radius as f64 / 1e6
            )
        }
        AreaShape::ChamferedRect {
            width,
            height,
            chamfer,
            ..
        } => {
            format!(
                "<RectCham width=\"{:.4}\" height=\"{:.4}\" chamfer=\"{:.4}\"/>",
                *width as f64 / 1e6,
                *height as f64 / 1e6,
                *chamfer as f64 / 1e6
            )
        }
        AreaShape::Region { .. } => "<Circle diameter=\"0.2000\"/>".to_owned(),
    }
}

fn ipc_layer_attrs(layer: &FabLayer) -> (&'static str, &'static str) {
    let fn_name = match layer.role {
        LayerRole::Conductor => "CONDUCTOR",
        LayerRole::SolderMask => "SOLDERMASK",
        LayerRole::Paste => "SOLDERPASTE",
        LayerRole::Silkscreen => "SILKSCREEN",
        LayerRole::Profile => "BOARD_OUTLINE",
        LayerRole::Mechanical | LayerRole::Virtual => "DOCUMENT",
    };
    let side = match layer.side {
        LayerSide::Top => "TOP",
        LayerSide::Bottom => "BOTTOM",
        LayerSide::Internal => "INTERNAL",
        LayerSide::None => "NONE",
    };
    (fn_name, side)
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

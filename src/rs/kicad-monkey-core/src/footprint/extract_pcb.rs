//! Standalone footprint extraction from KiCad `.kicad_pcb` board documents,
//! including placement/net/render_cache stripping, board-to-local zone transform,
//! un-rotation, and `B.Cu -> F.Cu` un-flipping.

use std::collections::{BTreeSet, HashMap, HashSet};

use sha2::{Digest, Sha256};

use super::*;
use crate::sexpr::{ErrorKind, Sexp, build_with_limit, parse};

/// One standalone `.kicad_mod` extracted from a `.kicad_pcb` board.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtractedPcbFootprint {
    pub name: String,
    pub library_link: String,
    pub kicad_mod: String,
}

/// Result of extracting all unique footprints from a `.kicad_pcb` board.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExtractedPcbFootprints {
    pub footprints: Vec<ExtractedPcbFootprint>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy)]
struct Placement {
    x: f64,
    y: f64,
    angle: f64,
    is_bottom: bool,
}

struct ExtractState {
    seen_by_name: HashMap<String, Vec<([u8; 32], String)>>,
    allocated_names: HashSet<String>,
    warnings: Vec<String>,
}

/// Extract unique standalone `.kicad_mod` footprints from a `.kicad_pcb` board source.
///
/// Strips board-placement forms (`at`, `transform`, `uuid`, `tstamp`, `path`, `sheetname`,
/// `sheetfile`, `locked`, `placed`, `component_classes`, `render_cache`, pad `net`,
/// zone `filled_polygon`), transforms footprint-owned zones from board coordinates to
/// footprint-local coordinates, un-rotates pad/text angles, and un-flips `B.Cu` footprints
/// back to `F.Cu`.
pub fn extract_pcb_footprints(
    source: &str,
    max_output_bytes: usize,
) -> Result<ExtractedPcbFootprints, Error> {
    validate_pcb_root(source)?;
    let (version_form, generator_form) = pcb_header_forms(source)?;
    let fp_spans = scan_form_spans(
        source,
        &Selector {
            paths: Some(BTreeSet::from([
                vec!["kicad_pcb".into(), "footprint".into()],
                vec!["kicad_pcb".into(), "module".into()],
            ])),
            min_depth: Some(1),
            max_depth: Some(1),
            ..Selector::default()
        },
    )?;

    let mut footprints = Vec::new();
    let mut state = ExtractState {
        seen_by_name: HashMap::new(),
        allocated_names: HashSet::new(),
        warnings: Vec::new(),
    };
    let mut total_output_bytes = 0usize;
    for span in &fp_spans {
        let remaining = max_output_bytes.saturating_sub(total_output_bytes);
        if remaining == 0 {
            state.warnings.push(format!(
                "Stopped extracting PCB footprints: aggregate output budget ({max_output_bytes} bytes) exhausted"
            ));
            break;
        }
        match extract_one_placement(
            source,
            span,
            &version_form,
            &generator_form,
            remaining,
            &mut state,
        ) {
            Ok(Some(fp)) => {
                if total_output_bytes
                    .checked_add(fp.kicad_mod.len())
                    .is_none_or(|n| n > max_output_bytes)
                {
                    state.warnings.push(format!(
                        "Stopped extracting PCB footprints: aggregate output budget ({max_output_bytes} bytes) exceeded"
                    ));
                    break;
                }
                total_output_bytes += fp.kicad_mod.len();
                footprints.push(fp);
            }
            Ok(None) => {}
            Err(error) if error.kind == ErrorKind::ResourceLimit => {
                state
                    .warnings
                    .push(format!("Stopped extracting PCB footprints: {error}"));
                break;
            }
            Err(error) => state
                .warnings
                .push(format!("Skipped board footprint: {error}")),
        }
    }
    Ok(ExtractedPcbFootprints {
        footprints,
        warnings: state.warnings,
    })
}

fn extract_one_placement(
    source: &str,
    span: &FormSpan,
    version_form: &Sexp,
    generator_form: &Sexp,
    max_output_bytes: usize,
    state: &mut ExtractState,
) -> Result<Option<ExtractedPcbFootprint>, Error> {
    let mut ast = parse(span.text(source)?)?;
    let (library_link, base_name) =
        normalize_board_footprint(&mut ast, version_form, generator_form)?;
    let canonical = build_with_limit(&ast, max_output_bytes)?;
    let hash: [u8; 32] = Sha256::digest(canonical.as_bytes()).into();
    let folded = base_name.to_lowercase();

    if state
        .seen_by_name
        .get(&folded)
        .is_some_and(|variants| variants.iter().any(|(h, _)| h == &hash))
    {
        return Ok(None);
    }
    let final_name = allocate_unique_name(&base_name, &state.allocated_names);
    if final_name != base_name {
        set_footprint_root_name(&mut ast, &final_name);
        state.warnings.push(format!(
            "Disambiguated distinct PCB footprint variant '{base_name}' as '{final_name}'"
        ));
    }

    let output = build_with_limit(&ast, max_output_bytes)?;
    if output.len() > max_output_bytes {
        return Err(Error::build(
            ErrorKind::ResourceLimit,
            "Extracted PCB footprint exceeds max_output_bytes",
        ));
    }
    FootprintView::parse(&output, FootprintLimits::default())?;
    state.allocated_names.insert(final_name.to_lowercase());
    state
        .seen_by_name
        .entry(folded)
        .or_default()
        .push((hash, final_name.clone()));
    Ok(Some(ExtractedPcbFootprint {
        name: final_name,
        library_link,
        kicad_mod: output,
    }))
}

fn allocate_unique_name(base_name: &str, allocated: &HashSet<String>) -> String {
    if !allocated.contains(&base_name.to_lowercase()) {
        return base_name.to_owned();
    }
    let mut suffix = 2usize;
    loop {
        let candidate = format!("{base_name}__{suffix}");
        if !allocated.contains(&candidate.to_lowercase()) {
            return candidate;
        }
        suffix += 1;
    }
}

fn validate_pcb_root(source: &str) -> Result<(), Error> {
    let roots = scan_form_spans(
        source,
        &Selector {
            min_depth: Some(0),
            max_depth: Some(0),
            ..Selector::default()
        },
    )?;
    let [root] = roots.as_slice() else {
        return Err(source_error(
            "Expected exactly one top-level PCB form",
            Position::START,
        ));
    };
    if root.head.as_deref() != Some("kicad_pcb") {
        return Err(source_error("Expected a kicad_pcb root", root.start));
    }
    Ok(())
}

fn pcb_header_forms(source: &str) -> Result<(Sexp, Sexp), Error> {
    let spans = scan_form_spans(
        source,
        &Selector {
            paths: Some(BTreeSet::from([
                vec!["kicad_pcb".into(), "version".into()],
                vec!["kicad_pcb".into(), "generator".into()],
            ])),
            min_depth: Some(1),
            max_depth: Some(1),
            ..Selector::default()
        },
    )?;
    let mut version = None;
    let mut generator = None;
    for span in spans {
        if span.head.as_deref() == Some("version") && version.is_none() {
            version = parse(span.text(source)?).ok();
        } else if span.head.as_deref() == Some("generator") && generator.is_none() {
            generator = parse(span.text(source)?).ok();
        }
    }
    Ok((
        version.unwrap_or_else(|| {
            Sexp::List(vec![Sexp::Atom("version".into()), Sexp::Integer(20241229)])
        }),
        generator.unwrap_or_else(|| {
            Sexp::List(vec![
                Sexp::Atom("generator".into()),
                Sexp::Quoted("kicad_monkey".into()),
            ])
        }),
    ))
}

fn normalize_board_footprint(
    ast: &mut Sexp,
    version_form: &Sexp,
    generator_form: &Sexp,
) -> Result<(String, String), Error> {
    let Sexp::List(items) = ast else {
        return Err(source_error("Expected footprint list form", Position::START));
    };
    if items.len() < 2 {
        return Err(source_error("Expected named footprint form", Position::START));
    }
    items[0] = Sexp::Atom("footprint".into());
    let library_link = scalar_text(&items[1])?.to_owned();
    let stripped = library_link
        .split_once(':')
        .map_or(library_link.as_str(), |(_, item)| item)
        .trim();
    let base_name = if stripped.is_empty() {
        "Footprint".to_owned()
    } else {
        stripped.to_owned()
    };
    items[1] = Sexp::Quoted(base_name.clone());

    let placement = extract_placement(items);
    let mut kept = Vec::with_capacity(items.len() + 2);
    kept.push(items[0].clone());
    kept.push(items[1].clone());
    let mut has_version = false;
    let mut has_generator = false;
    for child in items.iter().skip(2) {
        let Some(head) = list_head(child) else {
            continue;
        };
        if is_board_instance_form(head) || is_instance_only_property(child) {
            continue;
        }
        has_version |= head == "version";
        has_generator |= head == "generator";
        let mut transformed = child.clone();
        transform_child(&mut transformed, &base_name, placement);
        kept.push(transformed);
    }
    if !has_generator {
        kept.insert(2, generator_form.clone());
    }
    if !has_version {
        kept.insert(2, version_form.clone());
    }
    *items = kept;
    Ok((library_link, base_name))
}

fn set_footprint_root_name(ast: &mut Sexp, name: &str) {
    if let Sexp::List(items) = ast
        && items.len() >= 2
    {
        items[1] = Sexp::Quoted(name.to_owned());
        for child in items.iter_mut().skip(2) {
            normalize_text_value(child, name);
        }
    }
}

fn extract_placement(items: &[Sexp]) -> Placement {
    let mut placement = Placement {
        x: 0.0,
        y: 0.0,
        angle: 0.0,
        is_bottom: false,
    };
    for child in items.iter().skip(2) {
        if let Sexp::List(parts) = child {
            if parts.first().is_some_and(|h| h.is_atom("layer"))
                && parts.get(1).and_then(|s| scalar_text(s).ok()) == Some("B.Cu")
            {
                placement.is_bottom = true;
            } else if parts.first().is_some_and(|h| h.is_atom("at")) {
                placement.x = parts.get(1).and_then(number_value).unwrap_or(0.0);
                placement.y = parts.get(2).and_then(number_value).unwrap_or(0.0);
                placement.angle = parts.get(3).and_then(number_value).unwrap_or(0.0);
            }
        }
    }
    placement
}

fn is_board_instance_form(head: &str) -> bool {
    matches!(
        head,
        "at" | "transform"
            | "uuid"
            | "tstamp"
            | "path"
            | "sheetname"
            | "sheetfile"
            | "sheet_path"
            | "locked"
            | "placed"
            | "tedit"
            | "group"
            | "component_classes"
    )
}

fn is_instance_only_property(form: &Sexp) -> bool {
    let Sexp::List(parts) = form else {
        return false;
    };
    if !parts.first().is_some_and(|h| h.is_atom("property")) {
        return false;
    }
    matches!(
        parts.get(1).and_then(|s| scalar_text(s).ok()),
        Some("Sheetfile" | "Sheetname")
    )
}

fn transform_child(child: &mut Sexp, base_name: &str, placement: Placement) {
    let Some(head) = list_head(child).map(str::to_owned) else {
        return;
    };
    match head.as_str() {
        "layer" => {
            if placement.is_bottom {
                swap_layer_form(child);
            }
        }
        "pad" => transform_pad(child, placement.is_bottom, placement.angle),
        "property" | "fp_text" | "fp_text_box" => {
            normalize_text_value(child, base_name);
            transform_text_carrier(child, placement.is_bottom, placement.angle);
        }
        "zone" => transform_zone(child, placement),
        "model" => {} // 3D model offsets stay in footprint-local model space.
        _ => {
            strip_nested_instance_metadata(child);
            if placement.is_bottom {
                mirror_graphic_recursive(child);
            }
        }
    }
}

fn normalize_text_value(form: &mut Sexp, base_name: &str) {
    let Sexp::List(parts) = form else {
        return;
    };
    let Some(head) = parts.first().and_then(|s| scalar_text(s).ok()) else {
        return;
    };
    if head == "property" && parts.len() >= 3 {
        match scalar_text(&parts[1]).ok() {
            Some("Reference") => parts[2] = Sexp::Quoted("REF**".into()),
            Some("Value") => parts[2] = Sexp::Quoted(base_name.to_owned()),
            Some("Footprint") => parts[2] = Sexp::Quoted(String::new()),
            _ => {}
        }
    } else if head == "fp_text" && parts.len() >= 3 {
        match scalar_text(&parts[1]).ok() {
            Some("reference") => parts[2] = Sexp::Quoted("REF**".into()),
            Some("value") => parts[2] = Sexp::Quoted(base_name.to_owned()),
            _ => {}
        }
    }
}

fn transform_pad(pad: &mut Sexp, is_bottom: bool, fp_angle: f64) {
    let Sexp::List(parts) = pad else {
        return;
    };
    parts.retain(|child| {
        !matches!(
            list_head(child),
            Some("net" | "uuid" | "tstamp" | "pinfunction" | "pintype")
        )
    });
    for child in parts.iter_mut().skip(1) {
        match list_head(child) {
            Some("at") => transform_at_form(child, is_bottom, fp_angle, false),
            Some("layers") if is_bottom => swap_layers_form(child),
            Some("drill") if is_bottom => mirror_drill_offset(child),
            Some("rect_delta") if is_bottom => negate_second_coord(child),
            Some("chamfer") if is_bottom => mirror_chamfer_corners(child),
            Some("primitives") if is_bottom => mirror_graphic_recursive(child),
            Some("thermal_bridge_angle") if is_bottom => negate_angle_form(child),
            Some("padstack") if is_bottom => mirror_padstack(child),
            _ => {}
        }
    }
}

fn mirror_padstack(padstack: &mut Sexp) {
    let Sexp::List(parts) = padstack else {
        return;
    };
    for child in parts.iter_mut().skip(1) {
        if list_head(child) != Some("layer") {
            continue;
        }
        swap_layer_form(child);
        if let Sexp::List(layer_parts) = child {
            for item in layer_parts.iter_mut().skip(2) {
                match list_head(item) {
                    Some("offset" | "rect_delta") => negate_second_coord(item),
                    Some("chamfer") => mirror_chamfer_corners(item),
                    Some("primitives") => mirror_graphic_recursive(item),
                    Some("thermal_bridge_angle") => negate_angle_form(item),
                    _ => {}
                }
            }
        }
    }
}

fn transform_text_carrier(carrier: &mut Sexp, is_bottom: bool, fp_angle: f64) {
    let Sexp::List(parts) = carrier else {
        return;
    };
    parts.retain(|child| {
        !matches!(
            list_head(child),
            Some("uuid" | "tstamp" | "unlocked" | "render_cache")
        )
    });
    for child in parts.iter_mut().skip(1) {
        match list_head(child) {
            Some("at") => transform_at_form(child, is_bottom, fp_angle, true),
            Some("angle") if is_bottom => negate_angle_form(child),
            Some("layer") if is_bottom => swap_layer_form(child),
            Some("effects") if is_bottom => toggle_text_mirror(child),
            Some("start" | "end" | "pts") if is_bottom => mirror_graphic_recursive(child),
            _ => {}
        }
    }
}

fn transform_zone(zone: &mut Sexp, placement: Placement) {
    let Sexp::List(parts) = zone else {
        return;
    };
    parts.retain(|child| {
        !matches!(
            list_head(child),
            Some("uuid" | "tstamp" | "filled_polygon" | "render_cache")
        )
    });
    for child in parts.iter_mut().skip(1) {
        match list_head(child) {
            Some("net") => *child = Sexp::List(vec![Sexp::Atom("net".into()), Sexp::Integer(0)]),
            Some("net_name") => {
                *child = Sexp::List(vec![Sexp::Atom("net_name".into()), Sexp::Quoted(String::new())]);
            }
            Some("layer") if placement.is_bottom => swap_layer_form(child),
            Some("layers") if placement.is_bottom => swap_layers_form(child),
            Some("polygon") => transform_board_points_recursive(child, placement),
            Some("fill") if placement.is_bottom => mirror_zone_fill(child),
            Some("layer_properties") if placement.is_bottom => mirror_zone_layer_properties(child),
            _ => strip_nested_instance_metadata(child),
        }
    }
}

fn transform_board_points_recursive(form: &mut Sexp, placement: Placement) {
    let head = list_head(form).map(str::to_owned);
    if matches!(head.as_deref(), Some("xy" | "start" | "mid" | "end")) {
        if let Sexp::List(parts) = form
            && parts.len() >= 3
            && let (Some(bx), Some(by)) = (number_value(&parts[1]), number_value(&parts[2]))
        {
            let dx = bx - placement.x;
            let dy = by - placement.y;
            let rad = placement.angle.to_radians();
            let lx = round_mm(dx * rad.cos() - dy * rad.sin());
            let mut ly = round_mm(dx * rad.sin() + dy * rad.cos());
            if placement.is_bottom {
                ly = if ly == 0.0 { 0.0 } else { -ly };
            }
            parts[1] = mm_sexp(lx);
            parts[2] = mm_sexp(ly);
        }
        return;
    }
    if let Sexp::List(parts) = form {
        for child in parts.iter_mut().skip(1) {
            transform_board_points_recursive(child, placement);
        }
    }
}

fn mirror_zone_fill(fill: &mut Sexp) {
    if let Sexp::List(parts) = fill {
        for child in parts.iter_mut().skip(1) {
            if list_head(child) == Some("hatch_orientation") {
                negate_angle_form(child);
            }
        }
    }
}

fn mirror_zone_layer_properties(props: &mut Sexp) {
    if let Sexp::List(parts) = props {
        for child in parts.iter_mut().skip(1) {
            if let Sexp::List(entry) = child {
                for item in entry.iter_mut().skip(1) {
                    match list_head(item) {
                        Some("layer") => swap_layer_form(item),
                        Some("hatch_offset") => negate_second_coord(item),
                        _ => {}
                    }
                }
            }
        }
    }
}

fn transform_at_form(at: &mut Sexp, is_bottom: bool, fp_angle: f64, is_text_frame: bool) {
    let Sexp::List(parts) = at else {
        return;
    };
    if is_bottom && parts.len() >= 3 {
        negate_number(&mut parts[2]);
    }
    let has_angle = parts.get(3).and_then(number_value).is_some();
    let board_angle = parts.get(3).and_then(number_value).unwrap_or(0.0);
    let local_angle = if is_bottom {
        if is_text_frame {
            normalize_angle(180.0 - (board_angle - fp_angle))
        } else {
            normalize_angle(fp_angle - board_angle)
        }
    } else {
        normalize_angle(board_angle - fp_angle)
    };
    if has_angle {
        parts[3] = angle_sexp(local_angle);
    } else if local_angle.abs() > 1e-6 {
        parts.insert(3, angle_sexp(local_angle));
    }
}

fn strip_nested_instance_metadata(form: &mut Sexp) {
    let Sexp::List(parts) = form else {
        return;
    };
    parts.retain(|child| {
        !matches!(
            list_head(child),
            Some("uuid" | "tstamp" | "net" | "net_name" | "render_cache")
        )
    });
    for child in parts.iter_mut().skip(1) {
        strip_nested_instance_metadata(child);
    }
}

fn mirror_graphic_recursive(form: &mut Sexp) {
    let head = list_head(form).map(str::to_owned);
    match head.as_deref() {
        Some("layer") => {
            swap_layer_form(form);
            return;
        }
        Some("layers") => {
            swap_layers_form(form);
            return;
        }
        Some("start" | "mid" | "end" | "center" | "xy" | "at" | "offset") => {
            negate_second_coord(form);
            return;
        }
        Some("angle" | "rotation_angle") => {
            negate_angle_form(form);
            return;
        }
        Some("fp_ellipse_arc") => {
            if let Sexp::List(parts) = form {
                for child in parts.iter_mut().skip(1) {
                    mirror_graphic_recursive(child);
                }
                mirror_ellipse_arc_angles(parts);
            }
            return;
        }
        _ => {}
    }
    if let Sexp::List(parts) = form {
        for child in parts.iter_mut().skip(1) {
            mirror_graphic_recursive(child);
        }
    }
}

fn mirror_ellipse_arc_angles(parts: &mut [Sexp]) {
    let mut start_idx = None;
    let mut end_idx = None;
    let mut start_val = None;
    let mut end_val = None;
    for (idx, child) in parts.iter().enumerate().skip(1) {
        let Sexp::List(items) = child else {
            continue;
        };
        let Some(val) = items.get(1).and_then(number_value) else {
            continue;
        };
        match list_head(child) {
            Some("start_angle") => {
                start_idx = Some(idx);
                start_val = Some(val);
            }
            Some("end_angle") => {
                end_idx = Some(idx);
                end_val = Some(val);
            }
            _ => {}
        }
    }
    if let (Some(si), Some(ei), Some(s), Some(e)) = (start_idx, end_idx, start_val, end_val) {
        if let Sexp::List(s_parts) = &mut parts[si]
            && s_parts.len() > 1
        {
            s_parts[1] = angle_sexp(normalize_angle(-e));
        }
        if let Sexp::List(e_parts) = &mut parts[ei]
            && e_parts.len() > 1
        {
            e_parts[1] = angle_sexp(normalize_angle(-s));
        }
    }
}

fn mirror_drill_offset(drill: &mut Sexp) {
    if let Sexp::List(parts) = drill {
        for child in parts.iter_mut().skip(1) {
            if list_head(child) == Some("offset") {
                negate_second_coord(child);
            }
        }
    }
}

fn mirror_chamfer_corners(chamfer: &mut Sexp) {
    if let Sexp::List(parts) = chamfer {
        for item in parts.iter_mut().skip(1) {
            if let Sexp::Atom(corner) = item {
                *corner = match corner.as_str() {
                    "top_left" => "bottom_left".into(),
                    "bottom_left" => "top_left".into(),
                    "top_right" => "bottom_right".into(),
                    "bottom_right" => "top_right".into(),
                    other => other.into(),
                };
            }
        }
    }
}

fn toggle_text_mirror(effects: &mut Sexp) {
    let Sexp::List(parts) = effects else {
        return;
    };
    let mut remove_index = None;
    for (idx, child) in parts.iter_mut().enumerate().skip(1) {
        if let Sexp::List(j_parts) = child
            && j_parts.first().is_some_and(|h| h.is_atom("justify"))
        {
            if let Some(pos) = j_parts.iter().position(|item| item.is_atom("mirror")) {
                j_parts.remove(pos);
                if j_parts.len() == 1 {
                    remove_index = Some(idx);
                }
            } else {
                j_parts.push(Sexp::Atom("mirror".into()));
            }
            if let Some(idx) = remove_index {
                parts.remove(idx);
            }
            return;
        }
    }
    parts.push(Sexp::List(vec![
        Sexp::Atom("justify".into()),
        Sexp::Atom("mirror".into()),
    ]));
}

fn swap_layer_form(layer: &mut Sexp) {
    if let Sexp::List(parts) = layer
        && let Some(item) = parts.get_mut(1)
    {
        swap_layer_scalar(item);
    }
}

fn swap_layers_form(layers: &mut Sexp) {
    if let Sexp::List(parts) = layers {
        for item in parts.iter_mut().skip(1) {
            swap_layer_scalar(item);
        }
    }
}

fn swap_layer_scalar(item: &mut Sexp) {
    let swapped = match item {
        Sexp::Quoted(text) | Sexp::Atom(text) => swap_layer_name(text),
        _ => return,
    };
    if let Some(next) = swapped {
        match item {
            Sexp::Quoted(text) => *text = next,
            Sexp::Atom(text) => *text = next,
            _ => {}
        }
    }
}

fn swap_layer_name(name: &str) -> Option<String> {
    if let Some(rest) = name.strip_prefix("F.") {
        Some(format!("B.{rest}"))
    } else {
        name.strip_prefix("B.").map(|rest| format!("F.{rest}"))
    }
}

fn negate_second_coord(form: &mut Sexp) {
    if let Sexp::List(parts) = form
        && parts.len() >= 3
    {
        negate_number(&mut parts[2]);
    }
}

fn negate_angle_form(form: &mut Sexp) {
    if let Sexp::List(parts) = form
        && let Some(val) = parts.get(1).and_then(number_value)
    {
        parts[1] = angle_sexp(normalize_angle(-val));
    }
}

fn negate_number(sexp: &mut Sexp) {
    match sexp {
        Sexp::Integer(val) => *val = val.saturating_neg(),
        Sexp::Float(val) => {
            *val = if *val == 0.0 { 0.0 } else { -*val };
        }
        _ => {}
    }
}

fn number_value(sexp: &Sexp) -> Option<f64> {
    match sexp {
        Sexp::Integer(val) => Some(*val as f64),
        Sexp::Float(val) => Some(*val),
        _ => None,
    }
}

fn round_mm(val: f64) -> f64 {
    let rounded = (val * 1_000_000.0).round() / 1_000_000.0;
    if rounded.abs() < 1e-9 { 0.0 } else { rounded }
}

fn mm_sexp(val: f64) -> Sexp {
    let rounded = val.round();
    if (val - rounded).abs() < 1e-6 {
        Sexp::Integer(rounded as i64)
    } else {
        Sexp::Float(val)
    }
}

fn normalize_angle(angle: f64) -> f64 {
    let wrapped = angle.rem_euclid(360.0);
    if (wrapped - 360.0).abs() < 1e-6 || wrapped.abs() < 1e-6 {
        0.0
    } else {
        (wrapped * 1_000_000.0).round() / 1_000_000.0
    }
}

fn angle_sexp(angle: f64) -> Sexp {
    let rounded = angle.round();
    if (angle - rounded).abs() < 1e-6 {
        Sexp::Integer(rounded as i64)
    } else {
        Sexp::Float(angle)
    }
}

fn list_head(sexp: &Sexp) -> Option<&str> {
    let Sexp::List(items) = sexp else {
        return None;
    };
    let Sexp::Atom(head) = items.first()? else {
        return None;
    };
    Some(head.as_str())
}

fn scalar_text(sexp: &Sexp) -> Result<&str, Error> {
    match sexp {
        Sexp::Atom(text) | Sexp::Quoted(text) => Ok(text.as_str()),
        _ => Err(source_error("Expected string or atom value", Position::START)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_PCB: &str = r#"(kicad_pcb
  (version 20241229)
  (generator "pcbnew")
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal))
  (footprint "Resistor_SMD:R_0603"
    (layer "F.Cu")
    (uuid "11111111-1111-1111-1111-111111111111")
    (at 100 50 90)
    (component_classes (class "POWER"))
    (property "Reference" "R1" (at 0 -1.5 90) (layer "F.SilkS") (uuid "aaa") (effects (font (size 1 1) (thickness 0.15))) (render_cache "R1" 90 (polygon (pts (xy 100 48) (xy 101 48) (xy 101 49)))))
    (property "Value" "10k" (at 0 1.5 90) (layer "F.Fab") (uuid "bbb") (effects (font (size 1 1) (thickness 0.15))))
    (fp_line (start -1 -0.5) (end 1 -0.5) (layer "F.SilkS") (stroke (width 0.12) (type solid)) (uuid "ccc"))
    (pad "1" smd rect (at -0.75 0 90) (size 0.8 0.9) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "VCC") (uuid "ddd"))
    (pad "2" smd rect (at 0.75 0 90) (size 0.8 0.9) (layers "F.Cu" "F.Paste" "F.Mask") (net 2 "GND") (uuid "eee"))
  )
  (footprint "Resistor_SMD:R_0603"
    (layer "B.Cu")
    (uuid "22222222-2222-2222-2222-222222222222")
    (at 120 60 180)
    (property "Reference" "R2" (at 0 1.5 0) (layer "B.SilkS") (uuid "fff") (effects (font (size 1 1) (thickness 0.15)) (justify mirror)) (render_cache "R2" 0 (polygon (pts (xy 120 61) (xy 121 61) (xy 121 62)))))
    (property "Value" "4.7k" (at 0 -1.5 0) (layer "B.Fab") (uuid "ggg") (effects (font (size 1 1) (thickness 0.15)) (justify mirror)))
    (fp_line (start -1 0.5) (end 1 0.5) (layer "B.SilkS") (stroke (width 0.12) (type solid)) (uuid "hhh"))
    (pad "1" smd rect (at -0.75 0 180) (size 0.8 0.9) (layers "B.Cu" "B.Paste" "B.Mask") (net 2 "GND") (uuid "iii"))
    (pad "2" smd rect (at 0.75 0 180) (size 0.8 0.9) (layers "B.Cu" "B.Paste" "B.Mask") (net 3 "OUT") (uuid "jjj"))
  )
)"#;

    #[test]
    fn unrotates_unflips_and_strips_render_cache_so_front_and_back_deduplicate() {
        let extracted = extract_pcb_footprints(SAMPLE_PCB, 1024 * 1024).unwrap();
        assert_eq!(extracted.footprints.len(), 1);
        let fp = &extracted.footprints[0];
        assert_eq!(fp.name, "R_0603");
        assert!(fp.kicad_mod.contains("(layer \"F.Cu\")"));
        assert!(!fp.kicad_mod.contains("render_cache"));
        assert!(!fp.kicad_mod.contains("component_classes"));
        assert!(!fp.kicad_mod.contains("(net "));
        assert!(!fp.kicad_mod.contains("(uuid "));
        assert!(!fp.kicad_mod.contains("B.Cu"));
        assert!(!fp.kicad_mod.contains("mirror"));
        let view = FootprintView::parse(&fp.kicad_mod, FootprintLimits::default()).unwrap();
        assert_eq!(view.name().unwrap(), "R_0603");
        assert_eq!(view.pad_count(), 2);
    }

    #[test]
    fn transforms_board_absolute_footprint_zones_to_local_and_avoids_disambiguation_collision() {
        let pcb = r#"(kicad_pcb
  (version 20241229)
  (generator "pcbnew")
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal))
  (footprint "Keepout_FP"
    (layer "F.Cu")
    (at 100 50 90)
    (zone (net 1) (net_name "GND") (layer "F.Cu") (uuid "z1")
      (polygon (pts (xy 100 49) (xy 101 49) (xy 101 50) (xy 100 50)))
      (filled_polygon (layer "F.Cu") (pts (xy 100 49) (xy 101 49) (xy 101 50)))
    )
  )
  (footprint "Keepout_FP"
    (layer "F.Cu")
    (at 20 10 0)
    (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu"))
  )
  (footprint "Keepout_FP__2"
    (layer "F.Cu")
    (at 30 10 0)
    (pad "1" smd rect (at 0 0) (size 2 2) (layers "F.Cu"))
  )
)"#;
        let extracted = extract_pcb_footprints(pcb, 1024 * 1024).unwrap();
        let names: Vec<_> = extracted.footprints.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["Keepout_FP", "Keepout_FP__2", "Keepout_FP__2__2"]);
        let z_fp = &extracted.footprints[0].kicad_mod;
        assert!(!z_fp.contains("filled_polygon"));
        assert!(!z_fp.contains("100"));
        assert!(z_fp.contains("(xy 1 0)"), "zone point (100,49) at (100,50,90) should map to (1,0), got:\n{z_fp}");
    }

    #[test]
    fn mirrors_fp_ellipse_arc_start_and_end_angles_on_back_copper_unflip() {
        let pcb = r#"(kicad_pcb
  (version 20260101)
  (generator "pcbnew")
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal))
  (footprint "EllipseArc_FP"
    (layer "B.Cu")
    (at 50 50 0)
    (fp_ellipse_arc
      (center 1 2)
      (radius 3 1.5)
      (rotation_angle 30)
      (start_angle 10)
      (end_angle 90)
      (stroke (width 0.12) (type solid))
      (layer "B.SilkS")
    )
    (pad "1" smd rect (at 0 0) (size 1 1) (layers "B.Cu"))
  )
)"#;
        let extracted = extract_pcb_footprints(pcb, 1024 * 1024).unwrap();
        assert_eq!(extracted.footprints.len(), 1);
        let fp = &extracted.footprints[0].kicad_mod;
        assert!(fp.contains("(center 1 -2)"), "expected mirrored center, got:\n{fp}");
        assert!(fp.contains("(rotation_angle 330)"), "expected mirrored rotation_angle 330, got:\n{fp}");
        assert!(fp.contains("(start_angle 270)"), "expected mirrored start_angle 270, got:\n{fp}");
        assert!(fp.contains("(end_angle 350)"), "expected mirrored end_angle 350, got:\n{fp}");
        assert!(fp.contains("(layer \"F.SilkS\")"), "expected swapped layer, got:\n{fp}");
    }

    #[test]
    fn enforces_aggregate_max_output_bytes_across_multiple_footprints() {
        let mut placements = String::new();
        for idx in 1..=15 {
            placements.push_str(&format!(
                "  (footprint \"Pkg:FP_{idx}\" (layer \"F.Cu\") (at {idx} 0 0) (pad \"1\" smd rect (at 0 0) (size 1 1) (layers \"F.Cu\")))\n"
            ));
        }
        let pcb = format!(
            "(kicad_pcb\n  (version 20241229)\n  (generator \"pcbnew\")\n  (layers (0 \"F.Cu\" signal))\n{placements})"
        );
        let limit = 700;
        let extracted = extract_pcb_footprints(&pcb, limit).unwrap();
        let total_bytes: usize = extracted.footprints.iter().map(|f| f.kicad_mod.len()).sum();
        assert!(total_bytes <= limit, "total bytes {total_bytes} exceeded {limit}");
        assert!(extracted.footprints.len() < 15, "expected truncation before all 15 footprints");
        assert!(
            extracted
                .warnings
                .iter()
                .any(|w| w.contains("Stopped extracting PCB footprints")),
            "expected quota warning, got {:?}",
            extracted.warnings
        );
    }
}

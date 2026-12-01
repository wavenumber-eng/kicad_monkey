//! KiCad10.0.5 standalone default paint, never contact/name-join evidence.
use super::*;

/// Allocation-owned readers issue this fixed-size presentation receipt. Native
/// IU coordinates are relative to the separately checked original loaded site.
/// Colors are ARGB; no project, alias, theme or netclass resolution is implied.
#[derive(Clone, Debug)]
pub struct SchematicNamedPresentation {
    effects: KiCadTextEffects,
    offset_iu: SchematicPoint,
    rotation_degrees: i32,
    horizontal: &'static str,
    vertical: &'static str,
    text_argb: String,
    contour_argb: String,
    pen_iu: i64,
    pen: PenRule,
    contour_iu: Vec<SchematicPoint>,
}

/// What KiCad's plotted name pen depends on besides the project's default
/// line width (`EDA_TEXT::GetEffectiveTextPenWidth`): the authored
/// thickness (`0` when none), bold and the text size, IU.
#[derive(Clone, Copy, Debug)]
struct PenRule {
    explicit_iu: i64,
    bold: bool,
    x_iu: i64,
    y_iu: i64,
}

impl PenRule {
    /// `GetEffectiveTextPenWidth( default_iu )`, clamped to a quarter of the
    /// smaller size, then at least kicad-cli's 847 IU plot minimum
    /// (`SCH_LABEL_BASE::Plot`).
    fn pen_iu(&self, default_iu: i64) -> i64 {
        let x = self.x_iu as f64;
        let p = if self.explicit_iu > 1 {
            self.explicit_iu
        } else if self.bold {
            (x / 5.).round() as i64
        } else if default_iu > 1 {
            default_iu
        } else {
            (x / 8.).round() as i64
        };
        p.min((self.x_iu.min(self.y_iu) as f64 / 4.).round() as i64)
            .max(1)
            .max(847)
    }
}

/// Standalone native directive marker paint, relative to its checked site in
/// +Y-down IU. This is drawing evidence only, never a carrier/region relation.
#[derive(Clone, Debug)]
pub struct SchematicDirectivePresentation {
    outline_iu: Vec<SchematicPoint>,
    circle: Option<SchematicDirectiveCircle>,
    pen_iu: i64,
    pen: PenRule,
    argb: String,
}
#[derive(Clone, Copy, Debug)]
pub struct SchematicDirectiveCircle {
    pub center: SchematicPoint,
    pub radius_iu: i64,
    pub filled: bool,
}
impl SchematicDirectivePresentation {
    pub fn outline_iu(&self) -> &[SchematicPoint] {
        &self.outline_iu
    }
    pub fn circle(&self) -> Option<SchematicDirectiveCircle> {
        self.circle
    }
    pub fn pen_iu(&self) -> i64 {
        self.pen_iu
    }
    /// The pen KiCad plots with where the project's default line width is
    /// `default_iu`; [`Self::pen_iu`] is KiCad's own 6 mil default.
    pub fn pen_iu_with_default(&self, default_iu: i64) -> i64 {
        self.pen.pen_iu(default_iu)
    }
    pub fn argb(&self) -> &str {
        &self.argb
    }
}
impl SchematicNamedPresentation {
    pub fn effects(&self) -> &KiCadTextEffects {
        &self.effects
    }
    pub fn offset_iu(&self) -> SchematicPoint {
        self.offset_iu
    }
    pub fn rotation_degrees(&self) -> i32 {
        self.rotation_degrees
    }
    pub fn horizontal(&self) -> &'static str {
        self.horizontal
    }
    pub fn vertical(&self) -> &'static str {
        self.vertical
    }
    pub fn text_argb(&self) -> &str {
        &self.text_argb
    }
    pub fn contour_argb(&self) -> &str {
        &self.contour_argb
    }
    pub fn pen_iu(&self) -> i64 {
        self.pen_iu
    }
    /// The pen KiCad plots the name and its contour with where the project's
    /// default line width is `default_iu` (`SCH_LABEL_BASE::Plot`);
    /// [`Self::pen_iu`] is KiCad's own 6 mil default.
    pub fn pen_iu_with_default(&self, default_iu: i64) -> i64 {
        self.pen.pen_iu(default_iu)
    }
    pub fn contour_iu(&self) -> &[SchematicPoint] {
        &self.contour_iu
    }
}

fn checked_form(
    source: &str,
    path: &str,
    limits: SchematicAnnotationSourceLimits,
) -> Result<Sexp, SourceBundleError> {
    if source.len() > limits.max_source_bytes
        || source
            .len()
            .checked_mul(8)
            .is_none_or(|n| n > limits.max_scan_bytes)
    {
        return Err(failure(
            path,
            SourceBundleErrorKind::ResourceLimit,
            "native name presentation source/scan budget exceeded",
        ));
    }
    let mut budget = Budget::new(limits, path);
    budget.preflight(source)?;
    budget.scan(source.len())?;
    let form = parse(source).map_err(|e| sexpr_error(path, e))?;
    // The checked profile follows native writer order. Reversed updates can
    // reset spin/justification differently; never guess their loaded result.
    let children = list(&form);
    if bare_head(&form).is_none()
        || children
            .iter()
            .skip(1)
            .any(|v| matches!(head(v), Some("at" | "effects" | "shape")) && bare_head(v).is_none())
    {
        return Err(content(
            path,
            "quoted structural token outside native presentation profile",
        ));
    }
    let at = children.iter().position(|v| head(v) == Some("at"));
    let effects = children.iter().position(|v| head(v) == Some("effects"));
    if matches!((at,effects),(Some(a),Some(e)) if e<a) {
        return Err(content(
            path,
            "native presentation requires writer-order at before effects",
        ));
    }
    if let Some(effects) = child(&form, "effects", path)? {
        checked_effects(effects, path)?;
    }
    Ok(form)
}

fn bare_atom(value: &Sexp) -> Option<&str> {
    match value {
        Sexp::Atom(value) => Some(value),
        _ => None,
    }
}
fn bare_head(value: &Sexp) -> Option<&str> {
    list(value).first().and_then(bare_atom)
}

#[allow(
    clippy::cognitive_complexity,
    reason = "effects validation checks each authored KiCad effect child explicitly"
)]
fn checked_effects(effects: &Sexp, path: &str) -> Result<(), SourceBundleError> {
    let mut seen = BTreeSet::new();
    for effect in list(effects).iter().skip(1) {
        let key = bare_head(effect)
            .or_else(|| bare_atom(effect))
            .ok_or_else(|| content(path, "unqualified native effects child"))?;
        if !seen.insert(key) {
            return Err(content(
                path,
                "repeated native effects child outside presentation profile",
            ));
        }
        match key {
            "font" if bare_head(effect) == Some("font") => {
                let mut fields = BTreeSet::new();
                for field in list(effect).iter().skip(1) {
                    let key = bare_head(field)
                        .or_else(|| bare_atom(field))
                        .ok_or_else(|| content(path, "unqualified native font child"))?;
                    if !fields.insert(key) {
                        return Err(content(
                            path,
                            "repeated native font field outside presentation profile",
                        ));
                    }
                    let values = list(field);
                    match key {
                        "size" if values.len() == 3 => {
                            number(values.get(1), path, "font height")?;
                            number(values.get(2), path, "font width")?;
                        }
                        "face" if values.len() == 2 && text(&values[1]).is_some() => {}
                        "thickness" | "line_spacing" if values.len() == 2 => {
                            number(values.get(1), path, key)?;
                        }
                        "color" if values.len() == 5 => {
                            for value in values.iter().skip(1) {
                                number(Some(value), path, "font RGBA")?;
                            }
                        }
                        "bold" | "italic"
                            if bare_atom(field).is_some()
                                || values.len() == 1
                                || (values.len() == 2
                                    && matches!(bare_atom(&values[1]), Some("yes" | "no"))) => {}
                        _ => {
                            return Err(content(
                                path,
                                "unknown/malformed native font field outside presentation profile",
                            ));
                        }
                    }
                }
            }
            "justify" if bare_head(effect) == Some("justify") => {
                for value in list(effect).iter().skip(1) {
                    if !matches!(
                        bare_atom(value),
                        Some("left" | "right" | "top" | "bottom" | "mirror")
                    ) {
                        return Err(content(
                            path,
                            "unknown native justify token outside presentation profile",
                        ));
                    }
                }
            }
            "hide"
                if bare_atom(effect).is_some()
                    || list(effect).len() == 1
                    || (list(effect).len() == 2
                        && matches!(bare_atom(&list(effect)[1]), Some("yes" | "no"))) => {}
            _ => {
                return Err(content(
                    path,
                    "unknown native effects child outside presentation profile",
                ));
            }
        }
    }
    Ok(())
}

fn color(
    effects: &KiCadTextEffects,
    default: &str,
    path: &str,
) -> Result<String, SourceBundleError> {
    let Some(c) = effects
        .font
        .color
        .filter(|c| c.red != 0 || c.green != 0 || c.blue != 0 || c.alpha != 0.)
    else {
        return Ok(default.into());
    };
    if !(0..=255).contains(&c.red)
        || !(0..=255).contains(&c.green)
        || !(0..=255).contains(&c.blue)
        || !c.alpha.is_finite()
        || !(0. ..=1.).contains(&c.alpha)
    {
        return Err(content(
            path,
            "native font color outside checked RGBA bounds",
        ));
    }
    Ok(format!(
        "#{:02X}{:02X}{:02X}{:02X}",
        (c.alpha * 255.).round() as u8,
        c.red,
        c.green,
        c.blue
    ))
}
fn size(value: f64, path: &str) -> Result<i64, SourceBundleError> {
    let v = crate::schematic_native_load::loaded_number(value, path)?;
    if v.clamped || v.iu <= 0 {
        return Err(content(
            path,
            "native text size outside positive unclamped presentation profile",
        ));
    }
    Ok(v.iu)
}
/// Which kind of KiCad name a presentation draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Named {
    Local,
    Global,
    Hierarchical,
    SheetEntry,
}

/// KiCad's default label box ratio (`DEFAULT_LABEL_SIZE_RATIO`, the
/// project's `drawing.label_size_ratio`).
const LABEL_SIZE_RATIO: f64 = 0.375;

/// `KiROUND`: half away from zero.
fn ki_round(value: f64) -> i64 {
    if value < 0. {
        -((-value + 0.5).floor() as i64)
    } else {
        (value + 0.5).floor() as i64
    }
}

/// The width of a stroke-font text's box, IU (`EDA_TEXT::GetTextBox`): the
/// cursor's run (`STROKE_FONT::GetTextAsGlyphs`, each glyph's advance, less
/// one 0.2-size inter-character gap) grown by 1.5 pens each side
/// (`FONT::StringBoundaryLimits`). None for an outline face.
fn stroke_box_width_iu(
    text: &str,
    effects: &KiCadTextEffects,
    x_iu: i64,
    pen_iu: i64,
) -> Option<i64> {
    if effects
        .font
        .face
        .as_deref()
        .is_some_and(|face| !face.is_empty() && !face.starts_with("KiCad Font"))
    {
        return None;
    }
    if text.is_empty() {
        return Some(0);
    }
    let size_mm = x_iu as f64 / 10_000.;
    let run =
        cad_text_realization::realize_stroke_text_a0(cad_text_realization::StrokeTextRequest {
            text,
            position_x_mm: 0.,
            position_y_mm: 0.,
            size_x_mm: size_mm,
            size_y_mm: size_mm,
            angle_degrees: 0.,
            horizontal_alignment: cad_text_realization::TextHorizontalAlignment::Left,
            vertical_alignment: cad_text_realization::TextVerticalAlignment::Bottom,
            mirrored: false,
            italic: effects.font.italic,
            bold: effects.font.bold,
            stroke_width_mm: None,
        })
        .ok()?;
    Some(
        ki_round(run.advance_width_mm * 10_000.) - ki_round(x_iu as f64 * 0.2)
            + 2 * ki_round(pen_iu as f64 * 1.5),
    )
}

#[allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "annotation paint resolves KiCad label geometry, orientation, and text effects in one pass"
)]
fn paint(
    name: &str,
    mut effects: KiCadTextEffects,
    angle: f64,
    shape: Option<SchematicAnnotationShape>,
    kind: Named,
    path: &str,
) -> Result<SchematicNamedPresentation, SourceBundleError> {
    let entry = kind == Named::SheetEntry;
    let local = kind == Named::Local;
    if !angle.is_finite() || angle.rem_euclid(90.) != 0. {
        return Err(content(
            path,
            "native name presentation requires quarterturn direction",
        ));
    }
    let x = size(effects.font.size_x, path)?;
    let y = size(effects.font.size_y, path)?;
    let explicit = effects
        .font
        .thickness
        .map(|v| crate::schematic_native_load::loaded_number(v, path))
        .transpose()?;
    if explicit.is_some_and(|v| v.clamped || v.iu < 0) {
        return Err(content(
            path,
            "native font pen outside checked presentation profile",
        ));
    }
    let auto = |default: i64| {
        let p = explicit.map_or(0, |v| v.iu);
        let p = if p > 1 {
            p
        } else if effects.font.bold {
            (x as f64 / 5.).round() as i64
        } else if default > 1 {
            default
        } else {
            (x as f64 / 8.).round() as i64
        };
        p.min((x.min(y) as f64 / 4.).round() as i64).max(1)
    };
    let rule = PenRule {
        explicit_iu: explicit.map_or(0, |v| v.iu),
        bold: effects.font.bold,
        x_iu: x,
        y_iu: y,
    };
    let pen = rule.pen_iu(1524); // Plot default/minimum,6mil /0.0847mm.
    // parseEDA_TEXT resets alignment to centre before reading justify. The
    // final loaded spin uses horizontal justification, not raw angle alone.
    let mut horizontal = "center";
    let mut vertical_alignment = "middle";
    for token in &effects.justify {
        match token.as_str() {
            "left" => horizontal = "left",
            "right" => horizontal = "right",
            "top" => vertical_alignment = "top",
            "bottom" => vertical_alignment = "bottom",
            _ => {}
        }
    }
    let right = horizontal == "right";
    let vertical = angle.rem_euclid(180.) == 90.;
    let spin = if vertical {
        if right { 3 } else { 1 }
    } else if right {
        0
    } else {
        2
    };
    let margin = (0.15 * y as f64).round() as i64;
    let distance = if local { margin + auto(0) } else { margin + x };
    // A global label's flag shape; KiCad's default is bidirectional
    // (`SCH_GLOBALLABEL::SCH_GLOBALLABEL`).
    let global_shape = shape.unwrap_or(SchematicAnnotationShape::Bidirectional);
    let (dx, dy) = match kind {
        Named::Local if vertical => (-distance, 0),
        Named::Local => (0, -distance),
        // `SCH_GLOBALLABEL::GetSchematicTextOffset`: past the box margin and
        // a flag's point, and 0.0715 of the height down to centre on an E.
        Named::Global => {
            let mut along = ki_round(LABEL_SIZE_RATIO * y as f64);
            if matches!(
                global_shape,
                SchematicAnnotationShape::Input
                    | SchematicAnnotationShape::Bidirectional
                    | SchematicAnnotationShape::TriState
            ) {
                along += y * 3 / 4;
            }
            let across = (y as f64 * 0.0715) as i64;
            match spin {
                0 => (-along, across),
                1 => (across, -along),
                3 => (across, along),
                _ => (along, across),
            }
        }
        _ => match spin {
            0 => (-distance, 0),
            1 => (0, -distance),
            3 => (0, distance),
            _ => (distance, 0),
        },
    };
    let role = match kind {
        Named::SheetEntry => "#FF006464",
        Named::Local => "#FF0F0F0F",
        Named::Global => "#FF840000",
        Named::Hierarchical => "#FF725600",
    };
    // Syntax probe only, bounded by the original form's scan cap. This does
    // not expand members or aliases and grants zero electrical authority.
    let bus = crate::is_schematic_bus_label(name).map_err(|e| {
        failure(
            path,
            SourceBundleErrorKind::ResourceLimit,
            format!("bus-name presentation resource refusal: {e}"),
        )
    })?;
    let text_argb = color(&effects, if bus { "#FF000084" } else { role }, path)?;
    let contour_argb = color(&effects, role, path)?;
    let mut contour = Vec::new();
    if kind == Named::Global {
        // `SCH_GLOBALLABEL::CreateGraphicShape`: a box round the shown text,
        // its margin the label ratio of the height, grown by the label's own
        // pen (`GetPenWidth`, no project default) and 3 IU, pointed at the
        // anchor end for input, bidirectional and tri-state flags and at the
        // far end for output and the last two; turned by the spin.
        let pen = {
            let p = if rule.explicit_iu > 1 {
                rule.explicit_iu
            } else if rule.bold {
                ki_round(x as f64 / 5.)
            } else {
                ki_round(x as f64 / 8.)
            };
            p.min(ki_round(x.min(y) as f64 * 0.25))
        };
        let shown = crate::unescape_string(name);
        if let Some(width) = stroke_box_width_iu(&shown, &effects, x, pen) {
            let margin = ki_round(LABEL_SIZE_RATIO * y as f64);
            let half = y / 2 + margin;
            let reach = width + 2 * margin + pen + 3;
            let rise = half + pen + 3;
            let mut points = [
                (0, 0),
                (0, -rise),
                (-reach, -rise),
                (-reach, 0),
                (-reach, rise),
                (0, rise),
            ];
            use SchematicAnnotationShape::*;
            let shift = match global_shape {
                Input => {
                    points[0].0 += half;
                    -half
                }
                Output => {
                    points[3].0 -= half;
                    0
                }
                Bidirectional | TriState => {
                    points[0].0 += half;
                    points[3].0 -= half;
                    -half
                }
                _ => 0,
            };
            for (a, b) in points.into_iter().chain(std::iter::once(points[0])) {
                let a = a + shift;
                // `RotatePoint` by the spin: up -90, right 180, bottom 90.
                let (a, b) = match spin {
                    1 => (-b, a),
                    2 => (-a, -b),
                    3 => (b, -a),
                    _ => (a, b),
                };
                contour.push(SchematicPoint { x_iu: a, y_iu: b });
            }
        }
    } else if !local {
        use SchematicAnnotationShape::*;
        let shape = match shape {
            Some(Input) if entry => Output,
            Some(Output) if entry => Input,
            Some(v) => v,
            None => Input,
        };
        let tuples: &[(i64, i64)] = match shape {
            Input => &[(0, 0), (-1, -1), (-2, -1), (-2, 1), (-1, 1), (0, 0)],
            Output => &[(-2, 0), (-1, 1), (0, 1), (0, -1), (-1, -1), (-2, 0)],
            Bidirectional | TriState => &[(0, 0), (-1, -1), (-2, 0), (-1, 1), (0, 0)],
            Passive => &[(0, -1), (-2, -1), (-2, 1), (0, 1), (0, -1)],
            _ => {
                return Err(content(
                    path,
                    "native named contour is outside checked direction-shape profile",
                ));
            }
        };
        let half = y / 2;
        for &(a, b) in tuples {
            let (a, b) = match spin {
                1 => (-b, a),
                2 => (-a, b),
                3 => (b, -a),
                _ => (a, b),
            };
            contour.push(SchematicPoint {
                x_iu: a * half,
                y_iu: b * half,
            });
        }
    }
    let vertical = vertical_alignment;
    effects.font.size_x = x as f64 / 10_000.;
    effects.font.size_y = y as f64 / 10_000.;
    Ok(SchematicNamedPresentation {
        effects,
        offset_iu: SchematicPoint { x_iu: dx, y_iu: dy },
        rotation_degrees: if angle.rem_euclid(180.) == 90. { 90 } else { 0 },
        horizontal,
        vertical,
        text_argb,
        contour_argb,
        pen_iu: pen,
        pen: rule,
        contour_iu: contour,
    })
}

impl<'a> SchematicAnnotationSourceView<'a> {
    /// KiCad10.0.5 SCH_DIRECTIVE_LABEL::CreateGraphicShape/Plot: fixed20mil
    /// symbol, authored/default100mil stem, loaded text spin and standalone pen.
    /// Fields keep their own separately authored positions/effects.
    #[allow(
        clippy::too_many_lines,
        reason = "directive presentation resolves symbol, stem, spin, and pen fields together"
    )]
    pub fn directive_presentation(
        &self,
        selector: SchematicAnnotationSelector,
    ) -> Result<Option<SchematicDirectivePresentation>, SourceBundleError> {
        if !matches!(
            selector.kind,
            SchematicAuthoredAnnotationKind::DirectiveLabel
                | SchematicAuthoredAnnotationKind::LegacyNetclassFlag
        ) {
            return Ok(None);
        }
        let Some((_, span)) = self.row_index.get(&selector).map(|&i| &self.rows[i]) else {
            return Ok(None);
        };
        let form = checked_form(&self.source[span.range.clone()], self.path, self.limits)?;
        let Some(row) = self.record(selector)? else {
            return Ok(None);
        };
        row.site_position?;
        let effects = row.effects?.unwrap_or_default();
        let angle = row.angle_degrees?.unwrap_or(0.);
        let base = paint("", effects.clone(), angle, None, Named::Local, self.path)?;
        let length = match child(&form, "length", self.path)? {
            Some(value) if list(value).len() == 2 => {
                crate::schematic_native_load::loaded_number(
                    number(list(value).get(1), self.path, "directive length")?,
                    self.path,
                )?
                .iu
            }
            Some(_) => return Err(content(self.path, "directive length requires one number")),
            None => 100 * 254,
        };
        let mut right = false;
        for token in &effects.justify {
            match token.as_str() {
                "left" => right = false,
                "right" => right = true,
                _ => {}
            }
        }
        let spin = if angle.rem_euclid(180.) == 90. {
            if right { 3 } else { 1 }
        } else if right {
            0
        } else {
            2
        };
        let rotate = |(x, y): (i64, i64)| {
            let (x_iu, y_iu) = match spin {
                1 => (-y, x),
                2 => (-x, -y),
                3 => (y, -x),
                _ => (x, y),
            };
            SchematicPoint { x_iu, y_iu }
        };
        use SchematicAnnotationShape::*;
        let shape = row.shape?.unwrap_or(Round);
        let symbol = 20 * 254;
        let (outline, circle) = match shape {
            Dot | Round => {
                let radius = if shape == Dot {
                    (symbol as f64 * 0.7).round() as i64
                } else {
                    symbol
                };
                (
                    vec![(0, 0), (0, length - radius)],
                    Some(SchematicDirectiveCircle {
                        center: rotate((0, length)),
                        radius_iu: radius,
                        filled: shape == Dot,
                    }),
                )
            }
            Diamond => (
                vec![
                    (0, 0),
                    (0, length - symbol),
                    (-2 * symbol, length),
                    (0, length + symbol),
                    (2 * symbol, length),
                    (0, length - symbol),
                    (0, 0),
                ],
                None,
            ),
            Rectangle => {
                let symbol = (symbol as f64 * 0.8).round() as i64;
                (
                    vec![
                        (0, 0),
                        (0, length - symbol),
                        (-2 * symbol, length - symbol),
                        (-2 * symbol, length + symbol),
                        (2 * symbol, length + symbol),
                        (2 * symbol, length - symbol),
                        (0, length - symbol),
                        (0, 0),
                    ],
                    None,
                )
            }
            _ => {
                return Err(content(
                    self.path,
                    "directive marker shape outside checked profile",
                ));
            }
        };
        Ok(Some(SchematicDirectivePresentation {
            outline_iu: outline.into_iter().map(rotate).collect(),
            circle,
            pen_iu: base.pen_iu,
            pen: base.pen,
            argb: color(&effects, "#FFC000C0", self.path)?,
        }))
    }

    /// Fixed standalone default paint; no graph/project/child/native execution.
    pub fn named_presentation(
        &self,
        selector: SchematicAnnotationSelector,
    ) -> Result<Option<SchematicNamedPresentation>, SourceBundleError> {
        let kind = match selector.kind {
            SchematicAuthoredAnnotationKind::LocalLabel => Named::Local,
            SchematicAuthoredAnnotationKind::GlobalLabel => Named::Global,
            SchematicAuthoredAnnotationKind::HierarchicalLabel => Named::Hierarchical,
            _ => return Ok(None),
        };
        let Some((_, span)) = self
            .row_index
            .get(&selector)
            .map(|&index| &self.rows[index])
        else {
            return Ok(None);
        };
        let _ = checked_form(&self.source[span.range.clone()], self.path, self.limits)?;
        let Some(row) = self.record(selector)? else {
            return Ok(None);
        };
        let effects = row.effects?.ok_or_else(|| {
            content(
                self.path,
                "authored typography unavailable for native name presentation",
            )
        })?;
        paint(
            row.authored_name?.as_deref().unwrap_or(""),
            effects,
            row.angle_degrees?.unwrap_or(0.),
            row.shape?,
            kind,
            self.path,
        )
        .map(Some)
    }
}
impl SchematicAuthoredSheetSources<'_> {
    pub fn entry_presentation(
        &self,
        selector: SchematicSheetEntrySelector,
        limits: SchematicAnnotationSourceLimits,
    ) -> Result<Option<SchematicNamedPresentation>, SourceBundleError> {
        if self.source.len() > limits.max_source_bytes {
            return Err(failure(
                "sheet presentation",
                SourceBundleErrorKind::ResourceLimit,
                "native sheet presentation source budget exceeded",
            ));
        }
        let Some(row) = self
            .records()
            .get(selector.sheet_ordinal)
            .and_then(|r| r.entries.get(selector.entry_ordinal))
        else {
            return Ok(None);
        };
        let _ = checked_form(row.form.source, "sheet presentation", limits)?;
        row.site_position.clone()?; // loaded site/frame must be qualified.
        let effects = row
            .effects
            .clone()?
            .ok_or_else(|| content("sheet presentation", "entry typography unavailable"))?;
        paint(
            &row.name.clone()?,
            effects,
            row.angle_degrees.clone()?,
            Some(row.direction.clone()?),
            Named::SheetEntry,
            "sheet presentation",
        )
        .map(Some)
    }
}

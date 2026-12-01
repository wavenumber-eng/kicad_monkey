//! Pinned10.0.5 root box body, loaded text attributes and legacy margins.
//! These independent facts do not authorize a glyph baseline or native plot.
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct SchematicDocumentationNativeBoxEffects {
    pub effects: KiCadTextEffects,
    pub font_width_iu: i64,
    pub font_height_iu: i64,
    pub normalized: bool,
    pub used_constructor_justification: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SchematicDocumentationNativeBoxMargins {
    /// Left, top, right, bottom, in original native IU.
    pub values_iu: [i64; 4],
    pub used_legacy_default: bool,
    pub normalized: bool,
    pub clamped: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct SchematicDocumentationNativeBoxFrame {
    pub start: SchematicNativeLoadedPoint,
    pub end: SchematicNativeLoadedPoint,
    /// Stored raw native text angle, with no free-text KeepUpright step.
    pub angle_degrees: f64,
    pub used_default_position: bool,
    pub used_legacy_start: bool,
    pub used_legacy_end: bool,
    pub effects: Result<SchematicDocumentationNativeBoxEffects, SourceBundleError>,
    pub margins: Result<SchematicDocumentationNativeBoxMargins, SourceBundleError>,
}

impl SchematicDocumentationReader<'_, '_> {
    pub fn native_text_box_frame(
        &mut self,
        selector: SchematicDocumentationSelector,
    ) -> Result<Option<SchematicDocumentationNativeBoxFrame>, SourceBundleError> {
        if selector.kind != SchematicDocumentationKind::TextBox {
            return Err(failure(
                self.view.path,
                SourceBundleErrorKind::Contract,
                "native_text_box_frame requires an original text-box selector",
            ));
        }
        let Some(&index) = self.view.index.get(&selector) else {
            return Ok(None);
        };
        self.budget.row()?;
        let fields = Fields::new(
            &self.view.source[self.view.rows[index].1.range.clone()],
            self.view.path,
            &mut self.budget,
        )?;
        native_frame(&fields, &mut self.budget).map(Some)
    }
}

pub(super) fn native_frame(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<SchematicDocumentationNativeBoxFrame, SourceBundleError> {
    let pose = facts::pose(fields, budget)?;
    let legacy_start = facts::point(fields, "start", budget)?;
    let legacy_end = facts::point(fields, "end", budget)?;
    let size = facts::point(fields, "size", budget)?;
    let at_order = fields
        .spans
        .iter()
        .position(|span| span.head.as_deref() == Some("at"));
    let start_order = fields
        .spans
        .iter()
        .position(|span| span.head.as_deref() == Some("start"));
    let used_legacy_start = start_order.is_some() && (at_order.is_none() || start_order > at_order);
    let used_default_position = pose.at.is_none() && legacy_start.is_none();
    let start = if used_legacy_start {
        legacy_start
    } else {
        pose.at
    }
    .unwrap_or(SchematicNativeLoadedPoint {
        at: SchematicPoint { x_iu: 0, y_iu: 0 },
        normalized: false,
        clamped: false,
    });
    let end = match (legacy_end, size) {
        (Some(end), _) => end,
        (None, Some(size)) => {
            let sum = |a: i64, b: i64| {
                a.checked_add(b)
                    .filter(|sum| i32::try_from(*sum).is_ok())
                    .ok_or_else(|| {
                        content(
                            fields.path,
                            "native box position+size exceeds defined int32 arithmetic",
                        )
                    })
            };
            SchematicNativeLoadedPoint {
                at: SchematicPoint {
                    x_iu: sum(start.at.x_iu, size.at.x_iu)?,
                    y_iu: sum(start.at.y_iu, size.at.y_iu)?,
                },
                normalized: start.normalized || size.normalized,
                clamped: start.clamped || size.clamped,
            }
        }
        (None, None) => return Err(content(fields.path, "native box requires end or size")),
    };
    let effects = facet(native_effects(fields, budget))?;
    let margins = facet(native_margins(fields, &effects, budget))?;
    Ok(SchematicDocumentationNativeBoxFrame {
        start,
        end,
        angle_degrees: pose.authored_angle_degrees.unwrap_or(0.),
        used_default_position,
        used_legacy_start,
        used_legacy_end: legacy_end.is_some(),
        effects,
        margins,
    })
}

fn native_effects(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<SchematicDocumentationNativeBoxEffects, SourceBundleError> {
    let form = fields.form("effects", budget)?;
    let flags = form
        .as_ref()
        .map(|form| native_effects_syntax(form, fields.path))
        .transpose()?;
    let source = form
        .map(|form| facts::effects_from_form(form, fields.path))
        .transpose()?
        .flatten();
    let used_constructor_justification = source.is_none();
    let mut effects = source.unwrap_or_else(|| KiCadTextEffects {
        justify: vec!["left".into(), "top".into()],
        ..Default::default()
    });
    let flags_normalized = flags.is_some_and(|flags| {
        let changed = effects.font.bold != flags.0
            || effects.font.italic != flags.1
            || effects.hidden != flags.2;
        effects.font.bold = flags.0;
        effects.font.italic = flags.1;
        effects.hidden = flags.2;
        changed
    });
    if effects.justify.iter().any(|value| {
        !matches!(
            value.as_str(),
            "left" | "right" | "top" | "bottom" | "mirror"
        )
    }) {
        return Err(content(
            fields.path,
            "native box justify has an unsupported authored token",
        ));
    }
    // SetHoriz/VertJustify replace the prior state in original token order.
    // The native-only facet returns actual final axes; raw authored tokens stay
    // available from record.effects. Mirror does not change schematic axes.
    let (mut horizontal, mut vertical) = (None, None);
    for value in &effects.justify {
        match value.as_str() {
            "left" => horizontal = Some("left"),
            "right" => horizontal = Some("right"),
            "top" => vertical = Some("top"),
            "bottom" => vertical = Some("bottom"),
            _ => {}
        }
    }
    let justify = horizontal
        .into_iter()
        .chain(vertical)
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let justify_normalized = effects.justify != justify;
    effects.justify = justify;
    let loaded = |mm: f64| crate::schematic_native_load::loaded_number(mm, fields.path);
    let width = loaded(effects.font.size_x)?;
    let height = loaded(effects.font.size_y)?;
    // EDA_TEXT::SetTextSize uses 0.001..250mm safety limits in schematic IU.
    let width_iu = width.iu.clamp(10, 2_500_000);
    let height_iu = height.iu.clamp(10, 2_500_000);
    let mut normalized = flags_normalized
        || justify_normalized
        || width.normalized
        || height.normalized
        || width.clamped
        || height.clamped
        || width_iu != width.iu
        || height_iu != height.iu;
    effects.font.size_x = width_iu as f64 / 10_000.;
    effects.font.size_y = height_iu as f64 / 10_000.;
    if let Some(thickness) = effects.font.thickness {
        let thickness = loaded(thickness)?;
        normalized |= thickness.normalized || thickness.clamped;
        effects.font.thickness = Some(thickness.iu as f64 / 10_000.);
    }
    Ok(SchematicDocumentationNativeBoxEffects {
        effects,
        font_width_iu: width_iu,
        font_height_iu: height_iu,
        normalized,
        used_constructor_justification,
    })
}

/// The raw shared decoder remains unchanged. Native effects require keyword
/// heads/boolean keywords and NUMBER tokens; empty flag lists default totrue.
fn native_effects_syntax(form: &Sexp, path: &str) -> Result<(bool, bool, bool), SourceBundleError> {
    fn keyword<'a>(form: &'a Sexp, path: &str) -> Result<&'a str, SourceBundleError> {
        match list(form).first() {
            Some(Sexp::Atom(value)) => Ok(value.as_str()),
            _ => Err(content(path, "native effects require bare keyword heads")),
        }
    }
    fn boolean(form: &Sexp, path: &str) -> Result<bool, SourceBundleError> {
        match &list(form)[1..] {
            [] => Ok(true),
            [Sexp::Atom(value)] if value == "yes" => Ok(true),
            [Sexp::Atom(value)] if value == "no" => Ok(false),
            _ => Err(content(
                path,
                "native effects boolean requires bare yes/no or an absent value",
            )),
        }
    }
    if keyword(form, path)? != "effects" {
        return Err(content(path, "native effects block required"));
    }
    let (mut bold, mut italic, mut hidden) = (false, false, false);
    for value in list(form).iter().skip(1) {
        if matches!(value,Sexp::Atom(value) if value=="hide") {
            hidden = true;
            continue;
        }
        match keyword(value, path)? {
            "hide" => hidden = boolean(value, path)?,
            "font" => {
                for value in list(value).iter().skip(1) {
                    match value {
                        Sexp::Atom(value) if value == "bold" => {
                            bold = true;
                            continue;
                        }
                        Sexp::Atom(value) if value == "italic" => {
                            italic = true;
                            continue;
                        }
                        _ => {}
                    }
                    match keyword(value, path)? {
                        "bold" => bold = boolean(value, path)?,
                        "italic" => italic = boolean(value, path)?,
                        "size" | "thickness" | "line_spacing" | "color" => {
                            for number_value in list(value).iter().skip(1) {
                                number(Some(number_value), path)?;
                            }
                        }
                        "face" => {}
                        _ => return Err(content(path, "unsupported native font keyword")),
                    }
                }
            }
            "justify" => {
                for value in list(value).iter().skip(1) {
                    if !matches!(value,Sexp::Atom(value) if matches!(value.as_str(),"left"|"right"|"top"|"bottom"|"mirror"))
                    {
                        return Err(content(path, "native justify requires bare known keywords"));
                    }
                }
            }
            "href" => {}
            _ => return Err(content(path, "unsupported native effects keyword")),
        }
    }
    Ok((bold, italic, hidden))
}

fn native_margins(
    fields: &Fields<'_>,
    effects: &Result<SchematicDocumentationNativeBoxEffects, SourceBundleError>,
    budget: &mut Budget<'_>,
) -> Result<SchematicDocumentationNativeBoxMargins, SourceBundleError> {
    if let Some(form) = fields.form("margins", budget)? {
        if list(&form).len() != 5 {
            return Err(content(fields.path, "four native box margins required"));
        }
        let mut values = [0i64; 4];
        let (mut normalized, mut clamped) = (false, false);
        for (i, value) in values.iter_mut().enumerate() {
            let loaded = crate::schematic_native_load::loaded_number(
                number(list(&form).get(i + 1), fields.path)?,
                fields.path,
            )?;
            *value = loaded.iu;
            normalized |= loaded.normalized;
            clamped |= loaded.clamped;
        }
        return Ok(SchematicDocumentationNativeBoxMargins {
            values_iu: values,
            used_legacy_default: false,
            normalized,
            clamped,
        });
    }
    let effects = effects.as_ref().map_err(Clone::clone)?;
    let stroke = facts::stroke(fields, budget)?;
    // No stroke block preserves constructor width0. A present block starts
    // with parser width6mil, even if it has only a type/color child.
    let width = raw_stroke_width(stroke, 0, fields.path)?;
    let half_stroke = width.iu as f64 / 2.;
    let text_margin = effects.font_height_iu as f64 * 0.75;
    let margin = half_stroke.round() as i64 + text_margin.round() as i64;
    Ok(SchematicDocumentationNativeBoxMargins {
        values_iu: [margin; 4],
        used_legacy_default: true,
        normalized: effects.normalized
            || width.normalized
            || half_stroke != half_stroke.round()
            || text_margin != text_margin.round(),
        clamped: width.clamped,
    })
}

pub(super) fn raw_stroke_width(
    stroke: Option<SchematicDocumentationStroke>,
    constructor_width: i64,
    path: &str,
) -> Result<SchematicNativeLoadedNumber, SourceBundleError> {
    let (iu, normalized, clamped) = match stroke {
        None => (constructor_width, false, false),
        Some(stroke) => match stroke.width_mm {
            None => (1524, false, false),
            Some(width) => {
                let scaled = width * 10_000.;
                if !scaled.is_finite()
                    || scaled.round() < i64::MIN as f64
                    || scaled.round() >= -(i64::MIN as f64)
                {
                    return Err(content(
                        path,
                        "native margin stroke width exceeds defined llround input",
                    ));
                }
                let bounded = scaled
                    .round()
                    .clamp(f64::from(i32::MIN), f64::from(i32::MAX));
                (
                    bounded as i64,
                    width != bounded / 10_000.,
                    scaled.round() != bounded,
                )
            }
        },
    };
    Ok(SchematicNativeLoadedNumber {
        iu,
        normalized,
        clamped,
    })
}

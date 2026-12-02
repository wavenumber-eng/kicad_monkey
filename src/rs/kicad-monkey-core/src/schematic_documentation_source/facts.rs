//! Typed authored fields. Loaded points use sheet +Y-down; angles are authored
//! values and do not claim native KeepUpright or text-box reconstruction.
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct SchematicDocumentationPose {
    pub at: Option<SchematicNativeLoadedPoint>,
    pub authored_angle_degrees: Option<f64>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum SchematicDocumentationGeometry {
    Text(SchematicDocumentationPose),
    TextBox {
        pose: SchematicDocumentationPose,
        legacy_start: Option<SchematicNativeLoadedPoint>,
        legacy_end: Option<SchematicNativeLoadedPoint>,
        size: Option<SchematicNativeLoadedPoint>,
        margins: Option<[SchematicNativeLoadedNumber; 4]>,
    },
    Polyline(Vec<SchematicNativeLoadedPoint>),
    Rectangle {
        start: SchematicNativeLoadedPoint,
        end: SchematicNativeLoadedPoint,
        authored_corner_radius: Option<f64>,
    },
    Circle {
        center: SchematicNativeLoadedPoint,
        radius: SchematicNativeLoadedNumber,
    },
    Arc {
        start: SchematicNativeLoadedPoint,
        mid: SchematicNativeLoadedPoint,
        end: SchematicNativeLoadedPoint,
    },
    Bezier([SchematicNativeLoadedPoint; 4]),
    Ellipse {
        center: SchematicNativeLoadedPoint,
        major_radius: SchematicNativeLoadedNumber,
        minor_radius: SchematicNativeLoadedNumber,
        rotation_angle_degrees: f64,
    },
    EllipseArc {
        center: SchematicNativeLoadedPoint,
        major_radius: SchematicNativeLoadedNumber,
        minor_radius: SchematicNativeLoadedNumber,
        rotation_angle_degrees: f64,
        start_angle_degrees: f64,
        end_angle_degrees: f64,
    },
    Image {
        at: Option<SchematicNativeLoadedPoint>,
    },
}
#[derive(Clone, Debug, PartialEq)]
pub struct SchematicDocumentationStroke {
    /// Authored millimetres; absent, negative and zero remain distinct.
    pub width_mm: Option<f64>,
    /// Raw authored token, before native old-file default overrides.
    pub style: Option<SchematicWireLineStyle>,
    pub color: Option<KiCadColor>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicDocumentationFillKind {
    None,
    Outline,
    Background,
    Color,
    Hatch,
    ReverseHatch,
    CrossHatch,
}
#[derive(Clone, Debug, PartialEq)]
pub struct SchematicDocumentationFill {
    pub kind: Option<SchematicDocumentationFillKind>,
    pub color: Option<KiCadColor>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicDocumentationGroup {
    pub name: Option<String>,
    /// Original source UUID keys, not references to any model identities.
    pub members: Vec<String>,
    pub lib_id: Option<String>,
    /// Authored extension only; this does not claim native parser support.
    pub locked: Option<bool>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicDocumentationFlags {
    pub locked: Option<bool>,
    pub exclude_from_sim: Option<bool>,
    pub in_bom: Option<bool>,
    pub on_board: Option<bool>,
    pub dnp: Option<bool>,
}

pub(super) fn scalar(
    fields: &Fields<'_>,
    key: &str,
    budget: &mut Budget<'_>,
) -> Result<Option<String>, SourceBundleError> {
    let Some(form) = fields.form(key, budget)? else {
        return Ok(None);
    };
    if list(&form).len() != 2 {
        return Err(content(fields.path, format!("{key} requires one scalar")));
    }
    list(&form)
        .get(1)
        .and_then(text)
        .map(|value| Some(value.to_owned()))
        .ok_or_else(|| {
            content(
                fields.path,
                format!("{key} requires an authored string or atom"),
            )
        })
}
pub(super) fn leading(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<String, SourceBundleError> {
    leading_optional(fields, budget)?
        .ok_or_else(|| content(fields.path, "documentation requires leading text"))
}
fn leading_optional(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<Option<String>, SourceBundleError> {
    budget.scan(fields.source.len())?;
    let mut tokens = Lexer::new(fields.source);
    for _ in 0..2 {
        tokens
            .next()
            .ok_or_else(|| content(fields.path, "missing documentation header"))?
            .map_err(|error| sexpr_error(fields.path, error))?;
    }
    let token = tokens
        .next()
        .ok_or_else(|| content(fields.path, "documentation requires leading text"))?
        .map_err(|error| sexpr_error(fields.path, error))?;
    match token.kind {
        TokenKind::QuotedString => Ok(Some(decode_quoted(token.lexeme))),
        TokenKind::Atom | TokenKind::Integer | TokenKind::Float => {
            Ok(Some(token.lexeme.to_owned()))
        }
        TokenKind::Left | TokenKind::Right => Ok(None),
    }
}
fn child<'a>(form: &'a Sexp, key: &str, path: &str) -> Result<Option<&'a Sexp>, SourceBundleError> {
    let mut matching = list(form)
        .iter()
        .skip(1)
        .filter(|form| list(form).first().and_then(text) == Some(key));
    let value = matching.next();
    if matching.next().is_some() {
        return Err(content(path, format!("ambiguous {key}")));
    }
    Ok(value)
}
fn one_number(form: &Sexp, path: &str) -> Result<f64, SourceBundleError> {
    if list(form).len() != 2 {
        return Err(content(path, "one numeric scalar required"));
    }
    number(list(form).get(1), path)
}
fn loaded(
    value: Option<&Sexp>,
    path: &str,
) -> Result<SchematicNativeLoadedNumber, SourceBundleError> {
    crate::schematic_native_load::loaded_number(number(value, path)?, path)
}
fn point_form(
    form: &Sexp,
    path: &str,
    budget: &mut Budget<'_>,
) -> Result<SchematicNativeLoadedPoint, SourceBundleError> {
    if list(form).len() != 3 {
        return Err(content(
            path,
            "documentation point requires two coordinates",
        ));
    }
    budget.points(1)?;
    let (x, y) = (
        loaded(list(form).get(1), path)?,
        loaded(list(form).get(2), path)?,
    );
    Ok(SchematicNativeLoadedPoint {
        at: SchematicPoint {
            x_iu: x.iu,
            y_iu: y.iu,
        },
        normalized: x.normalized || y.normalized,
        clamped: x.clamped || y.clamped,
    })
}
pub(super) fn point(
    fields: &Fields<'_>,
    key: &str,
    budget: &mut Budget<'_>,
) -> Result<Option<SchematicNativeLoadedPoint>, SourceBundleError> {
    fields
        .form(key, budget)?
        .map(|form| point_form(&form, fields.path, budget))
        .transpose()
}
fn required_point(
    fields: &Fields<'_>,
    key: &str,
    budget: &mut Budget<'_>,
) -> Result<SchematicNativeLoadedPoint, SourceBundleError> {
    point(fields, key, budget)?
        .ok_or_else(|| content(fields.path, format!("documentation {key} required")))
}
pub(super) fn pose(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<SchematicDocumentationPose, SourceBundleError> {
    let Some(mut form) = fields.form("at", budget)? else {
        return Ok(SchematicDocumentationPose {
            at: None,
            authored_angle_degrees: None,
        });
    };
    let arity = list(&form).len();
    if arity != 4 {
        return Err(content(
            fields.path,
            "text at requires x, y and authored angle",
        ));
    }
    let angle = number(list(&form).get(3), fields.path)?;
    let Sexp::List(values) = &mut form else {
        unreachable!()
    };
    values.pop();
    Ok(SchematicDocumentationPose {
        at: Some(point_form(&form, fields.path, budget)?),
        authored_angle_degrees: Some(angle),
    })
}
fn points(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<Vec<SchematicNativeLoadedPoint>, SourceBundleError> {
    let form = fields
        .form("pts", budget)?
        .ok_or_else(|| content(fields.path, "documentation pts required"))?;
    let forms = &list(&form)[1..];
    // Fields::form already charges all candidate points before the AST itself.
    let mut values = Vec::new();
    values
        .try_reserve_exact(forms.len())
        .map_err(|_| resource(fields.path, "documentation point allocation failed"))?;
    for form in forms {
        if list(form).first().and_then(text) != Some("xy") || list(form).len() != 3 {
            return Err(content(fields.path, "documentation pts requires xy pairs"));
        }
        let (x, y) = (
            loaded(list(form).get(1), fields.path)?,
            loaded(list(form).get(2), fields.path)?,
        );
        values.push(SchematicNativeLoadedPoint {
            at: SchematicPoint {
                x_iu: x.iu,
                y_iu: y.iu,
            },
            normalized: x.normalized || y.normalized,
            clamped: x.clamped || y.clamped,
        });
    }
    Ok(values)
}
pub(super) fn geometry(
    fields: &Fields<'_>,
    kind: SchematicDocumentationKind,
    budget: &mut Budget<'_>,
) -> Result<Option<SchematicDocumentationGeometry>, SourceBundleError> {
    use SchematicDocumentationGeometry as G;
    use SchematicDocumentationKind as K;
    Ok(Some(match kind {
        K::Text => G::Text(pose(fields, budget)?),
        K::TextBox => {
            let pose = pose(fields, budget)?;
            let legacy_start = point(fields, "start", budget)?;
            let legacy_end = point(fields, "end", budget)?;
            let size = point(fields, "size", budget)?;
            let margins = fields
                .form("margins", budget)?
                .map(|form| {
                    if list(&form).len() != 5 {
                        return Err(content(fields.path, "four authored margins required"));
                    }
                    Ok([
                        loaded(list(&form).get(1), fields.path)?,
                        loaded(list(&form).get(2), fields.path)?,
                        loaded(list(&form).get(3), fields.path)?,
                        loaded(list(&form).get(4), fields.path)?,
                    ])
                })
                .transpose()?;
            G::TextBox {
                pose,
                legacy_start,
                legacy_end,
                size,
                margins,
            }
        }
        K::Polyline => G::Polyline(points(fields, budget)?),
        K::Bezier => G::Bezier(
            points(fields, budget)?
                .try_into()
                .map_err(|_| content(fields.path, "Bezier requires four authored points"))?,
        ),
        K::Rectangle => G::Rectangle {
            start: required_point(fields, "start", budget)?,
            end: required_point(fields, "end", budget)?,
            authored_corner_radius: fields
                .form("radius", budget)?
                .map(|form| one_number(&form, fields.path))
                .transpose()?,
        },
        K::Circle => G::Circle {
            center: required_point(fields, "center", budget)?,
            radius: crate::schematic_native_load::loaded_number(
                one_number(
                    &fields
                        .form("radius", budget)?
                        .ok_or_else(|| content(fields.path, "circle radius required"))?,
                    fields.path,
                )?,
                fields.path,
            )?,
        },
        K::Arc => G::Arc {
            start: required_point(fields, "start", budget)?,
            mid: required_point(fields, "mid", budget)?,
            end: required_point(fields, "end", budget)?,
        },
        K::Ellipse => ellipse_geometry(fields, false, budget)?,
        K::EllipseArc => ellipse_geometry(fields, true, budget)?,
        K::Image => G::Image {
            at: point(fields, "at", budget)?,
        },
        K::Group | K::Table => return Ok(None),
        K::RuleArea => {
            return Err(content(
                fields.path,
                "rule area requires checked shape fields",
            ));
        }
    }))
}

fn ellipse_geometry(
    fields: &Fields<'_>,
    is_arc: bool,
    budget: &mut Budget<'_>,
) -> Result<SchematicDocumentationGeometry, SourceBundleError> {
    let label = if is_arc { "ellipse_arc" } else { "ellipse" };
    let center = required_point(fields, "center", budget)?;
    let major_radius = crate::schematic_native_load::loaded_number(
        one_number(
            &fields
                .form("major_radius", budget)?
                .ok_or_else(|| content(fields.path, format!("{label} major_radius required")))?,
            fields.path,
        )?,
        fields.path,
    )?;
    let minor_radius = crate::schematic_native_load::loaded_number(
        one_number(
            &fields
                .form("minor_radius", budget)?
                .ok_or_else(|| content(fields.path, format!("{label} minor_radius required")))?,
            fields.path,
        )?,
        fields.path,
    )?;
    let rotation_angle_degrees = fields
        .form("rotation_angle", budget)?
        .map(|form| one_number(&form, fields.path))
        .transpose()?
        .unwrap_or(0.0);
    if is_arc {
        let start_angle_degrees = fields
            .form("start_angle", budget)?
            .map(|form| one_number(&form, fields.path))
            .transpose()?
            .unwrap_or(0.0);
        let end_angle_degrees = fields
            .form("end_angle", budget)?
            .map(|form| one_number(&form, fields.path))
            .transpose()?
            .unwrap_or(90.0);
        Ok(SchematicDocumentationGeometry::EllipseArc {
            center,
            major_radius,
            minor_radius,
            rotation_angle_degrees,
            start_angle_degrees,
            end_angle_degrees,
        })
    } else {
        Ok(SchematicDocumentationGeometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            rotation_angle_degrees,
        })
    }
}
fn color(form: &Sexp, path: &str) -> Result<KiCadColor, SourceBundleError> {
    if list(form).len() != 5 {
        return Err(content(path, "authored color requires RGBA"));
    }
    let byte = |index: usize| -> Result<i64, SourceBundleError> {
        let value = number(list(form).get(index), path)?;
        if value.fract() != 0. || !(0. ..=255.).contains(&value) {
            return Err(content(path, "authored RGB outside integer byte range"));
        }
        Ok(value as i64)
    };
    let alpha = number(list(form).get(4), path)?;
    if !(0. ..=1.).contains(&alpha) {
        return Err(content(path, "authored alpha outside 0..1"));
    }
    Ok(KiCadColor {
        red: byte(1)?,
        green: byte(2)?,
        blue: byte(3)?,
        alpha,
    })
}
fn atom_child<'a>(
    form: &'a Sexp,
    key: &str,
    path: &str,
) -> Result<Option<&'a str>, SourceBundleError> {
    let Some(form) = child(form, key, path)? else {
        return Ok(None);
    };
    if list(form).len() != 2 {
        return Err(content(path, format!("{key} requires one token")));
    }
    list(form)
        .get(1)
        .and_then(text)
        .map(Some)
        .ok_or_else(|| content(path, format!("{key} requires token")))
}
pub(super) fn stroke(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<Option<SchematicDocumentationStroke>, SourceBundleError> {
    let Some(form) = fields.form("stroke", budget)? else {
        return Ok(None);
    };
    let width_mm = child(&form, "width", fields.path)?
        .map(|form| one_number(form, fields.path))
        .transpose()?;
    let style = atom_child(&form, "type", fields.path)?
        .map(|token| {
            Ok(match token {
                "default" => SchematicWireLineStyle::Default,
                "solid" => SchematicWireLineStyle::Solid,
                "dash" => SchematicWireLineStyle::Dash,
                "dot" => SchematicWireLineStyle::Dot,
                "dash_dot" => SchematicWireLineStyle::DashDot,
                "dash_dot_dot" => SchematicWireLineStyle::DashDotDot,
                _ => return Err(content(fields.path, "unknown authored stroke token")),
            })
        })
        .transpose()?;
    let color = child(&form, "color", fields.path)?
        .map(|form| color(form, fields.path))
        .transpose()?;
    Ok(Some(SchematicDocumentationStroke {
        width_mm,
        style,
        color,
    }))
}
pub(super) fn fill(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<Option<SchematicDocumentationFill>, SourceBundleError> {
    let Some(form) = fields.form("fill", budget)? else {
        return Ok(None);
    };
    let kind = atom_child(&form, "type", fields.path)?
        .map(|token| {
            Ok(match token {
                "none" => SchematicDocumentationFillKind::None,
                "outline" => SchematicDocumentationFillKind::Outline,
                "background" => SchematicDocumentationFillKind::Background,
                "color" => SchematicDocumentationFillKind::Color,
                "hatch" => SchematicDocumentationFillKind::Hatch,
                "reverse_hatch" => SchematicDocumentationFillKind::ReverseHatch,
                "cross_hatch" => SchematicDocumentationFillKind::CrossHatch,
                _ => return Err(content(fields.path, "unknown authored fill token")),
            })
        })
        .transpose()?;
    let color = child(&form, "color", fields.path)?
        .map(|form| color(form, fields.path))
        .transpose()?;
    Ok(Some(SchematicDocumentationFill { kind, color }))
}
pub(super) fn line_ending(
    fields: &Fields<'_>,
    key: &str,
    budget: &mut Budget<'_>,
) -> Result<Option<crate::line_ending::LineEnding>, SourceBundleError> {
    let Some(form) = fields.form(key, budget)? else {
        return Ok(None);
    };
    Ok(crate::line_ending::parse_line_ending_sexp(&form))
}
pub(super) fn optional_flag(
    fields: &Fields<'_>,
    key: &str,
    budget: &mut Budget<'_>,
) -> Result<Option<bool>, SourceBundleError> {
    let Some(form) = fields.form(key, budget)? else {
        return Ok(None);
    };
    match list(&form) {
        [_] => Ok(Some(true)),
        [_, value] => match text(value) {
            Some("yes") => Ok(Some(true)),
            Some("no") => Ok(Some(false)),
            _ => Err(content(fields.path, format!("{key} requires yes/no"))),
        },
        _ => Err(content(fields.path, format!("{key} requires yes/no"))),
    }
}
pub(super) fn effects(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<Option<KiCadTextEffects>, SourceBundleError> {
    let Some(form) = fields.form("effects", budget)? else {
        return Ok(None);
    };
    effects_from_form(form, fields.path)
}
pub(super) fn effects_from_form(
    form: Sexp,
    path: &str,
) -> Result<Option<KiCadTextEffects>, SourceBundleError> {
    // The shared decoder intentionally supplies defaults/first matches for its
    // older callers. This checked authored view refuses competing explicit
    // blocks and malformed present values before delegating to it.
    for key in ["font", "justify", "href", "hide"] {
        unique_effect_child(&form, key, path)?;
    }
    if let Some(font) = child(&form, "font", path)? {
        for (key, arity) in [
            ("face", 2),
            ("size", 3),
            ("thickness", 2),
            ("line_spacing", 2),
            ("color", 5),
        ] {
            unique_effect_child(font, key, path)?;
            if let Some(value) = child(font, key, path)? {
                if list(value).len() != arity {
                    return Err(content(
                        path,
                        format!("font {key} has invalid authored arity"),
                    ));
                }
                if key == "color" {
                    color(value, path)?;
                }
                if key == "face" && list(value).get(1).and_then(text).is_none() {
                    return Err(content(path, "font face requires an authored string"));
                }
            }
        }
        for key in ["bold", "italic"] {
            validate_effect_flag(font, key, path)?;
        }
    }
    validate_effect_flag(&form, "hide", path)?;
    if let Some(href) = child(&form, "href", path)?
        && (list(href).len() != 2 || list(href).get(1).and_then(text).is_none())
    {
        return Err(content(path, "href requires one authored string"));
    }
    if let Some(justify) = child(&form, "justify", path)?
        && list(justify)
            .iter()
            .skip(1)
            .any(|value| text(value).is_none())
    {
        return Err(content(path, "justify requires authored tokens"));
    }
    let wrapper = Sexp::List(vec![Sexp::Atom("documentation".into()), form]);
    crate::text_metadata::parse_text_effects(&wrapper).map_err(|error| sexpr_error(path, error))
}
fn unique_effect_child(form: &Sexp, key: &str, path: &str) -> Result<(), SourceBundleError> {
    if !matches!(key, "bold" | "italic" | "hide")
        && list(form)
            .iter()
            .skip(1)
            .any(|value| text(value) == Some(key))
    {
        return Err(content(
            path,
            format!("authored effects {key} requires a child block"),
        ));
    }
    let count = list(form)
        .iter()
        .skip(1)
        .filter(|value| text(value) == Some(key) || list(value).first().and_then(text) == Some(key))
        .count();
    if count > 1 {
        return Err(content(path, format!("ambiguous authored effects {key}")));
    }
    Ok(())
}
fn validate_effect_flag(form: &Sexp, key: &str, path: &str) -> Result<(), SourceBundleError> {
    unique_effect_child(form, key, path)?;
    if let Some(value) = child(form, key, path)?
        && list(value).len() != 1
        && (list(value).len() != 2
            || !matches!(list(value).get(1).and_then(text), Some("yes" | "no")))
    {
        return Err(content(
            path,
            format!("{key} requires authored yes/no or a flag"),
        ));
    }
    Ok(())
}
fn bool_field(
    fields: &Fields<'_>,
    key: &str,
    budget: &mut Budget<'_>,
) -> Result<Option<bool>, SourceBundleError> {
    scalar(fields, key, budget)?
        .map(|value| match value.as_str() {
            "yes" => Ok(true),
            "no" => Ok(false),
            _ => Err(content(fields.path, format!("{key} requires yes/no"))),
        })
        .transpose()
}
pub(super) fn flags(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<SchematicDocumentationFlags, SourceBundleError> {
    Ok(SchematicDocumentationFlags {
        locked: bool_field(fields, "locked", budget)?,
        exclude_from_sim: bool_field(fields, "exclude_from_sim", budget)?,
        in_bom: bool_field(fields, "in_bom", budget)?,
        on_board: bool_field(fields, "on_board", budget)?,
        dnp: bool_field(fields, "dnp", budget)?,
    })
}
pub(super) fn group(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<SchematicDocumentationGroup, SourceBundleError> {
    let name = leading_optional(fields, budget)?;
    let members = fields
        .form("members", budget)?
        .ok_or_else(|| content(fields.path, "group members required"))?;
    let values = &list(&members)[1..];
    // Fields::form already charges all candidate members before AST allocation.
    let mut keys = Vec::new();
    keys.try_reserve_exact(values.len())
        .map_err(|_| resource(fields.path, "documentation group allocation failed"))?;
    for member in values {
        keys.push(
            text(member)
                .ok_or_else(|| content(fields.path, "group member requires authored UUID key"))?
                .to_owned(),
        );
    }
    Ok(SchematicDocumentationGroup {
        name,
        members: keys,
        lib_id: scalar(fields, "lib_id", budget)?,
        locked: bool_field(fields, "locked", budget)?,
    })
}
pub(super) fn custom_properties(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<BTreeMap<String, String>, SourceBundleError> {
    let mut props = BTreeMap::new();
    for span in fields
        .spans
        .iter()
        .filter(|span| span.head.as_deref() == Some("custom_property"))
    {
        let slice = &fields.source[span.range.clone()];
        budget.preflight(slice)?;
        budget.scan(slice.len())?;
        let form = parse(slice).map_err(|error| sexpr_error(fields.path, error))?;
        let items = list(&form);
        if items.len() >= 3
            && let (Some(key), Some(val)) = (text(&items[1]), text(&items[2]))
        {
            props.insert(key.to_owned(), val.to_owned());
        }
    }
    Ok(props)
}

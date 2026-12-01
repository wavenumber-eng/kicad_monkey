use super::*;
use crate::sexpr::{Sexp, parse};

pub(super) fn record<'a>(
    source: &'a str,
    path: &str,
    selector: SchematicBusSourceSelector,
    range: std::ops::Range<usize>,
    budget: &mut Budget<'_>,
    qualify_vectors: bool,
) -> Result<SchematicBusSourceRecord<'a>, SourceBundleError> {
    let text = &source[range.clone()];
    // Existing close-to-source UUID/stroke helpers scan selected children. Charge
    // their bounded repeated reads as well as this one selected AST parse.
    budget.scan(
        text.len()
            .checked_mul(12)
            .ok_or_else(|| resource(path, "bus selected scan overflow"))?,
    )?;
    budget.work(text.len())?;
    let uuid = facet(crate::schematic_connection_source::optional_uuid(
        text, path,
    ))?;
    let stroke = if matches!(
        selector.kind,
        SchematicBusSourceKind::Bus | SchematicBusSourceKind::Entry
    ) {
        facet(crate::schematic_connection_source::stroke(text, path))?
    } else {
        Ok(None)
    };
    let parsed = facet(parse(text).map_err(|error| sexpr_error(path, error)).and_then(|form| {
        if !matches!(list(&form).first(), Some(Sexp::Atom(head)) if head==selector.kind.as_str()) {
            return Err(content(path, "quoted or competing root role is outside the checked native bus profile"));
        }
        Ok(form)
    }))?;
    let geometry = facet(
        parsed
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|form| geometry(form, selector.kind, path)),
    )?;
    let native_bus_hit_radius_iu = facet(parsed.as_ref().map_err(Clone::clone).and_then(|form| {
        if selector.kind != SchematicBusSourceKind::Bus {
            return Ok(None);
        }
        let Some(stroke) = child(form, "stroke", path)? else {
            return Ok(None);
        };
        let Some(width) = child(stroke, "width", path)? else {
            return Ok(None);
        };
        let value = number(list(width).get(1), path)?;
        let loaded = crate::schematic_native_load::loaded_number(value, path)?;
        if loaded.clamped {
            return Err(content(
                path,
                "clamped explicit bus width has no checked GetBus radius",
            ));
        }
        Ok((loaded.iu > 0).then_some(1 + loaded.iu / 2))
    }))?;
    let label = facet(parsed.as_ref().map_err(Clone::clone).and_then(|form| {
        if !selector.kind.label() {
            return Ok(None);
        }
        let name =
            scalar(list(form).get(1)).ok_or_else(|| content(path, "label text is unavailable"))?;
        if qualify_vectors && (name.contains("${") || name.contains("@{")) {
            return Err(content(
                path,
                "contextual bus/member label is outside the standalone literal profile",
            ));
        }
        Ok(Some(SchematicBusLabelFacts {
            text: name.to_owned(),
            vector: if qualify_vectors {
                vector(name, budget)?
            } else {
                None
            },
        }))
    }))?;
    Ok(SchematicBusSourceRecord {
        selector,
        form: SchematicSourceForm {
            ordinal: selector.ordinal,
            source_range: range,
            source: text,
        },
        uuid,
        geometry,
        stroke,
        native_bus_hit_radius_iu,
        label,
    })
}
pub(super) fn list(value: &Sexp) -> &[Sexp] {
    if let Sexp::List(values) = value {
        values
    } else {
        &[]
    }
}
fn scalar(value: Option<&Sexp>) -> Option<&str> {
    match value? {
        Sexp::Atom(text) | Sexp::Quoted(text) => Some(text),
        _ => None,
    }
}
fn child<'a>(form: &'a Sexp, key: &str, path: &str) -> Result<Option<&'a Sexp>, SourceBundleError> {
    let mut children = list(form)
        .iter()
        .filter(|value| scalar(list(value).first()) == Some(key));
    let child = children.next();
    if children.next().is_some() {
        return Err(content(
            path,
            format!("competing {key} fields are outside the checked bus profile"),
        ));
    }
    if child.is_some_and(|value| !matches!(list(value).first(), Some(Sexp::Atom(_)))) {
        return Err(content(
            path,
            format!("quoted {key} role is outside the checked native bus profile"),
        ));
    }
    Ok(child)
}
fn number(value: Option<&Sexp>, path: &str) -> Result<f64, SourceBundleError> {
    match value {
        Some(Sexp::Integer(value)) => Ok(*value as f64),
        Some(Sexp::Float(value)) => Ok(*value),
        _ => Err(content(
            path,
            "native bus coordinates/width require bare numeric scalars",
        )),
    }
}
fn point(form: &Sexp, path: &str) -> Result<SchematicNativeLoadedPoint, SourceBundleError> {
    if !matches!(list(form).first(), Some(Sexp::Atom(_))) {
        return Err(content(
            path,
            "quoted point role is outside the checked native bus profile",
        ));
    }
    let x = crate::schematic_native_load::loaded_number(number(list(form).get(1), path)?, path)?;
    let y = crate::schematic_native_load::loaded_number(number(list(form).get(2), path)?, path)?;
    Ok(SchematicNativeLoadedPoint {
        at: SchematicPoint {
            x_iu: x.iu,
            y_iu: y.iu,
        },
        normalized: x.normalized || y.normalized,
        clamped: x.clamped || y.clamped,
    })
}
fn at(
    form: &Sexp,
    key: &str,
    default: SchematicPoint,
    path: &str,
) -> Result<SchematicNativeLoadedPoint, SourceBundleError> {
    child(form, key, path)?.map_or(
        Ok(SchematicNativeLoadedPoint {
            at: default,
            normalized: false,
            clamped: false,
        }),
        |form| point(form, path),
    )
}
fn geometry(
    form: &Sexp,
    kind: SchematicBusSourceKind,
    path: &str,
) -> Result<Option<SchematicBusGeometry>, SourceBundleError> {
    use SchematicBusSourceKind as Kind;
    if matches!(kind, Kind::Bus | Kind::Wire) {
        let pts =
            child(form, "pts", path)?.ok_or_else(|| content(path, "bus/wire has no points"))?;
        let points = &list(pts)[1..];
        if points.len() != 2
            || points.iter().any(|value| {
                !matches!(list(value).first(), Some(Sexp::Atom(key)) if key=="xy")
                    || list(value).len() != 3
            })
        {
            return Err(content(
                path,
                "native bus profile requires exactly two original line endpoints",
            ));
        }
        return Ok(Some(SchematicBusGeometry::Line([
            point(&points[0], path)?,
            point(&points[1], path)?,
        ])));
    }
    let zero = SchematicPoint { x_iu: 0, y_iu: 0 };
    if kind == Kind::Entry {
        let start = at(form, "at", zero, path)?;
        let size = at(
            form,
            "size",
            SchematicPoint {
                x_iu: 25_400,
                y_iu: 25_400,
            },
            path,
        )?;
        let end = SchematicPoint {
            x_iu: start
                .at
                .x_iu
                .checked_add(size.at.x_iu)
                .and_then(|v| i32::try_from(v).ok())
                .map(i64::from)
                .ok_or_else(|| {
                    content(
                        path,
                        "native entry endpoint addition exceeds checked int32 profile",
                    )
                })?,
            y_iu: start
                .at
                .y_iu
                .checked_add(size.at.y_iu)
                .and_then(|v| i32::try_from(v).ok())
                .map(i64::from)
                .ok_or_else(|| {
                    content(
                        path,
                        "native entry endpoint addition exceeds checked int32 profile",
                    )
                })?,
        };
        return Ok(Some(SchematicBusGeometry::Entry([
            start,
            SchematicNativeLoadedPoint {
                at: end,
                normalized: start.normalized || size.normalized,
                clamped: start.clamped || size.clamped,
            },
        ])));
    }
    if kind.label_anchor() || matches!(kind, Kind::Junction | Kind::NoConnect) {
        return Ok(Some(SchematicBusGeometry::Point(at(
            form, "at", zero, path,
        )?)));
    }
    Ok(None)
}

fn vector(
    text: &str,
    budget: &mut Budget<'_>,
) -> Result<Option<SchematicBusVectorFacts>, SourceBundleError> {
    let Some(open) = text.find('[') else {
        if text.contains('{') || text.contains('}') {
            return Err(content(
                budget.path,
                "grouped/formatted bus names are outside the checked plain-vector profile",
            ));
        }
        return Ok(None);
    };
    let prefix = &text[..open];
    let tail = text[open + 1..].strip_suffix(']').ok_or_else(|| {
        content(
            budget.path,
            "native suffix/formatted vector is outside the checked plain-vector profile",
        )
    })?;
    if prefix.is_empty()
        || !prefix
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '.' | '/'))
    {
        return Err(content(
            budget.path,
            "quoted, escaped or formatted vector prefix is outside the checked profile",
        ));
    }
    let (first, last) = tail.split_once("..").ok_or_else(|| {
        content(
            budget.path,
            "vector bounds are outside the checked native grammar",
        )
    })?;
    if first.is_empty()
        || last.is_empty()
        || !first
            .bytes()
            .chain(last.bytes())
            .all(|c| c.is_ascii_digit())
    {
        return Err(content(
            budget.path,
            "vector bounds require nonempty native decimal digit strings",
        ));
    }
    let first = first.parse::<i32>().map_err(|_| {
        content(
            budget.path,
            "vector bound exceeds native Windows long profile",
        )
    })?;
    let last = last.parse::<i32>().map_err(|_| {
        content(
            budget.path,
            "vector bound exceeds native Windows long profile",
        )
    })?;
    // KiCad ParseBusVector rejects equal bounds; shared authored width1 support
    // does not turn that native scalar spelling into a vector.
    if first == last {
        return Ok(None);
    }
    let (low, high) = (first.min(last), first.max(last));
    let width = u32::try_from(i64::from(high) - i64::from(low) + 1)
        .map_err(|_| resource(budget.path, "vector width overflow"))?;
    if width as usize > budget.limits.max_vector_width {
        return Err(resource(
            budget.path,
            "vector width limit exceeded before member allocation",
        ));
    }
    budget.slots(width as usize)?;
    Ok(Some(SchematicBusVectorFacts {
        prefix: prefix.to_owned(),
        written_first: first,
        written_last: last,
        low_index: low,
        high_index: high,
        width,
    }))
}

//! Close-to-format schematic paper access, independent of plotting output.
use crate::KiCadPaper;
use crate::sexpr::{Error, ErrorKind, Sexp, parse};
use crate::sexpr_projection::{Selector, scan_form_spans};
use std::collections::BTreeSet;

/// Native schematic PAGE_INFO bounds for custom dimensions (KiCad 9 and 10).
pub const CUSTOM_PAPER_MIN_MM: f64 = 25.4;
pub const CUSTOM_PAPER_MAX_MM: f64 = 3048.0;

/// Read the first authored paper declaration. Missing paper uses KiCad's A4 default.
pub fn schematic_paper(source: &str) -> Result<KiCadPaper, Error> {
    let spans = scan_form_spans(
        source,
        &Selector {
            paths: Some(BTreeSet::from([
                vec!["kicad_sch".into()],
                vec!["kicad_sch".into(), "paper".into()],
            ])),
            min_depth: Some(0),
            max_depth: Some(1),
            ..Selector::default()
        },
    )?;
    if spans
        .iter()
        .filter(|span| span.depth == 0 && span.head.as_deref() == Some("kicad_sch"))
        .count()
        != 1
    {
        return Err(invalid("paper source must be one schematic document"));
    }
    let Some(span) = spans
        .iter()
        .find(|span| span.depth == 1 && span.head.as_deref() == Some("paper"))
    else {
        return Ok(KiCadPaper {
            size: "A4".into(),
            width: None,
            height: None,
            portrait: false,
            source_range: None,
        });
    };
    let form = parse(span.text(source)?)?;
    let Sexp::List(values) = &form else {
        return Err(invalid("paper is not a list"));
    };
    let dimension = |index| -> Result<Option<f64>, Error> {
        match values.get(index) {
            None => Ok(None),
            Some(Sexp::Integer(value)) => Ok(Some(*value as f64)),
            Some(Sexp::Float(value)) if value.is_finite() => Ok(Some(*value)),
            Some(value) if scalar(value) == Some("portrait") => Ok(None),
            _ => Err(invalid("paper dimension is not finite numeric data")),
        }
    };
    Ok(KiCadPaper {
        size: values
            .get(1)
            .and_then(scalar)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| invalid("authored paper declaration has no size name"))?
            .into(),
        width: dimension(2)?,
        height: dimension(3)?,
        portrait: values
            .iter()
            .skip(2)
            .any(|value| scalar(value) == Some("portrait")),
        source_range: Some(span.range.clone()),
    })
}

/// KiCad's effective schematic page extent, after orientation, in nanometres.
/// ISO sizes follow KiCad's mil-rounded PAGE_INFO dimensions, rather than nominal mm.
pub fn schematic_paper_extent_nm(paper: &KiCadPaper) -> Result<(i64, i64), Error> {
    let iso = |width: f64, height: f64| {
        (
            ((width * 1000.0 / 25.4 + 0.5) as i64) * 25_400,
            ((height * 1000.0 / 25.4 + 0.5) as i64) * 25_400,
        )
    };
    let custom = |value: f64| -> Result<i64, Error> {
        if !value.is_finite() {
            return Err(invalid("custom paper dimension is not finite"));
        }
        // Native schematic parsing clamps PAGE_INFO in mm. Fractions survive;
        // the SVG viewport's integer-mil size is not the physical page data.
        Ok((value.clamp(CUSTOM_PAPER_MIN_MM, CUSTOM_PAPER_MAX_MM) * 1_000_000.0).round() as i64)
    };
    let dimensions = match paper.size.as_str() {
        "User" => match (paper.width, paper.height) {
            (Some(width), Some(height)) => (custom(width)?, custom(height)?),
            _ => return Err(invalid("custom paper requires both width and height")),
        },
        "A0" => iso(1189.0, 841.0),
        "A1" => iso(841.0, 594.0),
        "A2" => iso(594.0, 420.0),
        "A3" => iso(420.0, 297.0),
        "A5" => iso(210.0, 148.0),
        "A" | "USLetter" => (279_400_000, 215_900_000),
        "B" => (431_800_000, 279_400_000),
        "C" => (558_800_000, 431_800_000),
        "D" => (863_600_000, 558_800_000),
        "E" => (1_117_600_000, 863_600_000),
        "USLegal" => (355_600_000, 215_900_000),
        "USLedger" => (431_800_000, 279_400_000),
        "A4" => iso(297.0, 210.0),
        _ => return Err(invalid("authored paper name is unsupported")),
    };
    // PAGE_INFO::SetPortrait does not swap an already-portrait page.
    Ok(if paper.portrait && dimensions.0 > dimensions.1 {
        (dimensions.1, dimensions.0)
    } else {
        dimensions
    })
}

fn invalid(message: &'static str) -> Error {
    Error::build(ErrorKind::UnexpectedToken, message)
}

fn scalar(value: &Sexp) -> Option<&str> {
    match value {
        Sexp::Atom(value) | Sexp::Quoted(value) => Some(value),
        _ => None,
    }
}

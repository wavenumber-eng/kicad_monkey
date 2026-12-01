//! Checks that run before anything is written. They return an estimate of
//! the output size so the writer can allocate once.

use super::*;
use crate::sexpr::ErrorKind;
use std::collections::HashSet;

/// KiCad stores schematic coordinates as `int` in 100 nm units.
const MAX_COORDINATE_NM: i64 = i32::MAX as i64 * 100;
/// Fields KiCad writes from library settings rather than from its field list.
const RESERVED_FIELDS: [&str; 3] = ["ki_keywords", "ki_fp_filters", "ki_locked"];

type Check = Result<(), Error>;

struct Budget {
    limits: SymbolAuthoringLimits,
    objects: usize,
    points: usize,
    string_bytes: usize,
}

impl Budget {
    fn objects(&mut self, count: usize) -> Check {
        self.objects = self.objects.saturating_add(count);
        ensure_limit(self.objects <= self.limits.max_objects)
    }

    fn points(&mut self, count: usize) -> Check {
        self.points = self.points.saturating_add(count);
        ensure_limit(self.points <= self.limits.max_points)
    }

    fn string(&mut self, value: &str) -> Check {
        ensure(!value.contains('\0'), "a string contains a NUL character")?;
        self.string_bytes = self.string_bytes.saturating_add(value.len());
        ensure_limit(self.string_bytes <= self.limits.max_string_bytes)
    }

    /// Strings are written once with a few escapes; each object and point
    /// takes roughly a fixed amount of layout.
    fn estimate(&self) -> usize {
        self.string_bytes
            .saturating_add(self.string_bytes / 8)
            .saturating_add(self.objects.saturating_mul(192))
            .saturating_add(self.points.saturating_mul(24))
            .saturating_add(256)
    }
}

pub(super) fn library(
    value: &AuthoredSymbolLibrary,
    limits: SymbolAuthoringLimits,
) -> Result<usize, Error> {
    let mut budget = Budget {
        limits,
        objects: 0,
        points: 0,
        string_bytes: 0,
    };
    budget.string(&value.generator)?;
    budget.string(&value.generator_version)?;
    ensure_limit(value.symbols.len() <= limits.max_symbols)?;
    let mut names = HashSet::with_capacity(value.symbols.len());
    for symbol in &value.symbols {
        ensure(
            names.insert(escape_lib_item_name(&symbol.name)),
            "two symbols have the same name",
        )
        .and_then(|()| self::symbol(symbol, &mut budget))
        .map_err(|error| in_symbol(error, &symbol.name))?;
    }
    Ok(budget.estimate())
}

fn in_symbol(error: Error, name: &str) -> Error {
    if error.kind == ErrorKind::ResourceLimit {
        return error;
    }
    invalid(format!("symbol {name:?}: {}", error.message))
}

fn symbol(value: &AuthoredSymbol, budget: &mut Budget) -> Check {
    ensure(
        !escape_lib_item_name(&value.name).is_empty(),
        "the symbol has no name",
    )?;
    budget.string(&value.name)?;
    body_styles(&value.body_styles, budget)?;
    ensure(
        value.pin_name_offset_nm >= 0,
        "the pin name offset is negative",
    )?;
    coordinate(value.pin_name_offset_nm)?;
    jumper_groups(&value.jumper_pin_groups, budget)?;
    properties(&value.properties, budget)?;
    budget.string(&value.keywords)?;
    footprint_filters(&value.footprint_filters, budget)?;
    unit_names(&value.unit_names, budget)?;
    units(value, budget)
}

fn body_styles(value: &AuthoredSymbolBodyStyles, budget: &mut Budget) -> Check {
    let AuthoredSymbolBodyStyles::Named(names) = value else {
        return Ok(());
    };
    ensure(
        names.len() >= 2,
        "named body styles need at least two names",
    )?;
    let mut seen = HashSet::with_capacity(names.len());
    for name in names {
        ensure(
            !name.is_empty() && seen.insert(name.as_str()),
            "body style names must be non-empty and unique",
        )?;
        budget.string(name)?;
    }
    budget.objects(names.len())
}

fn jumper_groups(groups: &[Vec<String>], budget: &mut Budget) -> Check {
    for group in groups {
        ensure(!group.is_empty(), "a jumper pin group is empty")?;
        for name in group {
            ensure(!name.is_empty(), "a jumper pin group names an empty pin")?;
            budget.string(name)?;
        }
        budget.objects(group.len())?;
    }
    Ok(())
}

fn properties(values: &[AuthoredSymbolProperty], budget: &mut Budget) -> Check {
    let mut seen = HashSet::with_capacity(values.len());
    for value in values {
        ensure(!value.name.is_empty(), "a field has no name")?;
        ensure(
            !RESERVED_FIELDS.contains(&value.name.as_str()),
            "ki_keywords, ki_fp_filters and ki_locked come from the symbol's own settings",
        )?;
        ensure(
            seen.insert(value.name.as_str()),
            "two fields have the same name",
        )?;
        budget.string(&value.name)?;
        budget.string(&value.value)?;
        point(value.at)?;
        angle(value.angle_deg)?;
        effects(&value.effects, budget)?;
    }
    budget.objects(values.len())
}

fn footprint_filters(values: &[String], budget: &mut Budget) -> Check {
    for value in values {
        ensure(
            !value.is_empty() && !value.contains(['\t', '\n', '\r']),
            "a footprint filter is empty or holds a tab or line break",
        )?;
        budget.string(value)?;
    }
    budget.objects(values.len())
}

fn unit_names(values: &BTreeMap<u32, String>, budget: &mut Budget) -> Check {
    for (unit, name) in values {
        ensure(*unit >= 1, "unit names belong to units 1 and up")?;
        budget.string(name)?;
    }
    budget.objects(values.len())
}

fn units(value: &AuthoredSymbol, budget: &mut Budget) -> Check {
    let styles = value.body_styles.count();
    let mut seen = HashSet::with_capacity(value.units.len());
    for unit in &value.units {
        ensure(
            seen.insert((unit.unit, unit.body_style)),
            "two drawings share a unit and body style",
        )?;
        ensure(
            usize::try_from(unit.body_style).is_ok_and(|style| style <= styles),
            "a drawing names a body style the symbol does not have",
        )?;
        unit.items
            .iter()
            .try_for_each(|item| self::item(item, budget))
            .map_err(|error| in_unit(error, unit))?;
        budget.objects(unit.items.len().saturating_add(1))?;
    }
    Ok(())
}

fn in_unit(error: Error, unit: &AuthoredSymbolUnit) -> Error {
    if error.kind == ErrorKind::ResourceLimit {
        return error;
    }
    invalid(format!(
        "unit {} body style {}: {}",
        unit.unit, unit.body_style, error.message
    ))
}

fn item(value: &AuthoredSymbolItem, budget: &mut Budget) -> Check {
    match value {
        AuthoredSymbolItem::Shape(value) => shape(value, budget),
        AuthoredSymbolItem::Text(value) => text(value, budget),
        AuthoredSymbolItem::TextBox(value) => text_box(value, budget),
        AuthoredSymbolItem::Pin(value) => pin(value, budget),
    }
}

fn shape(value: &AuthoredSymbolShape, budget: &mut Budget) -> Check {
    geometry(&value.geometry, budget)?;
    stroke(&value.stroke)?;
    fill(&value.fill)
}

fn geometry(value: &AuthoredSymbolShapeGeometry, budget: &mut Budget) -> Check {
    use AuthoredSymbolShapeGeometry as G;
    match value {
        G::Arc { start, mid, end } => [*start, *mid, *end].into_iter().try_for_each(point),
        G::Circle { center, radius_nm } => {
            point(*center)?;
            ensure(*radius_nm > 0, "a circle needs a positive radius")?;
            coordinate(*radius_nm)
        }
        G::Rectangle {
            start,
            end,
            corner_radius_nm,
        } => {
            point(*start)?;
            point(*end)?;
            ensure(*corner_radius_nm >= 0, "a corner radius is negative")?;
            coordinate(*corner_radius_nm)
        }
        G::Bezier { points } => points.iter().copied().try_for_each(point),
        G::Polyline { points } => {
            ensure(points.len() >= 2, "a polyline needs two or more points")?;
            budget.points(points.len())?;
            points.iter().copied().try_for_each(point)
        }
    }
}

fn stroke(value: &AuthoredSymbolStroke) -> Check {
    coordinate(value.width_nm)?;
    value.color.map_or(Ok(()), color)
}

fn fill(value: &AuthoredSymbolFill) -> Check {
    use AuthoredSymbolFill as F;
    match value {
        F::None | F::Outline | F::Background => Ok(()),
        F::Color(value) | F::Hatch(value) | F::ReverseHatch(value) | F::CrossHatch(value) => {
            color(*value)
        }
    }
}

fn text(value: &AuthoredSymbolText, budget: &mut Budget) -> Check {
    budget.string(&value.text)?;
    point(value.at)?;
    angle(value.angle_deg)?;
    effects(&value.effects, budget)
}

fn text_box(value: &AuthoredSymbolTextBox, budget: &mut Budget) -> Check {
    budget.string(&value.text)?;
    point(value.start)?;
    point(value.end)?;
    ensure(
        value.start.x_nm != value.end.x_nm && value.start.y_nm != value.end.y_nm,
        "a text box has no area",
    )?;
    coordinate(value.end.x_nm - value.start.x_nm)?;
    coordinate(value.end.y_nm - value.start.y_nm)?;
    angle(value.angle_deg)?;
    for margin in value.margins_nm {
        ensure(margin >= 0, "a text box margin is negative")?;
        coordinate(margin)?;
    }
    stroke(&value.stroke)?;
    fill(&value.fill)?;
    effects(&value.effects, budget)
}

fn pin(value: &AuthoredSymbolPin, budget: &mut Budget) -> Check {
    point(value.at)?;
    for length in [value.length_nm, value.name_size_nm, value.number_size_nm] {
        ensure(length >= 0, "a pin length or text size is negative")?;
        coordinate(length)?;
    }
    budget.string(&value.name)?;
    budget.string(&value.number)?;
    let mut seen = HashSet::with_capacity(value.alternates.len());
    for alternate in &value.alternates {
        ensure(
            !alternate.name.is_empty() && seen.insert(alternate.name.as_str()),
            "pin alternates need unique non-empty names",
        )?;
        budget.string(&alternate.name)?;
    }
    budget.objects(value.alternates.len())
}

fn effects(value: &AuthoredSymbolTextEffects, budget: &mut Budget) -> Check {
    if let Some(face) = &value.face {
        ensure(!face.is_empty(), "a font face is empty")?;
        budget.string(face)?;
    }
    for length in [value.height_nm, value.width_nm] {
        ensure(length >= 0, "a text size is negative")?;
        coordinate(length)?;
    }
    ensure(
        value.line_spacing.is_finite() && value.line_spacing > 0.0,
        "a line spacing is not a positive number",
    )?;
    if let Some(thickness) = value.thickness_nm {
        ensure(thickness >= 0, "a text thickness is negative")?;
        coordinate(thickness)?;
    }
    if let Some(link) = &value.hyperlink {
        budget.string(link)?;
    }
    value.color.map_or(Ok(()), color)
}

fn color(value: AuthoredSymbolColor) -> Check {
    ensure(
        (0.0..=1.0).contains(&value.alpha),
        "a colour's alpha is outside 0 to 1",
    )
}

fn point(value: AuthoredSymbolPoint) -> Check {
    coordinate(value.x_nm)?;
    coordinate(value.y_nm)
}

fn coordinate(value: i64) -> Check {
    ensure(
        value.unsigned_abs() <= MAX_COORDINATE_NM.unsigned_abs(),
        "a coordinate or length is outside KiCad's range",
    )
}

fn angle(value: f64) -> Check {
    ensure(
        value.is_finite() && value.abs() <= 360_000.0,
        "an angle is not a finite number of degrees",
    )
}

fn ensure(condition: bool, message: &'static str) -> Check {
    if condition {
        Ok(())
    } else {
        Err(invalid(message))
    }
}

fn ensure_limit(condition: bool) -> Check {
    if condition {
        Ok(())
    } else {
        Err(Error::build(
            ErrorKind::ResourceLimit,
            "authored symbol library exceeds its resource limits",
        ))
    }
}

fn invalid(message: impl Into<Cow<'static, str>>) -> Error {
    Error::build(ErrorKind::InvalidBuildValue, message)
}

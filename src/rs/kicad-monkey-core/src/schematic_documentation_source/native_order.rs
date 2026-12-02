//! Original root classes for a disclosed fixed-rank sheet ordering profile.
//! No geometry, object acceptance or complete native plot permission is issued.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicDocumentationNativeLineLayer {
    Notes,
    Bus,
    Wire,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicDocumentationNativePaintClass {
    Image,
    Sheet,
    Symbol,
    DirectiveLabel,
    RuleArea,
    HierarchicalLabel,
    GlobalLabel,
    LocalLabel,
    Table,
    Line(SchematicDocumentationNativeLineLayer),
    BusWireEntry,
    NoConnect,
    TextBox,
    Text,
    Shape,
    Junction,
}
impl SchematicDocumentationNativePaintClass {
    /// Bottom-to-top relative type/layer profile, not native enum integers.
    /// Images are first and junctions last. Equal keys carry no native tie rule.
    pub fn fixed_rank(self) -> (u8, u8) {
        use SchematicDocumentationNativeLineLayer as L;
        match self {
            Self::Image => (0, 0),
            Self::Sheet => (1, 0),
            Self::Symbol => (2, 0),
            Self::DirectiveLabel => (3, 0),
            Self::RuleArea => (4, 0),
            Self::HierarchicalLabel => (5, 0),
            Self::GlobalLabel => (6, 0),
            Self::LocalLabel => (7, 0),
            Self::Table => (8, 0),
            Self::Line(L::Notes) => (9, 0),
            Self::Line(L::Bus) => (9, 1),
            Self::Line(L::Wire) => (9, 2),
            Self::BusWireEntry => (10, 0),
            Self::NoConnect => (11, 0),
            Self::TextBox => (12, 0),
            Self::Text => (13, 0),
            Self::Shape => (14, 0),
            Self::Junction => (15, 0),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SchematicDocumentationRootPaint<'a> {
    pub original_root_ordinal: usize,
    pub form: SchematicSourceForm<'a>,
    pub uuid: Result<Option<String>, SourceBundleError>,
    /// None for headers, groups and unknown roots; no paint slot is invented.
    pub native_class: Result<Option<SchematicDocumentationNativePaintClass>, SourceBundleError>,
}

impl<'a> SchematicDocumentationReader<'_, 'a> {
    /// Every original root child, before source UUID, kind or admission filters.
    /// Independent UUID and class facets retain local checked content refusals.
    pub fn root_paint_inventory(
        &mut self,
    ) -> Result<Vec<SchematicDocumentationRootPaint<'a>>, SourceBundleError> {
        let count = self.budget.root_rows_before_spans(self.view.source)?;
        let root = Fields::new(self.view.source, self.view.path, &mut self.budget)?;
        if root.spans.len() != count {
            return Err(failure(
                self.view.path,
                SourceBundleErrorKind::Contract,
                "root paint inventory preflight/span count invariant failed",
            ));
        }
        let mut rows = Vec::new();
        rows.try_reserve_exact(count)
            .map_err(|_| resource(self.view.path, "root paint inventory allocation failed"))?;
        for (ordinal, span) in root.spans.iter().enumerate() {
            self.budget.row()?;
            let fields = Fields::new(
                &self.view.source[span.range.clone()],
                self.view.path,
                &mut self.budget,
            )?;
            let uuid = facet(facts::scalar(&fields, "uuid", &mut self.budget))?;
            let native_class = facet(class(&fields, &mut self.budget))?;
            rows.push(SchematicDocumentationRootPaint {
                original_root_ordinal: ordinal,
                form: SchematicSourceForm {
                    ordinal,
                    source_range: span.range.clone(),
                    source: &self.view.source[span.range.clone()],
                },
                uuid,
                native_class,
            });
        }
        Ok(rows)
    }
}

fn class(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<Option<SchematicDocumentationNativePaintClass>, SourceBundleError> {
    use SchematicDocumentationNativeLineLayer as L;
    use SchematicDocumentationNativePaintClass as C;
    budget.scan(fields.source.len())?;
    let mut tokens = Lexer::new(fields.source);
    tokens
        .next()
        .transpose()
        .map_err(|error| sexpr_error(fields.path, error))?;
    let head = tokens
        .next()
        .transpose()
        .map_err(|error| sexpr_error(fields.path, error))?
        .ok_or_else(|| content(fields.path, "root paint class requires an authored head"))?;
    if head.kind != TokenKind::Atom {
        return Err(content(
            fields.path,
            "native root paint head requires a bare keyword",
        ));
    }
    Ok(Some(match head.lexeme {
        "image" => C::Image,
        "sheet" => C::Sheet,
        // Power, local-power and PWR_FLAG are source symbols too. A consumer's
        // selected SCH host type never changes this native root classification.
        "symbol" => C::Symbol,
        "directive_label" | "netclass_flag" => C::DirectiveLabel,
        "rule_area" => C::RuleArea,
        "hierarchical_label" => C::HierarchicalLabel,
        "global_label" => C::GlobalLabel,
        "label" => C::LocalLabel,
        "table" => C::Table,
        "wire" => C::Line(L::Wire),
        "bus" => C::Line(L::Bus),
        "bus_entry" => C::BusWireEntry,
        "no_connect" => C::NoConnect,
        "text_box" => C::TextBox,
        "text" => C::Text,
        "rectangle" | "circle" | "arc" | "bezier" | "ellipse" | "ellipse_arc" => C::Shape,
        "polyline" => match native_polyline_point_count(fields, budget)? {
            0 | 1 => {
                return Err(content(
                    fields.path,
                    "native root polyline requires two points",
                ));
            }
            2 => C::Line(L::Notes),
            _ => C::Shape,
        },
        "junction" => C::Junction,
        _ => return Ok(None),
    }))
}

fn native_polyline_point_count(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<usize, SourceBundleError> {
    let form = fields
        .form("pts", budget)?
        .ok_or_else(|| content(fields.path, "native root polyline requires pts"))?;
    if !matches!(list(&form).first(), Some(Sexp::Atom(head)) if head == "pts") {
        return Err(content(
            fields.path,
            "native polyline requires a bare pts keyword",
        ));
    }
    let points = &list(&form)[1..];
    // The selected pts preflight bounds every candidate before its AST. Native
    // SCH_SHAPE::AddPoint appends with allowDuplicate=true; do not deduplicate.
    for point in points {
        let parts = list(point);
        if parts.len() != 3 || !matches!(&parts[0], Sexp::Atom(head) if head == "xy") {
            return Err(content(
                fields.path,
                "native polyline requires bare xy numeric pairs",
            ));
        }
        for value in &parts[1..] {
            crate::schematic_native_load::loaded_number(
                number(Some(value), fields.path)?,
                fields.path,
            )?;
        }
    }
    Ok(points.len())
}

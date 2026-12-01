//! Selected RuleArea boundary loading, not native object acceptance or area policy.
use super::*;

/// Original selected points of a natively closed RuleArea boundary, in sheet
/// +Y-down. Closure is implicit; an authored repeated first point stays present.
/// UUID, paint and functional wrapper fields have independent read authority.
#[derive(Clone, Debug)]
pub struct SchematicDocumentationNativeRuleAreaOutline<'a> {
    pub selector: SchematicDocumentationSelector,
    pub form: SchematicSourceForm<'a>,
    /// Original direct-child ordinal and absolute range, not another root row.
    pub polyline: SchematicSourceForm<'a>,
    pub points: Vec<SchematicNativeLoadedPoint>,
}

impl<'a> SchematicDocumentationReader<'_, 'a> {
    /// Apply pinned10.0.5 parseSchRuleArea's forced closure to one original
    /// selected polyline. This does not authorize population, netclass, region
    /// membership, private/visible state, effective paint or whole-object load.
    #[allow(
        clippy::too_many_lines,
        reason = "rule-area outline decoder validates polyline, stroke, and bounds in one pass"
    )]
    pub fn native_rule_area_outline(
        &mut self,
        selector: SchematicDocumentationSelector,
    ) -> Result<Option<SchematicDocumentationNativeRuleAreaOutline<'a>>, SourceBundleError> {
        if selector.kind != SchematicDocumentationKind::RuleArea {
            return Err(failure(
                self.view.path,
                SourceBundleErrorKind::Contract,
                "native_rule_area_outline requires an original rule-area selector",
            ));
        }
        let Some(&index) = self.view.index.get(&selector) else {
            return Ok(None);
        };
        self.budget.row()?;
        let span = &self.view.rows[index].1;
        let source = &self.view.source[span.range.clone()];
        let fields = Fields::new(source, self.view.path, &mut self.budget)?;
        bare_head(source, "rule_area", self.view.path, &mut self.budget)?;
        let mut selected = None;
        for (ordinal, child) in fields.spans.iter().enumerate() {
            if child.head.as_deref() == Some("polyline") {
                if selected.replace((ordinal, child)).is_some() {
                    return Err(content(
                        self.view.path,
                        "rule-area outline has competing polylines",
                    ));
                }
            } else if child
                .head
                .as_deref()
                .is_some_and(|head| matches!(head, "rectangle" | "circle" | "arc" | "bezier"))
            {
                return Err(content(
                    self.view.path,
                    "rule-area outline has an unsupported competing shape",
                ));
            }
            // Identity, flags and unrelated wrapper extensions cannot erase
            // independently readable selected geometry. No native acceptance
            // or effective UUID permission is granted for those fields here.
        }
        let (ordinal, selected) = selected
            .ok_or_else(|| content(self.view.path, "rule-area outline requires one polyline"))?;
        let polyline_source = &source[selected.range.clone()];
        let polyline = Fields::new(polyline_source, self.view.path, &mut self.budget)?;
        bare_head(
            polyline_source,
            "polyline",
            self.view.path,
            &mut self.budget,
        )?;
        let pts = polyline
            .form("pts", &mut self.budget)?
            .ok_or_else(|| content(self.view.path, "rule-area outline requires pts"))?;
        if !matches!(list(&pts).first(), Some(Sexp::Atom(head)) if head == "pts") {
            return Err(content(
                self.view.path,
                "rule-area outline requires bare pts",
            ));
        }
        let candidates = &list(&pts)[1..];
        // Fields::form charges all candidates before its AST and this vector.
        let mut points = Vec::new();
        points
            .try_reserve_exact(candidates.len())
            .map_err(|_| resource(self.view.path, "rule-area point allocation failed"))?;
        for candidate in candidates {
            let values = list(candidate);
            if values.len() != 3 || !matches!(&values[0], Sexp::Atom(head) if head == "xy") {
                return Err(content(
                    self.view.path,
                    "rule-area outline requires bare xy numeric pairs",
                ));
            }
            let x = crate::schematic_native_load::loaded_number(
                number(values.get(1), self.view.path)?,
                self.view.path,
            )?;
            let y = crate::schematic_native_load::loaded_number(
                number(values.get(2), self.view.path)?,
                self.view.path,
            )?;
            points.push(SchematicNativeLoadedPoint {
                at: SchematicPoint {
                    x_iu: x.iu,
                    y_iu: y.iu,
                },
                normalized: x.normalized || y.normalized,
                clamped: x.clamped || y.clamped,
            });
        }
        // AddPoint creates native Outline(0) on the first point. SetClosed has
        // no three-distinct-point or nonzero-area requirement. Preserve those
        // degeneracies; the consumer must assess its own representation.
        if points.is_empty() {
            return Err(content(
                self.view.path,
                "empty rule-area points are outside the checked native Outline(0) profile; raw points remain independently readable",
            ));
        }
        let start = span.range.start + selected.range.start;
        let end = span.range.start + selected.range.end;
        Ok(Some(SchematicDocumentationNativeRuleAreaOutline {
            selector,
            form: SchematicSourceForm {
                ordinal: selector.ordinal,
                source_range: span.range.clone(),
                source,
            },
            polyline: SchematicSourceForm {
                ordinal,
                source_range: start..end,
                source: polyline_source,
            },
            points,
        }))
    }
}

fn bare_head(
    source: &str,
    expected: &str,
    path: &str,
    budget: &mut Budget<'_>,
) -> Result<(), SourceBundleError> {
    budget.scan(source.len())?;
    let mut tokens = Lexer::new(source);
    let left = tokens
        .next()
        .transpose()
        .map_err(|error| sexpr_error(path, error))?;
    let head = tokens
        .next()
        .transpose()
        .map_err(|error| sexpr_error(path, error))?;
    if left.is_some_and(|token| token.kind == TokenKind::Left)
        && head.is_some_and(|token| token.kind == TokenKind::Atom && token.lexeme == expected)
    {
        Ok(())
    } else {
        Err(content(
            path,
            format!("rule-area outline requires bare {expected}"),
        ))
    }
}

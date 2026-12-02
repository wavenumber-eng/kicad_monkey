//! Effective root identity only; no geometry, native acceptance or drawing role.
use super::*;

pub(super) fn uuid(
    fields: &Fields<'_>,
    head: Option<&str>,
    budget: &mut Budget<'_>,
) -> Result<Option<String>, SourceBundleError> {
    if head != Some("rule_area") {
        return facts::scalar(fields, "uuid", budget);
    }
    bare_head(fields.source, "rule_area", fields.path, budget)?;
    let mut selected = None;
    for span in &fields.spans {
        match span.head.as_deref() {
            Some("polyline") if selected.is_none() => selected = Some(span),
            Some(
                "exclude_from_sim" | "in_bom" | "on_board" | "dnp" | "instances" | "locked"
                | "custom_property",
            ) => {}
            // Native rule areas adopt their polyline UUID, not an outer uuid.
            // Competing shapes or other wrapper children exceed this checked
            // identity profile. Never fall back to a direct outer identifier.
            _ => {
                return Err(content(
                    fields.path,
                    "rule-area root identity requires one checked polyline and supported wrapper children",
                ));
            }
        }
    }
    let selected = selected
        .ok_or_else(|| content(fields.path, "rule-area root identity requires a polyline"))?;
    let source = &fields.source[selected.range.clone()];
    bare_head(source, "polyline", fields.path, budget)?;
    // The native reader copies this child's UUID to the rule-area object.
    // Points, paint and functional flag values do not supply identity and are
    // deliberately not decoded, so their refusal cannot erase an occurrence.
    let polyline = Fields::new(source, fields.path, budget)?;
    for span in polyline
        .spans
        .iter()
        .filter(|span| span.head.as_deref() == Some("uuid"))
    {
        bare_head(
            &polyline.source[span.range.clone()],
            "uuid",
            fields.path,
            budget,
        )?;
    }
    facts::scalar(&polyline, "uuid", budget)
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
            format!("rule-area root identity requires bare {expected} keyword"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn effective_root_identity_scan_limit_is_not_a_content_facet() {
        let source = "(rule_area(polyline(uuid Area)))";
        let mut budget = Budget::new(
            "area.kicad_sch",
            SchematicDocumentationSourceLimits {
                max_scan_bytes: source.len() * 2,
                ..Default::default()
            },
        );
        let fields = Fields::new(source, "area.kicad_sch", &mut budget).unwrap();
        let error = facet(uuid(&fields, Some("rule_area"), &mut budget)).unwrap_err();
        assert_eq!(error.kind, SourceBundleErrorKind::ResourceLimit);
    }
}

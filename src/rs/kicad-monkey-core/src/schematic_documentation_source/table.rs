//! Parent-bound original table facts; no implicit grid normalization or Plot IR.
use super::*;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SchematicDocumentationTableCellSelector {
    pub table: SchematicDocumentationSelector,
    pub ordinal: usize,
}
#[derive(Clone, Debug)]
pub struct SchematicDocumentationTableCellSource<'a> {
    source: &'a str,
    path: &'a str,
    table: SchematicDocumentationSelector,
    table_range: Range<usize>,
    ordinal: usize,
    range: Range<usize>,
}
impl<'a> SchematicDocumentationTableCellSource<'a> {
    pub fn selector(&self) -> SchematicDocumentationTableCellSelector {
        SchematicDocumentationTableCellSelector {
            table: self.table,
            ordinal: self.ordinal,
        }
    }
    pub fn source_form(&self) -> SchematicSourceForm<'a> {
        SchematicSourceForm {
            ordinal: self.ordinal,
            source_range: self.range.clone(),
            source: &self.source[self.range.clone()],
        }
    }
    pub fn source_path(&self) -> &'a str {
        self.path
    }
}

#[derive(Clone, Debug)]
pub struct SchematicDocumentationTableBorder {
    pub external: Result<Option<bool>, SourceBundleError>,
    pub header: Result<Option<bool>, SourceBundleError>,
    pub stroke: Result<Option<SchematicDocumentationStroke>, SourceBundleError>,
}
#[derive(Clone, Debug)]
pub struct SchematicDocumentationTableSeparators {
    pub rows: Result<Option<bool>, SourceBundleError>,
    pub columns: Result<Option<bool>, SourceBundleError>,
    pub stroke: Result<Option<SchematicDocumentationStroke>, SourceBundleError>,
}
#[derive(Clone, Debug)]
pub struct SchematicDocumentationTableStructure<'a> {
    pub form: SchematicSourceForm<'a>,
    pub uuid: Result<Option<String>, SourceBundleError>,
    /// Original present count, including nonpositive values; no grid is inferred.
    pub column_count: Result<Option<i32>, SourceBundleError>,
    pub column_widths: Result<Option<Vec<SchematicNativeLoadedNumber>>, SourceBundleError>,
    pub row_heights: Result<Option<Vec<SchematicNativeLoadedNumber>>, SourceBundleError>,
    pub border: Result<Option<SchematicDocumentationTableBorder>, SourceBundleError>,
    pub separators: Result<Option<SchematicDocumentationTableSeparators>, SourceBundleError>,
    /// Every original immediate cell candidate, before geometry/UUID/paint filters.
    pub cells: Result<Vec<SchematicDocumentationTableCellSource<'a>>, SourceBundleError>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SchematicDocumentationTableSpan {
    pub columns: i32,
    pub rows: i32,
    pub used_constructor_default: bool,
    /// Native SCH_TABLECELL::Plot suppresses when either stored span is <1.
    pub native_plot_suppressed: bool,
}
#[derive(Clone, Debug)]
pub struct SchematicDocumentationTableCell<'a> {
    pub selector: SchematicDocumentationTableCellSelector,
    pub form: SchematicSourceForm<'a>,
    pub uuid: Result<Option<String>, SourceBundleError>,
    pub text: Result<String, SourceBundleError>,
    pub span: Result<SchematicDocumentationTableSpan, SourceBundleError>,
    pub frame: Result<SchematicDocumentationNativeBoxFrame, SourceBundleError>,
    pub stroke: Result<Option<SchematicDocumentationStroke>, SourceBundleError>,
    pub fill: Result<Option<SchematicDocumentationFill>, SourceBundleError>,
    pub knockout: Result<Option<bool>, SourceBundleError>,
    pub flags: Result<SchematicDocumentationFlags, SourceBundleError>,
}

impl<'a> SchematicDocumentationReader<'_, 'a> {
    pub fn table_structure(
        &mut self,
        source: &SchematicDocumentationTableSource<'_>,
    ) -> Result<SchematicDocumentationTableStructure<'a>, SourceBundleError> {
        self.own_table(source.source, source.path, source.selector, &source.range)?;
        self.budget.row()?;
        let fields = Fields::new(
            &self.view.source[source.range.clone()],
            self.view.path,
            &mut self.budget,
        )?;
        self.budget.scan(fields.source.len())?;
        bare_head(fields.source, "table", fields.path)?;
        let uuid = facet(facts::scalar(&fields, "uuid", &mut self.budget))?;
        let column_count = facet(integer_child(&fields, "column_count", &mut self.budget))?;
        let column_widths = facet(dimensions(&fields, "column_widths", &mut self.budget))?;
        let row_heights = facet(dimensions(&fields, "row_heights", &mut self.budget))?;
        let border = facet(border(&fields, &mut self.budget))?;
        let separators = facet(separators(&fields, &mut self.budget))?;
        let owned = SchematicDocumentationTableSource {
            source: self.view.source,
            path: self.view.path,
            selector: source.selector,
            range: source.range.clone(),
        };
        let cells = facet(cell_sources(&fields, &owned, &mut self.budget))?;
        Ok(SchematicDocumentationTableStructure {
            form: SchematicSourceForm {
                ordinal: source.selector.ordinal,
                source_range: source.range.clone(),
                source: &self.view.source[source.range.clone()],
            },
            uuid,
            column_count,
            column_widths,
            row_heights,
            border,
            separators,
            cells,
        })
    }

    pub fn table_cell(
        &mut self,
        source: &SchematicDocumentationTableCellSource<'a>,
    ) -> Result<SchematicDocumentationTableCell<'a>, SourceBundleError> {
        // All handle fields are private and immutable. Issued cell ranges stay
        // parent-bound; checking them does not rescan every sibling per cell.
        self.own_table(
            source.source,
            source.path,
            source.table,
            &source.table_range,
        )?;
        if source.range.start < source.table_range.start
            || source.range.end > source.table_range.end
            || source.range.start >= source.range.end
        {
            return Err(failure(
                self.view.path,
                SourceBundleErrorKind::Contract,
                "table cell handle has a foreign parent range",
            ));
        }
        self.budget.row()?;
        let fields = Fields::new(
            &self.view.source[source.range.clone()],
            self.view.path,
            &mut self.budget,
        )?;
        let uuid = facet(facts::scalar(&fields, "uuid", &mut self.budget))?;
        self.budget.scan(fields.source.len())?;
        let native_head = bare_head(fields.source, "table_cell", fields.path);
        let text = facet(
            native_head
                .clone()
                .and_then(|()| facts::leading(&fields, &mut self.budget)),
        )?;
        let span = facet(
            native_head
                .clone()
                .and_then(|()| span(&fields, &mut self.budget)),
        )?;
        let frame =
            facet(native_head.and_then(|()| native_box::native_frame(&fields, &mut self.budget)))?;
        let stroke = facet(facts::stroke(&fields, &mut self.budget))?;
        let fill = facet(facts::fill(&fields, &mut self.budget))?;
        let knockout = facet(facts::optional_flag(&fields, "knockout", &mut self.budget))?;
        let flags = facet(facts::flags(&fields, &mut self.budget))?;
        Ok(SchematicDocumentationTableCell {
            selector: source.selector(),
            form: source.source_form(),
            uuid,
            text,
            span,
            frame,
            stroke,
            fill,
            knockout,
            flags,
        })
    }

    fn own_table(
        &self,
        source: &str,
        path: &str,
        selector: SchematicDocumentationSelector,
        range: &Range<usize>,
    ) -> Result<(), SourceBundleError> {
        if std::ptr::eq(source.as_ptr(), self.view.source.as_ptr())
            && source.len() == self.view.source.len()
            && path == self.view.path
            && selector.kind == SchematicDocumentationKind::Table
            && self
                .view
                .index
                .get(&selector)
                .is_some_and(|&index| self.view.rows[index].1.range == *range)
        {
            Ok(())
        } else {
            Err(failure(
                self.view.path,
                SourceBundleErrorKind::Contract,
                "table handle belongs to a different documentation source",
            ))
        }
    }
}

fn selected<'a>(fields: &Fields<'a>, key: &str) -> Result<Option<&'a str>, SourceBundleError> {
    let mut matching = fields
        .spans
        .iter()
        .filter(|span| span.head.as_deref() == Some(key));
    let Some(span) = matching.next() else {
        return Ok(None);
    };
    if matching.next().is_some() {
        return Err(content(fields.path, format!("ambiguous table {key}")));
    }
    Ok(Some(&fields.source[span.range.clone()]))
}
fn bare_head(source: &str, expected: &str, path: &str) -> Result<(), SourceBundleError> {
    let mut tokens = Lexer::new(source);
    tokens
        .next()
        .transpose()
        .map_err(|error| sexpr_error(path, error))?;
    let head = tokens
        .next()
        .transpose()
        .map_err(|error| sexpr_error(path, error))?;
    if !head.is_some_and(|head| head.kind == TokenKind::Atom && head.lexeme == expected) {
        return Err(content(
            path,
            format!("native table requires bare {expected} keyword"),
        ));
    }
    Ok(())
}
fn integer(value: Option<&Sexp>, path: &str) -> Result<i32, SourceBundleError> {
    match value {
        Some(Sexp::Integer(value)) => {
            i32::try_from(*value).map_err(|_| content(path, "table integer exceeds int32"))
        }
        _ => Err(content(path, "table requires an integer numeric token")),
    }
}
fn integer_child(
    fields: &Fields<'_>,
    key: &str,
    budget: &mut Budget<'_>,
) -> Result<Option<i32>, SourceBundleError> {
    let Some(form) = fields.form(key, budget)? else {
        return Ok(None);
    };
    if !matches!(list(&form).first(),Some(Sexp::Atom(head)) if head==key) || list(&form).len() != 2
    {
        return Err(content(
            fields.path,
            format!("table {key} requires one bare-key integer"),
        ));
    }
    integer(list(&form).get(1), fields.path).map(Some)
}
fn dimensions(
    fields: &Fields<'_>,
    key: &str,
    budget: &mut Budget<'_>,
) -> Result<Option<Vec<SchematicNativeLoadedNumber>>, SourceBundleError> {
    let Some(source) = selected(fields, key)? else {
        return Ok(None);
    };
    budget.dimension_candidates(source)?;
    let form = fields.form(key, budget)?.ok_or_else(|| {
        failure(
            fields.path,
            SourceBundleErrorKind::Contract,
            "selected table dimensions disappeared",
        )
    })?;
    if !matches!(list(&form).first(),Some(Sexp::Atom(head)) if head==key) {
        return Err(content(
            fields.path,
            "native table dimensions require bare keyword",
        ));
    }
    let mut values = Vec::new();
    values
        .try_reserve_exact(list(&form).len() - 1)
        .map_err(|_| resource(fields.path, "table dimension allocation failed"))?;
    for value in &list(&form)[1..] {
        values.push(crate::schematic_native_load::loaded_number(
            number(Some(value), fields.path)?,
            fields.path,
        )?)
    }
    Ok(Some(values))
}
fn boolean(
    fields: &Fields<'_>,
    key: &str,
    budget: &mut Budget<'_>,
) -> Result<Option<bool>, SourceBundleError> {
    let Some(form) = fields.form(key, budget)? else {
        return Ok(None);
    };
    if !matches!(list(&form).first(),Some(Sexp::Atom(head)) if head==key) || list(&form).len() != 2
    {
        return Err(content(
            fields.path,
            "table boolean requires one bare-key yes/no token",
        ));
    }
    match list(&form).get(1) {
        Some(Sexp::Atom(value)) if value == "yes" => Ok(Some(true)),
        Some(Sexp::Atom(value)) if value == "no" => Ok(Some(false)),
        _ => Err(content(fields.path, "table boolean requires bare yes/no")),
    }
}
fn border(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<Option<SchematicDocumentationTableBorder>, SourceBundleError> {
    let Some(source) = selected(fields, "border")? else {
        return Ok(None);
    };
    budget.scan(source.len())?;
    bare_head(source, "border", fields.path)?;
    let fields = Fields::new(source, fields.path, budget)?;
    Ok(Some(SchematicDocumentationTableBorder {
        external: facet(boolean(&fields, "external", budget))?,
        header: facet(boolean(&fields, "header", budget))?,
        stroke: facet(facts::stroke(&fields, budget))?,
    }))
}
fn separators(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<Option<SchematicDocumentationTableSeparators>, SourceBundleError> {
    let Some(source) = selected(fields, "separators")? else {
        return Ok(None);
    };
    budget.scan(source.len())?;
    bare_head(source, "separators", fields.path)?;
    let fields = Fields::new(source, fields.path, budget)?;
    Ok(Some(SchematicDocumentationTableSeparators {
        rows: facet(boolean(&fields, "rows", budget))?,
        columns: facet(boolean(&fields, "cols", budget))?,
        stroke: facet(facts::stroke(&fields, budget))?,
    }))
}
fn span(
    fields: &Fields<'_>,
    budget: &mut Budget<'_>,
) -> Result<SchematicDocumentationTableSpan, SourceBundleError> {
    let Some(form) = fields.form("span", budget)? else {
        return Ok(SchematicDocumentationTableSpan {
            columns: 1,
            rows: 1,
            used_constructor_default: true,
            native_plot_suppressed: false,
        });
    };
    if !matches!(list(&form).first(),Some(Sexp::Atom(head)) if head=="span")
        || list(&form).len() != 3
    {
        return Err(content(
            fields.path,
            "native table span requires two integer values",
        ));
    }
    let columns = integer(list(&form).get(1), fields.path)?;
    let rows = integer(list(&form).get(2), fields.path)?;
    Ok(SchematicDocumentationTableSpan {
        columns,
        rows,
        used_constructor_default: false,
        native_plot_suppressed: columns < 1 || rows < 1,
    })
}

fn cell_sources<'a>(
    fields: &Fields<'_>,
    source: &SchematicDocumentationTableSource<'a>,
    budget: &mut Budget<'_>,
) -> Result<Vec<SchematicDocumentationTableCellSource<'a>>, SourceBundleError> {
    let Some(raw) = selected(fields, "cells")? else {
        return Err(content(fields.path, "native table has no cells"));
    };
    budget.scan(raw.len())?;
    bare_head(raw, "cells", fields.path)?;
    let count = budget.cell_candidates(raw)?;
    let cells = Fields::new(raw, fields.path, budget)?;
    if count != cells.spans.len() {
        return Err(failure(
            fields.path,
            SourceBundleErrorKind::Contract,
            "table cell preflight/span count invariant failed",
        ));
    }
    if count == 0 {
        return Err(content(fields.path, "native table has no cells"));
    }
    let cells_start = fields
        .spans
        .iter()
        .find(|span| span.head.as_deref() == Some("cells"))
        .ok_or_else(|| {
            failure(
                fields.path,
                SourceBundleErrorKind::Contract,
                "selected table cells disappeared",
            )
        })?
        .range
        .start;
    let mut handles = Vec::new();
    handles
        .try_reserve_exact(count)
        .map_err(|_| resource(fields.path, "table cell handle allocation failed"))?;
    for (ordinal, span) in cells.spans.iter().enumerate() {
        let offset = source.range.start.checked_add(cells_start).ok_or_else(|| {
            failure(
                fields.path,
                SourceBundleErrorKind::Contract,
                "table cell source offset overflow",
            )
        })?;
        handles.push(SchematicDocumentationTableCellSource {
            source: source.source,
            path: source.path,
            table: source.selector,
            table_range: source.range.clone(),
            ordinal,
            range: offset + span.range.start..offset + span.range.end,
        });
    }
    Ok(handles)
}

impl Budget<'_> {
    fn next_table_token(&mut self) -> Result<(), SourceBundleError> {
        self.tokens = self
            .tokens
            .checked_add(1)
            .ok_or_else(|| resource(self.path, "table token count overflow"))?;
        if self.tokens > self.limits.max_tokens {
            return Err(resource(
                self.path,
                "documentation aggregate token ceiling exceeded",
            ));
        }
        Ok(())
    }
    fn cell_candidates(&mut self, source: &str) -> Result<usize, SourceBundleError> {
        self.scan(source.len())?;
        let (mut depth, mut count, mut head) = (0usize, 0usize, true);
        for token in Lexer::new(source) {
            let token = token.map_err(|error| sexpr_error(self.path, error))?;
            self.next_table_token()?;
            match token.kind {
                TokenKind::Left => {
                    if depth == 1 {
                        count = count
                            .checked_add(1)
                            .ok_or_else(|| resource(self.path, "table cell count overflow"))?;
                        self.table_cells = self.table_cells.checked_add(1).ok_or_else(|| {
                            resource(self.path, "table aggregate cell count overflow")
                        })?;
                        if count > self.limits.max_table_cells_per_table
                            || self.table_cells > self.limits.max_table_total_cells
                        {
                            return Err(resource(
                                self.path,
                                "table cell ceiling exceeded before span allocation",
                            ));
                        }
                    }
                    depth += 1;
                }
                TokenKind::Right => depth = depth.saturating_sub(1),
                _ if depth == 1 && head => head = false,
                _ if depth == 1 => {
                    return Err(content(self.path, "table cells requires only child forms"));
                }
                _ => {}
            }
        }
        Ok(count)
    }
    fn dimension_candidates(&mut self, source: &str) -> Result<(), SourceBundleError> {
        self.scan(source.len())?;
        let mut head = true;
        for token in Lexer::new(source) {
            let token = token.map_err(|error| sexpr_error(self.path, error))?;
            self.next_table_token()?;
            match token.kind {
                TokenKind::Left | TokenKind::Right => {}
                _ if head => head = false,
                _ => {
                    self.table_dimensions = self
                        .table_dimensions
                        .checked_add(1)
                        .ok_or_else(|| resource(self.path, "table dimension count overflow"))?;
                    if self.table_dimensions > self.limits.max_table_dimension_values {
                        return Err(resource(
                            self.path,
                            "table dimension ceiling exceeded before AST allocation",
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn table_specific_preflights_stop_before_later_malformed_tokens() {
        let mut cells = Budget::new(
            "cells",
            SchematicDocumentationSourceLimits {
                max_table_cells_per_table: 0,
                ..Default::default()
            },
        );
        assert_eq!(
            cells
                .cell_candidates("(cells (table_cell) \"unterminated")
                .unwrap_err()
                .kind,
            SourceBundleErrorKind::ResourceLimit
        );
        let mut dims = Budget::new(
            "dims",
            SchematicDocumentationSourceLimits {
                max_table_dimension_values: 0,
                ..Default::default()
            },
        );
        assert_eq!(
            dims.dimension_candidates("(column_widths 1 \"unterminated")
                .unwrap_err()
                .kind,
            SourceBundleErrorKind::ResourceLimit
        );
    }
}

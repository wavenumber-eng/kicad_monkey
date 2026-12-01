//! Schematic table projection using the canonical text-box renderer.

use super::annotation_render::render_text_box;
use super::*;
use crate::plotter_text_cache::PlotterTextCacheSession;

pub(super) fn append_table_records(
    source: &str,
    spans: &GraphicSpans,
    variables: &BTreeMap<String, String>,
    metrics: Option<&PlotterTextCacheSession<'_>>,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
) -> Result<(), Error> {
    for span in &spans.tables {
        let mark = budget.mark(records);
        let result = (|| -> Result<(), Error> {
            let form = parse_span(source, span)?;
            let cell_values = child(&form, "cells").and_then(list).unwrap_or(&[]);
            let cells = || {
                cell_values.iter().skip(1).filter(|value| {
                    list(value).and_then(|values| values.first()).and_then(text)
                        == Some("table_cell")
                })
            };
            let cell_count = cells().count();
            let mut operations = Vec::new();
            for cell in cells() {
                let rendered = render_text_box(cell, variables, metrics)?;
                operations.extend(rendered.operations);
            }
            let uuid = child_string(&form, "uuid").unwrap_or_default();
            records.push(SchematicPlotRecord::Table(SchematicTableRecord {
                uuid,
                cell_count,
                operations,
            }));
            Ok(())
        })();
        budget.settle(mark, records, result, (source, span));
    }
    Ok(())
}

//! Checked native table border callbacks from stored cell frames. No Plot IR,
//! effective pen, theme resolution, grid repair or model geometry is issued.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicDocumentationTableStrokeClass {
    Border,
    Separator,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicDocumentationTableBorderKind {
    Vertical { row: usize, column: usize },
    Horizontal { row: usize, column: usize },
    ExternalTop,
    ExternalRight,
    ExternalBottom,
    ExternalLeft,
}
#[derive(Clone, Debug)]
pub struct SchematicDocumentationNativeTableStroke {
    pub raw_width: SchematicNativeLoadedNumber,
    pub used_constructor_width: bool,
    pub used_parser_default_width: bool,
    /// Original selected paint, not resolved native theme/minimum/default ink.
    pub authored: Option<SchematicDocumentationStroke>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SchematicDocumentationTableBorderSegment {
    pub callback_ordinal: usize,
    pub kind: SchematicDocumentationTableBorderKind,
    pub from_cell: SchematicDocumentationTableCellSelector,
    pub to_cell: SchematicDocumentationTableCellSelector,
    pub from: SchematicPoint,
    pub to: SchematicPoint,
    pub stroke: SchematicDocumentationTableStrokeClass,
}
#[derive(Clone, Debug)]
pub struct SchematicDocumentationNativeTableBorders {
    pub columns: usize,
    pub rows: usize,
    pub first_cell_angle_degrees: f64,
    pub normalized: bool,
    pub border_stroke: SchematicDocumentationNativeTableStroke,
    pub separator_stroke: SchematicDocumentationNativeTableStroke,
    pub segments: Vec<SchematicDocumentationTableBorderSegment>,
}

struct Cell {
    selector: SchematicDocumentationTableCellSelector,
    corners: [SchematicPoint; 4],
    span: SchematicDocumentationTableSpan,
}
struct Grid {
    columns: usize,
    rows: usize,
    cells: Vec<Cell>,
    external: bool,
    header: bool,
    horizontal: bool,
    vertical: bool,
    external_width: i64,
}
type Callback = (
    SchematicDocumentationTableBorderKind,
    usize,
    usize,
    usize,
    usize,
    SchematicDocumentationTableStrokeClass,
);

impl SchematicDocumentationReader<'_, '_> {
    #[allow(
        clippy::too_many_lines,
        reason = "table border geometry resolves outer, header, and cell dividers in one pass"
    )]
    pub fn table_border_geometry(
        &mut self,
        source: &SchematicDocumentationTableSource<'_>,
    ) -> Result<SchematicDocumentationNativeTableBorders, SourceBundleError> {
        let table = self.table_structure(source)?;
        let columns = table
            .column_count?
            .filter(|value| *value > 0)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| {
                content(
                    self.view.path,
                    "native table border profile requires an explicit positive column count",
                )
            })?;
        let handles = table.cells?;
        if handles.len() < columns || handles.len() % columns != 0 {
            return Err(content(
                self.view.path,
                "native table border profile requires at least one complete row; no cell padding or Normalize is performed",
            ));
        }
        let rows = handles.len() / columns;
        let (external, header, border) = match table.border? {
            Some(border) => (
                border.external?.unwrap_or(true),
                border.header?.unwrap_or(true),
                border.stroke?,
            ),
            None => (true, true, None),
        };
        let (horizontal, vertical, separators) = match table.separators? {
            Some(separators) => (
                separators.rows?.unwrap_or(true),
                separators.columns?.unwrap_or(true),
                separators.stroke?,
            ),
            None => (true, true, None),
        };
        let border_stroke = SchematicDocumentationNativeTableStroke {
            raw_width: native_box::raw_stroke_width(border.clone(), 1524, self.view.path)?,
            used_constructor_width: border.is_none(),
            used_parser_default_width: border
                .as_ref()
                .is_some_and(|stroke| stroke.width_mm.is_none()),
            authored: border,
        };
        let separator_stroke = SchematicDocumentationNativeTableStroke {
            raw_width: native_box::raw_stroke_width(separators.clone(), 1524, self.view.path)?,
            used_constructor_width: separators.is_none(),
            used_parser_default_width: separators
                .as_ref()
                .is_some_and(|stroke| stroke.width_mm.is_none()),
            authored: separators,
        };
        let mut normalized = border_stroke.raw_width.normalized
            || border_stroke.raw_width.clamped
            || separator_stroke.raw_width.normalized
            || separator_stroke.raw_width.clamped;
        let mut first_angle = None;
        let mut cells = Vec::new();
        cells
            .try_reserve_exact(handles.len())
            .map_err(|_| resource(self.view.path, "table border cell allocation failed"))?;
        for (index, handle) in handles.iter().enumerate() {
            let cell = self.table_cell(handle)?;
            let span = cell.span?;
            let (row, column) = (index / columns, index % columns);
            if span.columns < 0
                || span.rows < 0
                || column + span.columns as usize > columns
                || row + span.rows as usize > rows
            {
                return Err(content(
                    self.view.path,
                    "native table border profile refuses negative or out-of-grid spans",
                ));
            }
            let frame = cell.frame?;
            let angle = match first_angle {
                Some(angle) => angle,
                None => {
                    let angle =
                        native_pose::normalize_angle(frame.angle_degrees, &mut self.budget)?;
                    if !matches!(angle, 0. | 90. | 180. | 270.) {
                        return Err(content(
                            self.view.path,
                            "native rectangular table borders require a cardinal first-cell angle",
                        ));
                    }
                    normalized |= angle != frame.angle_degrees;
                    first_angle = Some(angle);
                    angle
                }
            };
            let width = native_box::raw_stroke_width(cell.stroke?, 0, self.view.path)?;
            normalized |= width.normalized
                || width.clamped
                || frame.start.normalized
                || frame.start.clamped
                || frame.end.normalized
                || frame.end.clamped;
            cells.push(Cell {
                selector: cell.selector,
                corners: corners(&frame, width.iu, angle, self.view.path)?,
                span,
            });
        }
        let grid = Grid {
            columns,
            rows,
            cells,
            external,
            header,
            horizontal,
            vertical,
            external_width: border_stroke.raw_width.iu,
        };
        // One allocation-free native walk counts and charges actual callbacks
        // before the output Vec is reserved. A second walk sees immutable facts.
        let mut count = 0usize;
        walk(&grid, |_| {
            self.budget.table_border_segments = self
                .budget
                .table_border_segments
                .checked_add(1)
                .ok_or_else(|| resource(self.view.path, "table border callback count overflow"))?;
            if self.budget.table_border_segments > self.budget.limits.max_table_border_segments {
                return Err(resource(
                    self.view.path,
                    "table aggregate border callback ceiling exceeded before output allocation",
                ));
            }
            count = count
                .checked_add(1)
                .ok_or_else(|| resource(self.view.path, "table border output count overflow"))?;
            Ok(())
        })?;
        let mut segments = Vec::new();
        segments
            .try_reserve_exact(count)
            .map_err(|_| resource(self.view.path, "table border output allocation failed"))?;
        walk(&grid, |(kind, a, corner_a, b, corner_b, stroke)| {
            segments.push(SchematicDocumentationTableBorderSegment {
                callback_ordinal: segments.len(),
                kind,
                from_cell: grid.cells[a].selector,
                to_cell: grid.cells[b].selector,
                from: grid.cells[a].corners[corner_a],
                to: grid.cells[b].corners[corner_b],
                stroke,
            });
            Ok(())
        })?;
        if count != segments.len() {
            return Err(failure(
                self.view.path,
                SourceBundleErrorKind::Contract,
                "table border immutable callback count invariant failed",
            ));
        }
        Ok(SchematicDocumentationNativeTableBorders {
            columns,
            rows,
            first_cell_angle_degrees: first_angle.ok_or_else(|| {
                failure(
                    self.view.path,
                    SourceBundleErrorKind::Contract,
                    "checked nonempty table lost its first angle",
                )
            })?,
            normalized,
            border_stroke,
            separator_stroke,
            segments,
        })
    }
}

fn corners(
    frame: &SchematicDocumentationNativeBoxFrame,
    width: i64,
    angle: f64,
    path: &str,
) -> Result<[SchematicPoint; 4], SourceBundleError> {
    let (a, b) = (frame.start.at, frame.end.at);
    let half = width.max(0) / 2;
    let bounded = |value: i64| {
        i32::try_from(value).map(i64::from).map_err(|_| {
            content(
                path,
                "native table cell bounding box exceeds defined int32 arithmetic",
            )
        })
    };
    let (left, right, top, bottom) = (
        bounded(a.x_iu.min(b.x_iu) - half)?,
        bounded(a.x_iu.max(b.x_iu) + half)?,
        bounded(a.y_iu.min(b.y_iu) - half)?,
        bounded(a.y_iu.max(b.y_iu) + half)?,
    );
    // BOX2 stores size in the vector's extended type. Defined i32 endpoints
    // may therefore have an extent greater than i32::MAX; retain that case.
    let points = [
        SchematicPoint {
            x_iu: left,
            y_iu: top,
        },
        SchematicPoint {
            x_iu: right,
            y_iu: top,
        },
        SchematicPoint {
            x_iu: right,
            y_iu: bottom,
        },
        SchematicPoint {
            x_iu: left,
            y_iu: bottom,
        },
    ];
    let indices = match angle {
        0. => [0, 1, 2, 3],
        90. => [3, 0, 1, 2],
        180. => [2, 3, 0, 1],
        270. => [1, 2, 3, 0],
        _ => {
            return Err(failure(
                path,
                SourceBundleErrorKind::Contract,
                "checked cardinal table angle disappeared",
            ));
        }
    };
    Ok(indices.map(|index| points[index]))
}

fn walk(
    grid: &Grid,
    mut emit: impl FnMut(Callback) -> Result<(), SourceBundleError>,
) -> Result<(), SourceBundleError> {
    use SchematicDocumentationTableBorderKind as K;
    use SchematicDocumentationTableStrokeClass as S;
    for column in 0..grid.columns - 1 {
        for row in 0..grid.rows {
            let stroke = if row == 0 && grid.header {
                S::Border
            } else if grid.vertical {
                S::Separator
            } else {
                continue;
            };
            let index = row * grid.columns + column;
            let cell = &grid.cells[index];
            if cell.span.columns == 0 || column + cell.span.columns as usize == grid.columns {
                continue;
            }
            emit((K::Vertical { row, column }, index, 1, index, 2, stroke))?;
        }
    }
    for row in 0..grid.rows - 1 {
        let stroke = if row == 0 && grid.header {
            S::Border
        } else if grid.horizontal {
            S::Separator
        } else {
            continue;
        };
        for column in 0..grid.columns {
            let index = row * grid.columns + column;
            let cell = &grid.cells[index];
            if cell.span.rows == 0 || row + cell.span.rows as usize == grid.rows {
                continue;
            }
            emit((K::Horizontal { row, column }, index, 2, index, 3, stroke))?;
        }
    }
    if grid.external && grid.external_width >= 0 {
        let (tl, tr, bl, br) = (
            0,
            grid.columns - 1,
            (grid.rows - 1) * grid.columns,
            grid.cells.len() - 1,
        );
        emit((K::ExternalTop, tl, 0, tr, 1, S::Border))?;
        emit((K::ExternalRight, tr, 1, br, 2, S::Border))?;
        emit((K::ExternalBottom, br, 2, bl, 3, S::Border))?;
        emit((K::ExternalLeft, bl, 3, tl, 0, S::Border))?;
    }
    Ok(())
}

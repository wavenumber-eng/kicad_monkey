//! Authored board text, independent of whether plotting produces geometry.

use super::*;

/// One source `gr_text` owner, including empty and hidden text.
/// Coordinates remain KiCad millimetres and angles remain authored degrees.
#[derive(Clone, Debug, PartialEq)]
pub struct PcbBoardText {
    pub graphic_index: usize,
    pub text: String,
    pub at: PcbPoint,
    pub angle: f64,
    pub layer: String,
    pub knockout: bool,
    pub hidden: bool,
    pub locked: bool,
    pub effects: KiCadTextEffects,
    pub render_cache_range: Option<Range<usize>>,
    pub uuid: Option<String>,
    pub custom_properties: BTreeMap<String, String>,
    pub source_range: Range<usize>,
}

impl PcbView<'_> {
    /// Read the actual nested text of a selected dimension through the existing
    /// source text decoder. The index belongs to `dimensions()` source order.
    pub fn dimension_text(&self, index: usize) -> Result<Option<PcbBoardText>, Error> {
        if !self.selection.contains(PcbFamily::Dimensions) {
            return Err(Error::build(
                ErrorKind::UnexpectedToken,
                "dimensions were not selected",
            ));
        }
        let dimension = self.dimensions.get(index).ok_or_else(|| {
            Error::build(
                ErrorKind::UnexpectedToken,
                "dimension index does not resolve",
            )
        })?;
        let children = direct_children(
            self.source,
            dimension,
            self.limits.max_object_children,
            self.limits,
        )?;
        child(&children, "gr_text")
            .map(|span| board_text_from_span(self.source, index, span, self.limits))
            .transpose()
    }

    /// Read selected board text in source order without invoking the plotter.
    /// Cache presence is retained even when a plotter would reject its content.
    pub fn board_texts(&self) -> impl Iterator<Item = Result<PcbBoardText, Error>> + '_ {
        self.graphics
            .iter()
            .enumerate()
            .filter(move |(_, span)| {
                self.selection.contains(PcbFamily::Graphics)
                    && span.head.as_deref() == Some("gr_text")
            })
            .map(|(index, span)| board_text_from_span(self.source, index, span, self.limits))
    }

    /// Read selected board text boxes in source order; the index is the
    /// graphic's position among all board graphics, as for board text.
    pub fn board_text_boxes(&self) -> impl Iterator<Item = Result<PcbBoardTextBox, Error>> + '_ {
        self.graphics
            .iter()
            .enumerate()
            .filter(move |(_, span)| {
                self.selection.contains(PcbFamily::Graphics)
                    && span.head.as_deref() == Some("gr_text_box")
            })
            .map(|(index, span)| board_text_box_from_span(self.source, index, span, self.limits))
    }
}

fn board_text_box_from_span(
    source: &str,
    graphic_index: usize,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbBoardTextBox, Error> {
    let typed = footprints::footprint_text_box_from_span(
        source,
        &IndexedNestedForm {
            parent_index: 0,
            span: span.clone(),
        },
        limits,
    )?;
    // A board box may lead with the legacy `locked` token before its text.
    let header = bounded_scalar_values(source, span, limits.max_object_children)?;
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    Ok(PcbBoardTextBox {
        graphic_index,
        text: decode::board_text_value(&header, span)?,
        start: typed.start,
        end: typed.end,
        margins: typed.margins,
        angle: typed.angle,
        polygon_points: typed.polygon_points,
        layer: typed.layer,
        locked: decode::graphic_locked(source, span, &header, &children, limits)?,
        effects: typed.effects,
        stroke_width: typed.stroke_width,
        stroke_kind: typed.stroke_kind,
        border: typed.border,
        knockout: typed.knockout,
        render_cache_range: typed.render_cache_range,
        uuid: typed.uuid,
        custom_properties: typed.custom_properties,
        source_range: typed.source_range,
    })
}

/// The board plotter's border width when the source stores none (or zero).
const TEXT_BOX_BORDER_DEFAULT_WIDTH_MM: f64 = 0.2;
/// The wrap glyph width the board plotter uses for a zero-width font.
const TEXT_BOX_WRAP_DEFAULT_SIZE_NM: i64 = 1_270_000;

impl PcbBoardTextBox {
    /// The box outline as stored: the rectangle's corners from `start` round
    /// to `end`, or the polygon's own points.
    pub fn outline(&self) -> Vec<PcbPoint> {
        if !self.polygon_points.is_empty() {
            return self.polygon_points.clone();
        }
        let (start, end) = (self.start, self.end);
        vec![
            start,
            PcbPoint {
                x: end.x,
                y: start.y,
            },
            end,
            PcbPoint {
                x: start.x,
                y: end.y,
            },
        ]
    }

    /// The box's corners in the text's own frame, as the board plotter
    /// orders them after KiCad `PCB_TEXTBOX::GetCornersInSequence`: top-left,
    /// top-right, bottom-right and bottom-left as the text reads.
    pub fn frame_corners(&self) -> [PcbPoint; 4] {
        self.corners(0.0).map(|[x, y]| PcbPoint { x, y })
    }

    /// Where the text is drawn: the frame corner its justification names,
    /// moved in by the margins along the text's axes (the board plotter's
    /// `GrTextBox._draw_position`). A mirrored box anchors at its other side.
    pub fn draw_position(&self) -> PcbPoint {
        let inflate = self
            .stroke_width
            .filter(|width| *width > 0.0)
            .unwrap_or(0.0)
            / 2.0;
        let corners = self.corners(inflate);
        let effects = self.effects.clone().unwrap_or_default();
        let (mut horizontal, vertical) = justification(&effects.justify);
        if effects.justify.iter().any(|token| token == "mirror") {
            horizontal = -horizontal;
        }
        // The justified corner, edge midpoint or center of the frame.
        let along = |a: [f64; 2], b: [f64; 2], sign: i8| {
            let t = f64::from(sign + 1) / 2.0;
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        };
        let anchor = along(
            along(corners[0], corners[1], horizontal),
            along(corners[3], corners[2], horizontal),
            vertical,
        );
        let [left, top, right, bottom] = self.margins;
        let offset_x = inset(horizontal, left, right);
        let offset_y = inset(vertical, top, bottom);
        let (sin, cos) = self.angle.to_radians().sin_cos();
        PcbPoint {
            x: anchor[0] + offset_x * cos + offset_y * sin,
            y: anchor[1] + offset_y * cos - offset_x * sin,
        }
    }

    /// The text as the board plotter wraps stroke-font text-box text to the
    /// box's column (KiCad `PCB_TEXTBOX::GetShownText`, at spaces only).
    pub fn newstroke_wrapped_text(&self, text: &str) -> Result<String, Error> {
        let horizontal = {
            let angle = self.angle.rem_euclid(360.0);
            angle.abs() <= 1e-9 || (angle - 180.0).abs() <= 1e-9
        };
        let [left, top, right, bottom] = self.margins;
        let width = if horizontal {
            (self.end.x - self.start.x).abs() - left - right
        } else {
            (self.end.y - self.start.y).abs() - top - bottom
        };
        let size_x = self.effects.as_ref().map_or_else(
            || KiCadTextEffects::default().font.size_x,
            |effects| effects.font.size_x,
        );
        let size_x_nm = match crate::plotter_ir::mm_to_nm(size_x)? {
            0 => TEXT_BOX_WRAP_DEFAULT_SIZE_NM,
            size => size,
        };
        Ok(crate::board_plotter_ir::text_wrap::wrap_text_box(
            text,
            width.max(0.0),
            size_x_nm,
        ))
    }

    /// The width the border is drawn with, or none when the box draws no
    /// border; an absent or zero width is the board plotter's 0.2 mm.
    pub fn border_width(&self) -> Option<f64> {
        if self.border != Some(true) {
            return None;
        }
        match self.stroke_width {
            Some(width) if width < 0.0 => None,
            Some(width) if width > 0.0 => Some(width),
            _ => Some(TEXT_BOX_BORDER_DEFAULT_WIDTH_MM),
        }
    }

    /// The drawn border in integer nanometres (right/down), as polylines:
    /// one closed outline for a solid border, each dash of a patterned
    /// border as its own two-point segment (each side is stroked alone).
    pub fn border_polylines_nm(&self) -> Result<Vec<Vec<[i64; 2]>>, Error> {
        let Some(width) = self.border_width() else {
            return Ok(Vec::new());
        };
        let points = self
            .outline()
            .into_iter()
            .map(|point| {
                Ok([
                    crate::plotter_ir::mm_to_nm(point.x)?,
                    crate::plotter_ir::mm_to_nm(point.y)?,
                ])
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let style = border_style(self.stroke_kind.as_deref())?;
        let Some(style) = style else {
            let mut closed = points;
            if let Some(first) = closed.first().copied() {
                closed.push(first);
            }
            return Ok(vec![closed]);
        };
        let width_nm = crate::plotter_ir::mm_to_nm(width)?;
        let mut result = Vec::new();
        for (index, start) in points.iter().enumerate() {
            let end = points[(index + 1) % points.len()];
            for [x1, y1, x2, y2] in crate::plotter_ir::decompose_segment(
                start[0],
                start[1],
                end[0],
                end[1],
                width_nm,
                style,
                usize::MAX,
            )? {
                result.push(vec![[x1, y1], [x2, y2]]);
            }
        }
        Ok(result)
    }

    /// The text-frame corners, a rectangle's grown by `inflate` on each side.
    fn corners(&self, inflate: f64) -> [[f64; 2]; 4] {
        let points = &self.polygon_points;
        let angle = self.angle.rem_euclid(360.0);
        let cardinal = ((angle / 90.0).round() * 90.0 - angle).abs() <= 1e-9;
        if !points.is_empty() && !cardinal {
            return noncardinal_corners(points, angle);
        }
        let extents = |values: &mut dyn Iterator<Item = f64>| {
            values.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
                (low.min(value), high.max(value))
            })
        };
        let ((left, right), (top, bottom)) = if points.is_empty() {
            (
                (self.start.x.min(self.end.x), self.start.x.max(self.end.x)),
                (self.start.y.min(self.end.y), self.start.y.max(self.end.y)),
            )
        } else {
            (
                extents(&mut points.iter().map(|point| point.x)),
                extents(&mut points.iter().map(|point| point.y)),
            )
        };
        let (left, right, top, bottom) = (
            left - inflate,
            right + inflate,
            top - inflate,
            bottom + inflate,
        );
        // A cardinal angle starts the sequence that many corners back.
        let base = [[left, top], [right, top], [right, bottom], [left, bottom]];
        let turns = if cardinal {
            (angle / 90.0).round() as usize % 4
        } else {
            0
        };
        std::array::from_fn(|index| base[(index + 4 - turns) % 4])
    }
}

/// A rotated polygon box's corners, from the points with the extreme
/// coordinates, in the order the text reads them.
fn noncardinal_corners(points: &[PcbPoint], angle: f64) -> [[f64; 2]; 4] {
    let pick = |better: fn(&PcbPoint, &PcbPoint) -> bool| {
        let mut best = points[0];
        for point in &points[1..] {
            if better(point, &best) {
                best = *point;
            }
        }
        [best.x, best.y]
    };
    let min_x = pick(|a, b| a.x < b.x);
    let max_x = pick(|a, b| a.x > b.x);
    let min_y = pick(|a, b| a.y < b.y);
    let max_y = pick(|a, b| a.y > b.y);
    if angle < 90.0 {
        [min_x, min_y, max_x, max_y]
    } else if angle < 180.0 {
        [max_y, min_x, min_y, max_x]
    } else if angle < 270.0 {
        [max_x, max_y, min_x, min_y]
    } else {
        [min_y, max_x, max_y, min_x]
    }
}

/// The margin a justification moves in by along one axis: the low side's
/// inward, the high side's back, none when centered.
fn inset(sign: i8, low: f64, high: f64) -> f64 {
    match sign {
        -1 => low,
        1 => -high,
        _ => 0.0,
    }
}

/// A border's stroke type as a dash pattern; solid has none.
fn border_style(kind: Option<&str>) -> Result<Option<crate::plotter_ir::StrokeStyle>, Error> {
    use crate::plotter_ir::StrokeStyle;
    Ok(match kind {
        None | Some("default" | "solid") => None,
        Some("dash") => Some(StrokeStyle::Dash),
        Some("dot") => Some(StrokeStyle::Dot),
        Some("dash_dot") => Some(StrokeStyle::DashDot),
        Some("dash_dot_dot") => Some(StrokeStyle::DashDotDot),
        Some(_) => {
            return Err(Error::build(
                ErrorKind::UnexpectedToken,
                "Unsupported text box border stroke type",
            ));
        }
    })
}

/// Justify tokens as signs: -1 left/top, 0 center, 1 right/bottom.
fn justification(justify: &[String]) -> (i8, i8) {
    let (mut horizontal, mut vertical) = (0, 0);
    for token in justify {
        match token.as_str() {
            "left" => horizontal = -1,
            "right" => horizontal = 1,
            "top" => vertical = -1,
            "bottom" => vertical = 1,
            _ => {}
        }
    }
    (horizontal, vertical)
}

/// One source `gr_text_box` owner: a text box on the board, typed like a
/// footprint text box. Coordinates remain KiCad millimetres (right/down) and
/// the angle is the authored text angle in degrees.
#[derive(Clone, Debug, PartialEq)]
pub struct PcbBoardTextBox {
    pub graphic_index: usize,
    pub text: String,
    /// The stored rectangle; a polygon box keeps its points' extents here.
    pub start: PcbPoint,
    pub end: PcbPoint,
    /// `(margins left top right bottom)`, millimetres.
    pub margins: [f64; 4],
    pub angle: f64,
    /// A box rotated off the axes is stored as its four points.
    pub polygon_points: Vec<PcbPoint>,
    pub layer: String,
    pub locked: bool,
    pub effects: Option<KiCadTextEffects>,
    pub stroke_width: Option<f64>,
    pub stroke_kind: Option<String>,
    pub border: Option<bool>,
    pub knockout: Option<bool>,
    pub render_cache_range: Option<Range<usize>>,
    pub uuid: Option<String>,
    pub custom_properties: BTreeMap<String, String>,
    pub source_range: Range<usize>,
}

fn board_text_from_span(
    source: &str,
    graphic_index: usize,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbBoardText, Error> {
    let header = bounded_scalar_values(source, span, limits.max_object_children)?;
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    let at = optional_vector(
        source,
        &children,
        "at",
        [0.0; 3],
        limits.max_object_children,
    )?;
    let effects =
        footprints::text_effects_from_children(source, &children, limits)?.unwrap_or_default();
    let (layer, knockout) = footprints::text_layer(source, &children, limits.max_object_children)?;
    Ok(PcbBoardText {
        graphic_index,
        text: decode::board_text_value(&header, span)?,
        at: PcbPoint { x: at[0], y: at[1] },
        angle: at[2],
        layer,
        knockout,
        hidden: has_flag(&header, "hide")
            || child_bool(source, &children, "hide")?
            || effects.hidden,
        locked: decode::graphic_locked(source, span, &header, &children, limits)?,
        effects,
        render_cache_range: child(&children, "render_cache").map(|span| span.range.clone()),
        uuid: optional_uuid(source, &children)?,
        custom_properties: custom_properties_from_children(source, &children)?,
        source_range: span.range.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_retains_authored_pose_effects_and_absolute_ranges() {
        let source = r#"(kicad_pcb (version 20250114)
          (gr_line (start 0 0) (end 1 1) (layer "F.Cu"))
          (gr_text locked "" (at 2 3 47) (layer "B.SilkS" knockout)
            (uuid "11111111-1111-4111-8111-111111111111")
            (effects (font (face "Arial") (size 1.5 2) (thickness 0.2)
              bold italic (line_spacing 1.4)) (justify right bottom mirror) hide)
            (render_cache "stale" 0)))"#;
        let view = PcbView::parse(source, PcbLimits::default()).unwrap();
        let text = view.board_texts().next().unwrap().unwrap();
        assert_eq!(text.graphic_index, 1);
        assert_eq!(
            (&*text.text, text.at.x, text.at.y, text.angle),
            ("", 2., 3., 47.)
        );
        assert_eq!(text.layer, "B.SilkS");
        assert!(text.hidden && text.locked && text.knockout);
        assert_eq!(
            (text.effects.font.size_x, text.effects.font.size_y),
            (2., 1.5)
        );
        assert_eq!(text.effects.font.thickness, Some(0.2));
        assert_eq!(text.effects.font.line_spacing, Some(1.4));
        assert!(text.effects.font.bold && text.effects.font.italic);
        assert_eq!(text.effects.justify, ["right", "bottom", "mirror"]);
        assert_eq!(
            &source[text.render_cache_range.unwrap()],
            "(render_cache \"stale\" 0)"
        );
        assert!(source[text.effects.source_range.unwrap()].starts_with("(effects"));
        assert!(source[text.source_range].starts_with("(gr_text"));
    }

    #[test]
    fn board_text_box_keeps_its_box_frame_border_and_wrap() {
        let source = r#"(kicad_pcb (version 20250114)
          (gr_text "plain" (at 1 1 0) (layer "F.SilkS"))
          (gr_text_box "two words"
            (start 10 20) (end 22 25) (margins 1 1 1 1) (angle 90)
            (layer "F.Cu") (uuid "11111111-1111-4111-8111-111111111111")
            (effects (font (size 1.2 1.2) (thickness 0.18)) (justify left top))
            (border yes) (stroke (width 0.15) (type dash)) (knockout no)))"#;
        let view = PcbView::parse(source, PcbLimits::default()).unwrap();
        let boxes = view
            .board_text_boxes()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let [text_box] = boxes.as_slice() else {
            panic!("one board text box")
        };
        assert_eq!(text_box.graphic_index, 1);
        assert_eq!(text_box.text, "two words");
        assert_eq!(
            (text_box.layer.as_str(), text_box.margins),
            ("F.Cu", [1.0; 4])
        );
        assert_eq!(
            (text_box.border, text_box.knockout, text_box.stroke_width),
            (Some(true), Some(false), Some(0.15))
        );
        // At 90 degrees the text reads up: its top-left is the bottom-left.
        let corners = text_box.frame_corners();
        assert_eq!((corners[0].x, corners[0].y), (10.0, 25.0));
        assert_eq!((corners[1].x, corners[1].y), (10.0, 20.0));
        let at = text_box.draw_position();
        assert!((at.x - 10.925).abs() < 1e-9 && (at.y - 24.075).abs() < 1e-9);
        // A 5 mm tall box less its margins is 3 mm: the words wrap.
        assert_eq!(
            text_box.newstroke_wrapped_text("two words").unwrap(),
            "two\nwords"
        );
        assert_eq!(text_box.border_width(), Some(0.15));
        let dashes = text_box.border_polylines_nm().unwrap();
        assert!(dashes.len() > 4 && dashes.iter().all(|dash| dash.len() == 2));
        let solid = PcbBoardTextBox {
            stroke_kind: Some("solid".into()),
            ..text_box.clone()
        };
        assert_eq!(
            solid.border_polylines_nm().unwrap(),
            vec![vec![
                [10_000_000, 20_000_000],
                [22_000_000, 20_000_000],
                [22_000_000, 25_000_000],
                [10_000_000, 25_000_000],
                [10_000_000, 20_000_000],
            ]]
        );
        let unbordered = PcbBoardTextBox {
            border: None,
            ..text_box.clone()
        };
        assert!(unbordered.border_polylines_nm().unwrap().is_empty());
        assert!(view.board_texts().all(|text| text.unwrap().text == "plain"));
    }

    #[test]
    fn board_text_defaults_selection_and_limits_follow_source_reader() {
        let source = r#"(kicad_pcb (version 20250114) (gr_text ""))"#;
        let view = PcbView::parse(source, PcbLimits::default()).unwrap();
        let text = view.board_texts().next().unwrap().unwrap();
        assert_eq!((text.at.x, text.at.y, text.angle), (0., 0., 0.));
        assert_eq!(text.effects, KiCadTextEffects::default());
        assert!(!text.hidden && !text.locked && text.render_cache_range.is_none());
        let view =
            PcbView::parse_selected(source, PcbLimits::default(), PcbSelection::none()).unwrap();
        assert!(view.board_texts().next().is_none());
        let source = r#"(kicad_pcb (version 20250114)
          (gr_text "" (effects (font (size 1 1)) (justify left right top bottom))))"#;
        let limits = PcbLimits {
            max_text_justify_tokens: 2,
            ..Default::default()
        };
        let view = PcbView::parse(source, limits).unwrap();
        assert!(view.board_texts().next().unwrap().is_err());
    }
}

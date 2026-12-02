use super::image_decode;
use super::{
    DEFAULT_KICAD_VERSION_TEXT, Paper, SchematicPlotContext, SchematicPlotOperation,
    SchematicTitleBlock, color_hex, model_error,
};
use crate::plotter_ir::mm_to_nm;
use crate::plotter_types::{
    PlotterFill, PlotterImage, PlotterOperation, PlotterPoly, PlotterRect, PlotterText,
    PlotterTextHAlign, PlotterTextVAlign,
};
use crate::sexpr::{Error, ErrorKind, ErrorPhase, Position, parse};
use crate::worksheet::{
    WorksheetBitmap, WorksheetCorner, WorksheetItem, WorksheetPoint, WorksheetRepeat,
    WorksheetSetup, WorksheetText, WorksheetView,
};
use std::collections::BTreeMap;

const DRAWING_SHEET_COLOR: &str = "#840000FF";
const BACKGROUND_COLOR: &str = "#F5F4EFFF";
const DRAWING_SHEET_MIN_WIDTH_NM: i64 = 152_400;
/// KiCad resolves nested text variables at most this many times: its
/// default `m_ResolveTextRecursionDepth` (common/advanced_config.cpp:326,
/// used by common/common.cpp:338-345).
const MAX_EXPANSION_DEPTH: usize = 6;

#[derive(Clone, Copy)]
struct WorksheetPage {
    setup: WorksheetSetup,
    width_mm: f64,
    height_mm: f64,
}

struct WorksheetTextContext<'a> {
    paper: &'a Paper,
    title: Option<&'a SchematicTitleBlock>,
    plot: &'a SchematicPlotContext,
    page: WorksheetPage,
}

pub(super) fn drawing_sheet_operations(
    paper: &Paper,
    title_block: Option<&SchematicTitleBlock>,
    width_nm: i64,
    height_nm: i64,
    context: &SchematicPlotContext,
) -> Result<Vec<SchematicPlotOperation>, Error> {
    let worksheet = worksheet_text(context)?;
    // The drawing sheet must be one well-formed S-expression before its
    // items are decoded lazily.
    parse(worksheet)?;
    let view = WorksheetView::parse(worksheet)?;
    let setup = view.setup()?;
    let mut operations = Vec::new();
    operations.push(
        PlotterOperation::Rect(PlotterRect {
            x1: 0,
            y1: 0,
            x2: width_nm,
            y2: height_nm,
            fill: PlotterFill::FilledShape,
            width_nm: 100,
            corner_radius_nm: 0,
            layer: None,
            stroke_color: Some(BACKGROUND_COLOR.to_owned()),
            fill_color: Some(BACKGROUND_COLOR.to_owned()),
            line_style: None,
        })
        .into(),
    );
    let page = WorksheetPage {
        setup,
        width_mm: width_nm as f64 / 1_000_000.0,
        height_mm: height_nm as f64 / 1_000_000.0,
    };
    append_worksheet_items(
        &view,
        WorksheetTextContext {
            paper,
            title: title_block,
            plot: context,
            page,
        },
        &mut operations,
    )?;
    Ok(operations)
}

fn append_worksheet_items(
    view: &WorksheetView<'_>,
    context: WorksheetTextContext<'_>,
    operations: &mut Vec<SchematicPlotOperation>,
) -> Result<(), Error> {
    for item in view.items() {
        let item = item?;
        let (option, _) = item_option_repeat(&item);
        if (option == "page1only" && context.plot.sheet_index != 1)
            || (option == "notonpage1" && context.plot.sheet_index == 1)
        {
            continue;
        }
        match item {
            WorksheetItem::Line(item) => line_operations(
                operations,
                &item.start,
                &item.end,
                item.line_width.unwrap_or(context.page.setup.line_width),
                item.repeat,
                context.page,
            )?,
            WorksheetItem::Rect(item) => rect_operations(
                operations,
                &item.start,
                &item.end,
                item.line_width.unwrap_or(context.page.setup.line_width),
                item.repeat,
                context.page,
            )?,
            WorksheetItem::Text(item) => text_operations(operations, &item, &context)?,
            WorksheetItem::Bitmap(item) => bitmap_operations(operations, &item, context.page)?,
            WorksheetItem::Polygon(_) => {}
        }
    }
    Ok(())
}

fn worksheet_text(context: &SchematicPlotContext) -> Result<&str, Error> {
    let Some(bytes) = context.worksheet_source.as_deref() else {
        return Ok(crate::worksheet::DEFAULT_WORKSHEET_SOURCE);
    };
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    std::str::from_utf8(bytes).map_err(|_| {
        Error::at(
            ErrorPhase::Lex,
            ErrorKind::InvalidUtf8,
            "worksheet sidecar is not UTF-8",
            Position::START,
        )
    })
}

fn item_option_repeat(item: &WorksheetItem) -> (&str, WorksheetRepeat) {
    match item {
        WorksheetItem::Line(value) => (&value.option, value.repeat),
        WorksheetItem::Rect(value) => (&value.option, value.repeat),
        WorksheetItem::Polygon(value) => (&value.option, value.repeat),
        WorksheetItem::Text(value) => (&value.option, value.repeat),
        WorksheetItem::Bitmap(value) => (&value.option, value.repeat),
    }
}

fn repeat_count(repeat: WorksheetRepeat) -> usize {
    usize::try_from(repeat.count.max(1)).unwrap_or(usize::MAX)
}

fn line_operations(
    operations: &mut Vec<SchematicPlotOperation>,
    start: &WorksheetPoint,
    end: &WorksheetPoint,
    width_mm: f64,
    repeat: WorksheetRepeat,
    page: WorksheetPage,
) -> Result<(), Error> {
    for index in 0..repeat_count(repeat) {
        let delta = (
            repeat.increment_x * index as f64,
            repeat.increment_y * index as f64,
        );
        let a = resolve_point(*start, page.width_mm, page.height_mm, page.setup, delta);
        let b = resolve_point(*end, page.width_mm, page.height_mm, page.setup, delta);
        if index > 0
            && !(inside(a, page.width_mm, page.height_mm, page.setup)
                && inside(b, page.width_mm, page.height_mm, page.setup))
        {
            continue;
        }
        operations.push(
            PlotterOperation::PlotPoly(PlotterPoly {
                points: vec![
                    [mm_to_nm(a.0)?, mm_to_nm(a.1)?],
                    [mm_to_nm(b.0)?, mm_to_nm(b.1)?],
                ],
                fill: PlotterFill::NoFill,
                width_nm: drawing_width(width_mm)?,
                layer: None,
                stroke_color: Some(DRAWING_SHEET_COLOR.to_owned()),
                fill_color: None,
                line_style: None,
            })
            .into(),
        );
    }
    Ok(())
}

fn rect_operations(
    operations: &mut Vec<SchematicPlotOperation>,
    start: &WorksheetPoint,
    end: &WorksheetPoint,
    width_mm: f64,
    repeat: WorksheetRepeat,
    page: WorksheetPage,
) -> Result<(), Error> {
    for index in 0..repeat_count(repeat) {
        let delta = (
            repeat.increment_x * index as f64,
            repeat.increment_y * index as f64,
        );
        let a = resolve_point(*start, page.width_mm, page.height_mm, page.setup, delta);
        let b = resolve_point(*end, page.width_mm, page.height_mm, page.setup, delta);
        if index > 0
            && !(inside(a, page.width_mm, page.height_mm, page.setup)
                && inside(b, page.width_mm, page.height_mm, page.setup))
        {
            continue;
        }
        operations.push(
            PlotterOperation::Rect(PlotterRect {
                x1: mm_to_nm(a.0)?,
                y1: mm_to_nm(a.1)?,
                x2: mm_to_nm(b.0)?,
                y2: mm_to_nm(b.1)?,
                fill: PlotterFill::NoFill,
                width_nm: drawing_width(width_mm)?,
                corner_radius_nm: 0,
                layer: None,
                stroke_color: Some(DRAWING_SHEET_COLOR.to_owned()),
                fill_color: None,
                line_style: None,
            })
            .into(),
        );
    }
    Ok(())
}

fn text_operations(
    operations: &mut Vec<SchematicPlotOperation>,
    item: &WorksheetText,
    context: &WorksheetTextContext<'_>,
) -> Result<(), Error> {
    let count = repeat_count(item.repeat);
    let increment =
        item.repeat.increment_label + i64::from(item.repeat.increment_label == 0 && count > 1);
    let size_x = if item.font.size_x == 0.0 {
        context.page.setup.text_size_x
    } else {
        item.font.size_x
    };
    let size_y = if item.font.size_y == 0.0 {
        context.page.setup.text_size_x
    } else {
        item.font.size_y
    };
    let size_x_nm = mm_to_nm(size_x)?;
    let size_y_nm = mm_to_nm(size_y)?;
    let width_mm = item
        .font
        .line_width
        .unwrap_or(context.page.setup.text_line_width);
    let pen_width = if item.font.bold {
        ((size_x_nm.abs().min(size_y_nm.abs()) as f64 / 5.0).round_ties_even() as i64)
            .max(DRAWING_SHEET_MIN_WIDTH_NM)
    } else {
        drawing_width(width_mm)?
    };
    let (h_align, v_align) = alignments(&item.justify);
    for index in 0..count {
        let point = resolve_point(
            item.position,
            context.page.width_mm,
            context.page.height_mm,
            context.page.setup,
            (
                item.repeat.increment_x * index as f64,
                item.repeat.increment_y * index as f64,
            ),
        );
        if index > 0
            && !inside(
                point,
                context.page.width_mm,
                context.page.height_mm,
                context.page.setup,
            )
        {
            continue;
        }
        let raw = if index > 0 && increment != 0 {
            increment_label(&item.text, (index as i64).saturating_mul(increment))
        } else {
            item.text.clone()
        };
        let mut body = expand_text(&raw, context.paper, context.title, context.plot)?;
        if body.ends_with("\r\n") {
            body.truncate(body.len() - 2)
        } else if body.ends_with('\r') || body.ends_with('\n') {
            body.pop();
        }
        let font_face = if item.font.face.is_empty() {
            "Arial"
        } else {
            item.font.face.as_str()
        };
        let color = item
            .font
            .color
            .and_then(|c| color_hex(c.red, c.green, c.blue, c.alpha))
            .unwrap_or_else(|| DRAWING_SHEET_COLOR.to_owned());
        operations.push(
            PlotterOperation::Text(PlotterText {
                x: mm_to_nm(point.0)?,
                y: mm_to_nm(point.1)?,
                multiline: body.contains('\n'),
                text: body,
                color,
                orient_deg: item.rotate,
                size_x_nm,
                size_y_nm,
                h_align,
                v_align,
                pen_width_nm: pen_width,
                italic: item.font.italic,
                bold: item.font.bold,
                mirror: false,
                font_face: font_face.to_owned(),
                layer: None,
            })
            .into(),
        );
    }
    Ok(())
}

fn bitmap_operations(
    operations: &mut Vec<SchematicPlotOperation>,
    item: &WorksheetBitmap,
    page: WorksheetPage,
) -> Result<(), Error> {
    if !item.scale.is_finite() || item.scale <= 0.0 {
        return Err(model_error(
            "Worksheet bitmap scale must be finite and positive",
        ));
    }
    let encoded = item.data_parts.concat();
    let decoded = image_decode::decode_base64(&encoded)?;
    let metadata = image_decode::image_metadata(&decoded)?;
    if metadata.format != image_decode::ImageFormat::Png {
        return Err(model_error("Worksheet bitmap is not PNG"));
    }
    let ppi = Some(metadata.effective_ppi());
    let width_nm = image_decode::extent_nm(metadata.width, item.scale, ppi)?;
    let height_nm = image_decode::extent_nm(metadata.height, item.scale, ppi)?;
    for index in 0..repeat_count(item.repeat) {
        let point = resolve_point(
            item.position,
            page.width_mm,
            page.height_mm,
            page.setup,
            (
                item.repeat.increment_x * index as f64,
                item.repeat.increment_y * index as f64,
            ),
        );
        if index > 0 && !inside(point, page.width_mm, page.height_mm, page.setup) {
            continue;
        }
        operations.push(SchematicPlotOperation::PlotImage(PlotterImage {
            x: mm_to_nm(point.0)?,
            y: mm_to_nm(point.1)?,
            width_nm,
            height_nm,
            scale: item.scale,
            image_data_b64: encoded.clone(),
            image_format: "png".to_owned(),
            stroke_color: Some(DRAWING_SHEET_COLOR.to_owned()),
            rotate_deg: None,
            opacity: None,
        }));
    }
    Ok(())
}

fn resolve_point(
    point: WorksheetPoint,
    page_w: f64,
    page_h: f64,
    setup: WorksheetSetup,
    delta: (f64, f64),
) -> (f64, f64) {
    let (l, r, t, b) = (
        setup.left_margin,
        setup.right_margin,
        setup.top_margin,
        setup.bottom_margin,
    );
    let (origin_x, origin_y, sx, sy) = match point.corner {
        WorksheetCorner::LeftTop => (l, t, 1.0, 1.0),
        WorksheetCorner::RightTop => (page_w - r, t, -1.0, 1.0),
        WorksheetCorner::LeftBottom => (l, page_h - b, 1.0, -1.0),
        WorksheetCorner::RightBottom | WorksheetCorner::None => {
            (page_w - r, page_h - b, -1.0, -1.0)
        }
    };
    (
        origin_x + sx * (point.x + delta.0),
        origin_y + sy * (point.y + delta.1),
    )
}
fn inside(point: (f64, f64), page_w: f64, page_h: f64, setup: WorksheetSetup) -> bool {
    point.0 >= setup.left_margin
        && point.0 <= page_w - setup.right_margin
        && point.1 >= setup.top_margin
        && point.1 <= page_h - setup.bottom_margin
}
fn drawing_width(width: f64) -> Result<i64, Error> {
    Ok(mm_to_nm(width)?.max(DRAWING_SHEET_MIN_WIDTH_NM))
}
fn alignments(values: &[String]) -> (PlotterTextHAlign, PlotterTextVAlign) {
    let (mut h, mut v) = (PlotterTextHAlign::Left, PlotterTextVAlign::Center);
    for value in values {
        match value.as_str() {
            "left" => h = PlotterTextHAlign::Left,
            "center" => h = PlotterTextHAlign::Center,
            "right" => h = PlotterTextHAlign::Right,
            "top" => v = PlotterTextVAlign::Top,
            "bottom" => v = PlotterTextVAlign::Bottom,
            _ => {}
        }
    }
    (h, v)
}

fn increment_label(value: &str, increment: i64) -> String {
    let Some(last) = value.chars().last() else {
        return value.to_owned();
    };
    if last.is_ascii_digit() {
        let split = value.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        return value[split..]
            .parse::<i64>()
            .ok()
            .and_then(|number| number.checked_add(increment))
            .map_or_else(
                || value.to_owned(),
                |number| format!("{}{number}", &value[..split]),
            );
    }
    if last.is_alphabetic() {
        let prefix = &value[..value.len() - last.len_utf8()];
        return u32::try_from(i64::from(last as u32).saturating_add(increment))
            .ok()
            .and_then(char::from_u32)
            .map_or_else(|| value.to_owned(), |next| format!("{prefix}{next}"));
    }
    value.to_owned()
}

fn expand_text(
    value: &str,
    paper: &Paper,
    title: Option<&SchematicTitleBlock>,
    context: &SchematicPlotContext,
) -> Result<String, Error> {
    let mut builtins: BTreeMap<String, String> = BTreeMap::new();
    let title = title.cloned().unwrap_or_default();
    builtins.insert("TITLE".to_owned(), title.title);
    builtins.insert("ISSUE_DATE".to_owned(), title.date);
    builtins.insert("REVISION".to_owned(), title.revision);
    builtins.insert("REV".to_owned(), builtins["REVISION"].clone());
    builtins.insert("COMPANY".to_owned(), title.company);
    builtins.insert("PAPER".to_owned(), paper.size.clone());
    builtins.insert(
        "FILENAME".to_owned(),
        context
            .source_path
            .as_deref()
            .and_then(|path| path.rsplit(['/', '\\']).next())
            .unwrap_or("")
            .to_owned(),
    );
    builtins.insert("SHEETPATH".to_owned(), context.sheet_path.clone());
    // The root sheet has a name too: KiCad 10.0.8 fills it from the project's
    // top-level sheet entry, or "Root" (eeschema/eeschema_helpers.cpp:188-195;
    // `ProjectView::root_sheet_name`). The caller supplies it.
    builtins.insert("SHEETNAME".to_owned(), context.sheet_name.clone());
    builtins.insert(
        "KICAD_VERSION".to_owned(),
        DEFAULT_KICAD_VERSION_TEXT.to_owned(),
    );
    builtins.insert("#".to_owned(), context.sheet_index.to_string());
    builtins.insert("##".to_owned(), context.sheet_count.to_string());
    builtins.insert("SHEETNUMBER".to_owned(), context.sheet_index.to_string());
    builtins.insert("SHEETCOUNT".to_owned(), context.sheet_count.to_string());
    builtins.insert("VARIANT".to_owned(), String::new());
    for index in 1..10 {
        builtins.insert(
            format!("COMMENT{index}"),
            title
                .comments
                .get(&(index as i64))
                .cloned()
                .unwrap_or_default(),
        );
    }
    let mut out = value.to_owned();
    for _ in 0..MAX_EXPANSION_DEPTH {
        let next = expand_modern_once(&out, &builtins, context);
        if next == out {
            break;
        }
        out = next;
    }
    Ok(expand_legacy(&out, &builtins))
}

fn expand_modern_once(
    value: &str,
    builtins: &BTreeMap<String, String>,
    context: &SchematicPlotContext,
) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let tail = &rest[start + 2..];
        let Some(end) = tail.find('}') else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let name = tail[..end].trim();
        if name.is_empty() {
            out.push_str("${");
            out.push_str(&tail[..=end]);
        } else if let Some(value) = builtins.get(name) {
            let value = value.replace("\\n", "\n");
            let self_reference = value.len() == name.len().saturating_add(3)
                && value.starts_with("${")
                && value.ends_with('}')
                && &value[2..value.len() - 1] == name;
            if self_reference {
                out.push_str(context.project_variables.get(name).unwrap_or(&value));
            } else {
                out.push_str(&value);
            }
        } else if let Some(value) = context.project_variables.get(name) {
            out.push_str(value);
        } else {
            out.push_str("${");
            out.push_str(&tail[..=end]);
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

fn expand_legacy(value: &str, builtins: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let chars = value.chars().collect::<Vec<_>>();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] != '%' || index + 1 >= chars.len() {
            out.push(chars[index]);
            index += 1;
            continue;
        }
        let code = chars[index + 1];
        if code == '%' {
            out.push('%');
            index += 2;
            continue;
        }
        if code == 'C' && index + 2 < chars.len() && chars[index + 2].is_ascii_digit() {
            let slot = chars[index + 2].to_digit(10).unwrap() + 1;
            let key = format!("COMMENT{slot}");
            out.push_str(builtins.get(key.as_str()).map_or("", String::as_str));
            index += 3;
            continue;
        }
        let key = match code {
            'K' => Some("KICAD_VERSION"),
            'Z' => Some("PAPER"),
            'Y' => Some("COMPANY"),
            'D' => Some("ISSUE_DATE"),
            'R' => Some("REVISION"),
            'S' => Some("#"),
            'N' => Some("##"),
            'F' => Some("FILENAME"),
            'P' => Some("SHEETPATH"),
            'T' => Some("TITLE"),
            _ => None,
        };
        if let Some(key) = key {
            out.push_str(builtins.get(key).map_or("", String::as_str));
            index += 2;
        } else {
            out.push('%');
            index += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SchematicPlotVariables;

    /// Twin of Python's `test_nested_variables_resolve_six_times_like_kicad`:
    /// KiCad's `m_ResolveTextRecursionDepth` defaults to 6
    /// (common/advanced_config.cpp:326; common/common.cpp:338-345).
    #[test]
    fn nested_variables_resolve_six_times_like_kicad() {
        let mut chain = (0..8)
            .map(|index| (format!("V{index}"), format!("${{V{}}}", index + 1)))
            .collect::<Vec<_>>();
        chain.push(("V8".to_owned(), "end".to_owned()));
        let context = SchematicPlotContext {
            project_variables: SchematicPlotVariables::from_entries(chain),
            ..SchematicPlotContext::default()
        };
        let expanded = expand_text("${V0}", &Paper::default(), None, &context).unwrap();
        assert_eq!(expanded, "${V6}");
    }
}

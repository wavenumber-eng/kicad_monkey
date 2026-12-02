use crate::{SourceBundleError, SourceBundleErrorKind};

const fn is_stacked_pin_special(ch: char) -> bool {
    matches!(ch, '[' | ']' | ',' | '-' | '\\')
}

fn split_stacked_pin_items(inner: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\'
            && let Some(&next) = chars.peek()
            && is_stacked_pin_special(next)
        {
            current.push(ch);
            current.push(next);
            chars.next();
        } else if ch == ',' {
            parts.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    parts.push(current);
    parts
}

fn find_unescaped_dash(text: &str) -> Option<usize> {
    let mut iter = text.char_indices().peekable();
    while let Some((idx, ch)) = iter.next() {
        if ch == '\\'
            && let Some(&(_, next)) = iter.peek()
            && is_stacked_pin_special(next)
        {
            iter.next();
        } else if ch == '-' {
            return Some(idx);
        }
    }
    None
}

/// Strip backslash escapes preceding `[ ] , - \`; preserve any other backslash literally.
#[must_use]
pub fn unescape_stacked_pin_item(item: &str) -> String {
    let mut out = String::with_capacity(item.len());
    let mut chars = item.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\'
            && let Some(&next) = chars.peek()
            && is_stacked_pin_special(next)
        {
            out.push(next);
            chars.next();
        } else {
            out.push(ch);
        }
    }
    out
}

/// KiCad v11 (`20261123`) stacked pin number display mode (`common/pin_type.h:104-114`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StackedPinNumberDisplay {
    #[default]
    All,
    First,
    FirstAndIcon,
    FirstAndCount,
    IconOnly,
}

impl StackedPinNumberDisplay {
    #[must_use]
    pub fn from_wire(token: &str) -> Self {
        match token {
            "first" => Self::First,
            "first_and_icon" => Self::FirstAndIcon,
            "first_and_count" => Self::FirstAndCount,
            "icon_only" => Self::IconOnly,
            _ => Self::All,
        }
    }
}

/// Summary text emitted alongside the 3-bar stack icon for compact display modes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StackedPinSummary {
    pub head: String,
    pub tail: String,
}

/// Natural-order string compare matching KiCad's `StrNumCmp` (case-sensitive).
#[must_use]
pub fn str_num_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut i = a.chars().peekable();
    let mut j = b.chars().peekable();
    while let (Some(&c1_init), Some(&c2_init)) = (i.peek(), j.peek()) {
        let mut c1 = c1_init;
        let mut c2 = c2_init;
        if c1.is_ascii_digit() && c2.is_ascii_digit() {
            let mut n1: u128 = 0;
            while let Some(&d) = i.peek() {
                if !d.is_ascii_digit() {
                    break;
                }
                n1 = n1
                    .saturating_mul(10)
                    .saturating_add(u128::from((d as u8) - b'0'));
                i.next();
            }
            let mut n2: u128 = 0;
            while let Some(&d) = j.peek() {
                if !d.is_ascii_digit() {
                    break;
                }
                n2 = n2
                    .saturating_mul(10)
                    .saturating_add(u128::from((d as u8) - b'0'));
                j.next();
            }
            match n1.cmp(&n2) {
                std::cmp::Ordering::Equal => {}
                non_eq => return non_eq,
            }
            c1 = i.peek().copied().unwrap_or('\0');
            c2 = j.peek().copied().unwrap_or('\0');
        }
        match c1.cmp(&c2) {
            std::cmp::Ordering::Equal => {}
            non_eq => return non_eq,
        }
        i.next();
        j.next();
    }
    match (i.peek(), j.peek()) {
        (None, Some(_)) => std::cmp::Ordering::Less,
        (Some(_), None) => std::cmp::Ordering::Greater,
        _ => std::cmp::Ordering::Equal,
    }
}

/// Mirror KiCad `SummarizeStackedPinNotation` -> `(smallest, count, valid)`.
#[must_use]
pub fn summarize_stacked_pin_notation(value: &str) -> (String, usize, bool) {
    if value.len() < 2 || !value.starts_with('[') || !value.ends_with(']') {
        let valid = !value.contains('[') && !value.contains(']');
        return (value.to_owned(), 1, valid);
    }
    let mut smallest = String::new();
    let mut count: usize = 0;
    for raw in split_stacked_pin_items(&value[1..value.len() - 1]) {
        let part = raw.trim();
        if part.is_empty() {
            continue;
        }
        let (candidate, span) = if let Some(dash) = find_unescaped_dash(part) {
            let left = unescape_stacked_pin_item(&part[..dash]);
            let right = unescape_stacked_pin_item(&part[dash + 1..]);
            let (Some((lp, lv)), Some((rp, rv))) = (
                alpha_numeric_pin(left.trim()),
                alpha_numeric_pin(right.trim()),
            ) else {
                return (value.to_owned(), 1, false);
            };
            if lp != rp || lv > rv {
                return (value.to_owned(), 1, false);
            }
            let Ok(span_usize) = usize::try_from(rv - lv) else {
                return (value.to_owned(), 1, false);
            };
            (format!("{lp}{lv}"), span_usize)
        } else {
            (unescape_stacked_pin_item(part), 0)
        };
        let Some(next_count) = count.checked_add(span).and_then(|v| v.checked_add(1)) else {
            return (value.to_owned(), 1, false);
        };
        if count == 0 || str_num_cmp(&candidate, &smallest) == std::cmp::Ordering::Less {
            smallest = candidate;
        }
        count = next_count;
    }
    if count == 0 {
        return (value.to_owned(), 1, false);
    }
    (smallest, count, true)
}

/// Return true when `value` is valid `[...]` stacked notation with `>= 2` logical pins.
#[must_use]
pub fn is_stacked_pin_notation(value: &str) -> bool {
    if !(value.starts_with('[') && value.ends_with(']')) {
        return false;
    }
    let (_, count, valid) = summarize_stacked_pin_notation(value);
    valid && count >= 2
}

/// Mirror KiCad `SummarizeStackedPinForDisplay` (`eeschema/sch_pin.cpp:93-118`).
#[must_use]
pub fn summarize_stacked_pin_for_display(
    value: &str,
    display: StackedPinNumberDisplay,
) -> Option<StackedPinSummary> {
    if !matches!(
        display,
        StackedPinNumberDisplay::FirstAndIcon
            | StackedPinNumberDisplay::FirstAndCount
            | StackedPinNumberDisplay::IconOnly
    ) {
        return None;
    }
    if !(value.starts_with('[') && value.ends_with(']')) {
        return None;
    }
    let (first, count, valid) = summarize_stacked_pin_notation(value);
    if !valid || count < 2 {
        return None;
    }
    match display {
        StackedPinNumberDisplay::IconOnly => Some(StackedPinSummary {
            head: String::new(),
            tail: String::new(),
        }),
        StackedPinNumberDisplay::FirstAndIcon => Some(StackedPinSummary {
            head: first,
            tail: String::new(),
        }),
        StackedPinNumberDisplay::FirstAndCount => Some(StackedPinSummary {
            head: first,
            tail: count.to_string(),
        }),
        _ => None,
    }
}

/// Format a pin number for schematic/symbol display by unescaping stacked-pin items.
#[allow(dead_code, reason = "convenience wrapper around default All mode")]
#[must_use]
pub fn format_stacked_pin_display(value: &str) -> String {
    format_stacked_pin_display_with_mode(value, StackedPinNumberDisplay::All)
}

/// Format a pin number for display honoring KiCad v11 `number_display` modes.
#[must_use]
pub fn format_stacked_pin_display_with_mode(
    value: &str,
    display: StackedPinNumberDisplay,
) -> String {
    if !(value.starts_with('[') && value.ends_with(']')) {
        return value.to_owned();
    }
    if display == StackedPinNumberDisplay::First {
        let (first, _, valid) = summarize_stacked_pin_notation(value);
        if valid {
            return first;
        }
    } else if let Some(summary) = summarize_stacked_pin_for_display(value, display) {
        return summary.head;
    }
    let items: Vec<String> = split_stacked_pin_items(&value[1..value.len() - 1])
        .into_iter()
        .map(|part| unescape_stacked_pin_item(part.trim()))
        .filter(|part| !part.is_empty())
        .collect();
    if items.is_empty() {
        return value.to_owned();
    }
    format!("[{}]", items.join(","))
}

const STACK_ICON_MAX_SIZE_NM: i64 = 1_500_000;
const DEFAULT_PIN_NUM_SIZE_NM: i64 = 1_270_000;

/// Mirror KiCad `StackedPinIconSize` (`eeschema/sch_pin.cpp:52-65`).
#[must_use]
pub fn stacked_pin_icon_size_nm(num_text_size_nm: i64, name_text_size_nm: i64) -> i64 {
    let mut size = num_text_size_nm;
    if size <= 0 {
        size = name_text_size_nm;
    }
    if size <= 0 {
        size = DEFAULT_PIN_NUM_SIZE_NM;
    }
    size.min(STACK_ICON_MAX_SIZE_NM)
}

/// Mirror KiCad `StackedPinIconExtents` (`eeschema/sch_pin.cpp:68-74`).
#[must_use]
pub fn stacked_pin_icon_extents_nm(icon_size_nm: i64) -> (i64, i64) {
    let thickness = (icon_size_nm / 8).max(1);
    let pitch = (icon_size_nm * 3) / 10;
    ((icon_size_nm * 4) / 5, 2 * pitch + thickness)
}

/// Mirror KiCad `BuildStackedPinIconBars` -> 3 `(x1, y1, x2, y2)` rects.
#[must_use]
pub fn stacked_pin_icon_bars_nm(
    center_x: i64,
    center_y: i64,
    icon_size_nm: i64,
    vertical: bool,
) -> [(i64, i64, i64, i64); 3] {
    let thickness = (icon_size_nm / 8).max(1);
    let pitch = (icon_size_nm * 3) / 10;
    let length = (icon_size_nm * 4) / 5;
    let mut bars = [(0i64, 0i64, 0i64, 0i64); 3];
    for (idx, bar) in [-1i64, 0, 1].into_iter().enumerate() {
        bars[idx] = if vertical {
            let cx = center_x + bar * pitch;
            let x1 = cx - thickness / 2;
            let y1 = center_y - length / 2;
            (x1, y1, x1 + thickness, y1 + length)
        } else {
            let cy = center_y + bar * pitch;
            let x1 = center_x - length / 2;
            let y1 = cy - thickness / 2;
            (x1, y1, x1 + length, y1 + thickness)
        };
    }
    bars
}

/// Estimate KiCad default stroke-font text width in nm.
#[must_use]
pub fn measure_stroke_text_width_nm(text: &str, size_x_nm: i64) -> i64 {
    if text.is_empty() || size_x_nm <= 0 {
        return 0;
    }
    let units: u64 = text
        .chars()
        .map(|ch| u64::from(cad_text_realization::stroke_width_units(ch).unwrap_or(14)))
        .sum();
    ((units as f64 / 21.0) * size_x_nm as f64).round() as i64
}

/// Layout offsets for `LayoutStackedPinSummary` (`eeschema/sch_pin.cpp:121-161`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StackedPinSummaryLayout {
    pub extents_x: i64,
    pub extents_y: i64,
    pub head_start: i64,
    pub icon_center: i64,
    pub tail_start: i64,
    pub tail_size: i64,
    pub tail_drop: i64,
    pub outward_shift: i64,
}

/// Mirror KiCad `LayoutStackedPinSummary` (`eeschema/sch_pin.cpp:121-161`).
#[must_use]
pub fn layout_stacked_pin_summary_nm(
    summary: &StackedPinSummary,
    text_size_nm: i64,
    icon_size_nm: i64,
    pin_length_nm: i64,
) -> StackedPinSummaryLayout {
    let (icon_w, icon_h) = stacked_pin_icon_extents_nm(icon_size_nm);
    let head_gap = icon_size_nm / 4;
    let tail_gap = icon_size_nm / 8;
    let tail_size = ((text_size_nm * 3) / 5).max(0);

    let head_w = if !summary.head.is_empty() && text_size_nm > 0 {
        measure_stroke_text_width_nm(&summary.head, text_size_nm)
    } else {
        0
    };
    let head_h = if head_w > 0 { text_size_nm } else { 0 };
    let tail_w = if !summary.tail.is_empty() && tail_size > 0 {
        measure_stroke_text_width_nm(&summary.tail, tail_size)
    } else {
        0
    };
    let tail_h = if tail_w > 0 { tail_size } else { 0 };

    let head_span = if head_w > 0 { head_w + head_gap } else { 0 };
    let tail_span = if tail_w > 0 { tail_w + tail_gap } else { 0 };
    let width = head_span + icon_w + tail_span;

    let eff_tail_size = if tail_w > 0 { tail_size } else { 0 };
    let tail_drop = if tail_w > 0 { text_size_nm / 5 } else { 0 };
    let tail_reach = if tail_w > 0 {
        2 * (tail_drop + tail_h / 2)
    } else {
        0
    };

    let extents_y = head_h.max(icon_h).max(text_size_nm).max(tail_reach);
    let head_start = -(width / 2);
    let icon_center = head_start + head_span + icon_w / 2;
    let tail_start = head_start + head_span + icon_w + tail_gap;
    let outward_shift = ((width - pin_length_nm) / 2).max(0);

    StackedPinSummaryLayout {
        extents_x: width,
        extents_y,
        head_start,
        icon_center,
        tail_start,
        tail_size: eff_tail_size,
        tail_drop,
        outward_shift,
    }
}

/// Expand KiCad's stacked pin number syntax, `[1,3-5]`, including v11 (`20260622`)
/// backslash escapes (`\[`, `\]`, `\,`, `\-`, `\\`), into its physical pad numbers.
pub(crate) fn expand_stacked_pin(
    value: &str,
    source_path: &str,
) -> Result<Vec<String>, SourceBundleError> {
    if !(value.starts_with('[') && value.ends_with(']')) {
        return Ok(vec![value.to_owned()]);
    }
    let mut out = Vec::new();
    for raw in split_stacked_pin_items(&value[1..value.len() - 1]) {
        let part = raw.trim();
        if part.is_empty() {
            continue;
        }
        if let Some(dash) = find_unescaped_dash(part) {
            let left = unescape_stacked_pin_item(&part[..dash]);
            let right = unescape_stacked_pin_item(&part[dash + 1..]);
            if !push_range(&mut out, left.trim(), right.trim(), source_path)? {
                return Ok(vec![value.to_owned()]);
            }
        } else {
            out.push(unescape_stacked_pin_item(part));
        }
    }
    if out.is_empty() {
        return Ok(vec![value.to_owned()]);
    }
    Ok(out)
}

fn push_range(
    out: &mut Vec<String>,
    left: &str,
    right: &str,
    source_path: &str,
) -> Result<bool, SourceBundleError> {
    let Some((left_prefix, left_value)) = alpha_numeric_pin(left) else {
        return Ok(false);
    };
    let Some((right_prefix, right_value)) = alpha_numeric_pin(right) else {
        return Ok(false);
    };
    if left_prefix != right_prefix || left_value > right_value {
        return Ok(false);
    }
    let range = right_value
        .checked_sub(left_value)
        .and_then(|value| value.checked_add(1))
        .ok_or_else(|| limit_error(source_path, "stacked pin range overflows"))?;
    // The range and its expanded bytes must fit the platform before the loop.
    usize::try_from(range)
        .map_err(|_| limit_error(source_path, "stacked pin range exceeds platform size"))?;
    range_byte_count(left_prefix.len(), left_value, right_value)
        .ok_or_else(|| limit_error(source_path, "expanded pin bytes overflow"))?;
    for number in left_value..=right_value {
        out.push(format!("{left_prefix}{number}"));
    }
    Ok(true)
}

fn range_byte_count(prefix_bytes: usize, first: u64, last: u64) -> Option<usize> {
    let count = u128::from(last.checked_sub(first)?.checked_add(1)?);
    let prefix_total = (prefix_bytes as u128).checked_mul(count)?;
    let mut digit_total = 0_u128;
    let first = u128::from(first);
    let last = u128::from(last);
    let mut lower = 0_u128;
    let mut next_power = 10_u128;
    let mut digits = 1_u128;
    while lower <= last {
        let upper = last.min(next_power - 1);
        if upper >= first {
            let band_first = first.max(lower);
            let band_count = upper.checked_sub(band_first)?.checked_add(1)?;
            digit_total = digit_total.checked_add(band_count.checked_mul(digits)?)?;
        }
        lower = next_power;
        next_power = next_power.checked_mul(10)?;
        digits = digits.checked_add(1)?;
    }
    usize::try_from(prefix_total.checked_add(digit_total)?).ok()
}

fn alpha_numeric_pin(value: &str) -> Option<(&str, u64)> {
    let suffix = value
        .char_indices()
        .rev()
        .take_while(|(_, character)| character.is_ascii_digit())
        .last()
        .map_or(value.len(), |(index, _)| index);
    (suffix < value.len())
        .then(|| {
            value[suffix..]
                .parse()
                .ok()
                .map(|number| (&value[..suffix], number))
        })
        .flatten()
}

fn limit_error(source_path: &str, message: &str) -> SourceBundleError {
    SourceBundleError::new(
        SourceBundleErrorKind::ResourceLimit,
        Some(source_path),
        message,
    )
}

#[cfg(test)]
mod tests {
    use super::{expand_stacked_pin, format_stacked_pin_display, range_byte_count};

    #[test]
    fn range_bytes_cover_decimal_boundaries_without_enumeration() {
        assert_eq!(range_byte_count(2, 0, 0), Some(3));
        assert_eq!(range_byte_count(2, 8, 12), Some(18));
        assert_eq!(range_byte_count(0, 98, 102), Some(13));
        assert_eq!(range_byte_count(1, u64::MAX - 1, u64::MAX), Some(42));
    }

    #[test]
    fn v11_escaped_stacked_pins_expand_and_display_like_kicad() {
        assert_eq!(
            expand_stacked_pin(r"[A\-1,B\,2,C\[3\],D\\4,E\X]", "").unwrap(),
            vec!["A-1", "B,2", "C[3]", r"D\4", r"E\X"]
        );
        assert_eq!(
            expand_stacked_pin(r"[P\-1-P\-3]", "").unwrap(),
            vec!["P-1", "P-2", "P-3"]
        );
        assert_eq!(format_stacked_pin_display(r"[A\-1,B\,2]"), "[A-1,B,2]");
    }
}

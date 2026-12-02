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

/// Format a pin number for schematic/symbol display by unescaping stacked-pin items.
#[must_use]
pub fn format_stacked_pin_display(value: &str) -> String {
    if !(value.starts_with('[') && value.ends_with(']')) {
        return value.to_owned();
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

//! Bounded source-placement fallback when optional outline metrics are absent.
//! The width-table estimate is the existing Python schematic fallback policy.
use super::*;
use cad_text_realization::stroke_width_units;

#[derive(Default)]
struct Width {
    stack: Vec<bool>,
    styled_depth: usize,
    units: u64,
}
impl Width {
    fn feed(&mut self, text: &str) {
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if matches!(ch, '_' | '^' | '~') && chars.peek() == Some(&'{') {
                let styled = matches!(ch, '_' | '^');
                self.stack.push(styled);
                self.styled_depth += usize::from(styled);
                chars.next();
            } else if ch == '}' && !self.stack.is_empty() {
                self.styled_depth -= usize::from(self.stack.pop().unwrap());
            } else {
                let multiplier = if self.styled_depth == 0 { 25 } else { 16 };
                self.units = self
                    .units
                    .saturating_add(u64::from(stroke_width_units(ch).unwrap_or(0)) * multiplier);
            }
        }
    }
    fn nm(&self, size_x_nm: i64) -> f64 {
        self.units as f64 * size_x_nm as f64 * 0.88 / 525.0
    }
}

pub(super) fn width_nm(text: &str, size_x_nm: i64) -> Result<i64, Error> {
    let mut width = 0.0f64;
    for line in text.split('\n') {
        let mut state = Width::default();
        state.feed(line);
        width = width.max(state.nm(size_x_nm));
    }
    if !width.is_finite() || width > 9_007_199_254_740_900.0 {
        return Err(model_error("Approximate schematic text width is unsafe"));
    }
    Ok((width / 100.0).round() as i64 * 100)
}

/// Each word is scanned at most twice; wrapping never repeatedly measures prefixes.
pub(super) fn wrap_line(line: &str, width_nm: i64, size_x_nm: i64) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut width = Width::default();
    for word in line.split(' ') {
        let previous_len = current.len();
        if !current.is_empty() {
            current.push(' ');
            width.feed(" ");
        }
        current.push_str(word);
        width.feed(word);
        if previous_len > 0 && width.nm(size_x_nm) > width_nm as f64 {
            current.truncate(previous_len);
            lines.push(current.trim_end().to_owned());
            current.clear();
            current.push_str(word);
            width = Width::default();
            width.feed(word);
        }
    }
    lines.push(current.trim_end().to_owned());
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fallback_width_and_wrapping_preserve_source_policy_without_font_bytes() {
        assert_eq!(width_nm("A", 1_000_000).unwrap(), 754_300);
        assert_eq!(width_nm("A\nAA", 1_000_000).unwrap(), 1_508_600);
        assert_eq!(
            width_nm("~{A}", 1_000_000).unwrap(),
            width_nm("A", 1_000_000).unwrap()
        );
        assert_eq!(width_nm("_{A}", 1_000_000).unwrap(), 482_700);
        assert!(width_nm("Ω", 1_000_000).unwrap() > 0);
        assert_eq!(wrap_line("A A", 1_600_000, 1_000_000), ["A", "A"]);
        assert_eq!(wrap_line("oversized", 1, 1_000_000), ["oversized"]);
    }
}

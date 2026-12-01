//! KiCad's file layout (`KICAD_FORMAT::Prettify`), applied while writing.
//!
//! Every list starts on a new line one tab deeper, except that a run of `(xy ..)`
//! lists stays on one line until column 99. A list with no inner list closes on
//! its own line; otherwise its `)` goes on a new line at its own depth. A token
//! that would start past column 72 wraps onto a new line and marks the list as
//! multi-line, which KiCad tracks with one flag for the whole file. The file
//! ends with a newline. Columns count bytes and a tab counts as one, as KiCad's
//! loop does.

use crate::sexpr::{Error, ErrorKind, ErrorPhase, Lexer, Position, TokenKind};
use std::fmt::Write as _;

const XY_COLUMN_LIMIT: usize = 99;
const TOKEN_WRAP_COLUMN: usize = 72;

/// Streaming writer that lays tokens out as KiCad does.
pub(crate) struct KiCadLayout<'a> {
    out: &'a mut String,
    start: usize,
    depth: usize,
    column: usize,
    last: u8,
    in_xy: bool,
    multi_line: bool,
}

impl<'a> KiCadLayout<'a> {
    /// Lay a new document out at the end of `out`.
    pub(crate) fn new(out: &'a mut String) -> Self {
        let start = out.len();
        Self {
            out,
            start,
            depth: 0,
            column: 0,
            last: 0,
            in_xy: false,
            multi_line: false,
        }
    }

    /// Bytes written since this document started.
    pub(crate) fn written(&self) -> usize {
        self.out.len() - self.start
    }

    /// `(` and its head atom; an empty head opens a list with no head.
    pub(crate) fn open(&mut self, head: &str) {
        let xy = head == "xy";
        if self.out.len() == self.start {
            self.out.push('(');
            self.column += 1;
        } else if self.in_xy && xy && self.column < XY_COLUMN_LIMIT {
            self.out.push_str(" (");
            self.column += 2;
        } else {
            self.newline();
            self.out.push('(');
            self.column += 1;
        }
        self.in_xy = xy;
        self.depth += 1;
        self.last = b'(';
        if let Some(&last) = head.as_bytes().last() {
            self.out.push_str(head);
            self.column += head.len();
            self.last = last;
        }
    }

    pub(crate) fn close(&mut self) {
        self.depth = self.depth.saturating_sub(1);
        if self.last == b')' || self.multi_line {
            self.newline();
            self.multi_line = false;
        }
        self.out.push(')');
        self.column += 1;
        self.last = b')';
    }

    /// A bare token written as given: a keyword or a number.
    pub(crate) fn atom(&mut self, token: &str) {
        self.separator();
        self.push_token(token);
    }

    /// A string, quoted and escaped as `OUTPUTFORMATTER::Quotes` does.
    pub(crate) fn quoted(&mut self, value: &str) {
        self.separator();
        let before = self.out.len();
        self.out.push('"');
        let mut rest = value;
        while let Some(index) = rest.find(['\n', '\r', '\\', '"']) {
            self.out.push_str(&rest[..index]);
            self.out.push_str(match rest.as_bytes()[index] {
                b'\n' => "\\n",
                b'\r' => "\\r",
                b'\\' => "\\\\",
                _ => "\\\"",
            });
            rest = &rest[index + 1..];
        }
        self.out.push_str(rest);
        self.out.push('"');
        self.column += self.out.len() - before;
        self.last = b'"';
    }

    pub(crate) fn integer(&mut self, value: i64) {
        self.separator();
        let before = self.out.len();
        let _ = write!(self.out, "{value}");
        self.column += self.out.len() - before;
        self.last = b'0';
    }

    /// Nanometres as millimetres, exactly and without trailing zeros. For
    /// whole multiples of KiCad's schematic unit this is what KiCad writes.
    pub(crate) fn millimetres(&mut self, nm: i64) {
        self.separator();
        let before = self.out.len();
        if nm < 0 {
            self.out.push('-');
        }
        let magnitude = nm.unsigned_abs();
        let _ = write!(self.out, "{}", magnitude / 1_000_000);
        let mut fraction = magnitude % 1_000_000;
        if fraction != 0 {
            let mut digits = 6;
            while fraction.is_multiple_of(10) {
                fraction /= 10;
                digits -= 1;
            }
            let _ = write!(self.out, ".{fraction:0digits$}");
        }
        self.column += self.out.len() - before;
        self.last = b'0';
    }

    /// A real number as C++ `fmt` writes it with `{:.Ng}`.
    pub(crate) fn general(&mut self, value: f64, precision: usize) {
        self.separator();
        let before = self.out.len();
        write_general(self.out, value, precision);
        self.column += self.out.len() - before;
        self.last = b'0';
    }

    /// `(head yes)` or `(head no)`.
    pub(crate) fn yes_no(&mut self, head: &str, value: bool) {
        self.open(head);
        self.atom(if value { "yes" } else { "no" });
        self.close();
    }

    /// The final newline.
    pub(crate) fn finish(self) {
        self.out.push('\n');
    }

    fn separator(&mut self) {
        if self.last == b'(' {
            return;
        }
        if self.in_xy || self.column < TOKEN_WRAP_COLUMN {
            self.out.push(' ');
            self.column += 1;
        } else {
            self.newline();
            self.multi_line = true;
        }
    }

    fn newline(&mut self) {
        self.out.push('\n');
        self.out.extend(std::iter::repeat_n('\t', self.depth));
        self.column = self.depth;
    }

    fn push_token(&mut self, token: &str) {
        self.out.push_str(token);
        self.column += token.len();
        self.last = token.as_bytes().last().copied().unwrap_or(self.last);
    }
}

/// Lay out KiCad S-expression text as KiCad itself saves it. Token spelling is
/// kept; whitespace outside strings is replaced. KiCad-saved files come back
/// unchanged.
pub fn prettify_kicad_source(source: &str) -> Result<String, Error> {
    let mut out = String::with_capacity(source.len() + source.len() / 8);
    let mut layout = KiCadLayout::new(&mut out);
    let mut tokens = Lexer::new(source).peekable();
    let mut depth = 0usize;
    while let Some(token) = tokens.next() {
        let token = token?;
        match token.kind {
            TokenKind::Left => {
                let head = match tokens.peek() {
                    Some(Ok(next)) if next.kind == TokenKind::Atom => next.lexeme,
                    _ => "",
                };
                if !head.is_empty() {
                    tokens.next();
                }
                layout.open(head);
                depth += 1;
            }
            TokenKind::Right => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| unbalanced(token.position))?;
                layout.close();
            }
            _ => layout.atom(token.lexeme),
        }
    }
    if depth != 0 {
        return Err(unbalanced(Position::START));
    }
    layout.finish();
    Ok(out)
}

fn unbalanced(position: Position) -> Error {
    Error::at(
        ErrorPhase::Tree,
        ErrorKind::UnbalancedClosingParenthesis,
        "Unbalanced parenthesis",
        position,
    )
}

/// printf-style `%.Pg`: `P` significant digits, fixed notation unless the
/// exponent is below -4 or at least `P`, trailing zeros removed.
fn write_general(out: &mut String, value: f64, precision: usize) {
    let precision = precision.max(1);
    if value == 0.0 || !value.is_finite() {
        out.push('0');
        return;
    }
    if value.fract() == 0.0 && value.abs() < 1e9 && precision >= 10 {
        let _ = write!(out, "{}", value as i64);
        return;
    }
    let mut scientific = String::with_capacity(32);
    let _ = write!(scientific, "{:.*e}", precision - 1, value);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent = exponent.parse::<i32>().unwrap_or(0);
    let digits = i32::try_from(precision).unwrap_or(i32::MAX);
    if exponent < -4 || exponent >= digits {
        out.push_str(trim_fraction(mantissa));
        let _ = write!(
            out,
            "e{}{:02}",
            if exponent < 0 { '-' } else { '+' },
            exponent.unsigned_abs()
        );
        return;
    }
    let decimals = usize::try_from(digits - 1 - exponent).unwrap_or(0);
    let start = out.len();
    let _ = write!(out, "{value:.decimals$}");
    let kept = trim_fraction(&out[start..]).len();
    out.truncate(start + kept);
}

fn trim_fraction(text: &str) -> &str {
    if !text.contains('.') {
        return text;
    }
    text.trim_end_matches('0').trim_end_matches('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn general(value: f64, precision: usize) -> String {
        let mut out = String::new();
        write_general(&mut out, value, precision);
        out
    }

    #[test]
    fn general_matches_printf() {
        assert_eq!(general(90.0, 6), "90");
        assert_eq!(general(22.5, 6), "22.5");
        assert_eq!(general(-45.25, 10), "-45.25");
        assert_eq!(general(0.5019607843137255, 10), "0.5019607843");
        assert_eq!(general(1.0 / 3.0, 6), "0.333333");
        assert_eq!(general(123_456_789.0, 6), "1.23457e+08");
        assert_eq!(general(0.000_012_5, 6), "1.25e-05");
        assert_eq!(general(1.0, 10), "1");
        assert_eq!(general(270.0, 10), "270");
    }

    #[test]
    fn millimetres_are_exact() {
        let mut out = String::new();
        let mut layout = KiCadLayout::new(&mut out);
        layout.open("at");
        for nm in [0, 2_540_000, -1_270_000, 254, -100, 1_000_000] {
            layout.millimetres(nm);
        }
        layout.close();
        layout.finish();
        assert_eq!(out, "(at 0 2.54 -1.27 0.000254 -0.0001 1)\n");
    }

    #[test]
    fn prettify_matches_kicad_layout() {
        let source = "(kicad_symbol_lib (version 20251024) (symbol \"R\" (pin_names (offset 0) \
            (hide yes)) (polyline (pts (xy 0 0) (xy 1 1) (xy 2 2)) (stroke (width 0) (type default)))))";
        let expected = "(kicad_symbol_lib\n\t(version 20251024)\n\t(symbol \"R\"\n\t\t(pin_names\n\
            \t\t\t(offset 0)\n\t\t\t(hide yes)\n\t\t)\n\t\t(polyline\n\t\t\t(pts\n\
            \t\t\t\t(xy 0 0) (xy 1 1) (xy 2 2)\n\t\t\t)\n\t\t\t(stroke\n\t\t\t\t(width 0)\n\
            \t\t\t\t(type default)\n\t\t\t)\n\t\t)\n\t)\n)\n";
        let laid_out = prettify_kicad_source(source).unwrap();
        assert_eq!(laid_out, expected);
        assert_eq!(prettify_kicad_source(&laid_out).unwrap(), expected);
    }

    /// A token that would start at column 72 or later wraps one tab deeper,
    /// and the list then closes on its own line.
    #[test]
    fn long_token_runs_wrap_like_kicad() {
        let names = (0..30).map(|i| format!("\"P{i}\"")).collect::<Vec<_>>();
        let source = format!("(lib (jumper_pin_groups ({})))", names.join(" "));
        let run = |range: std::ops::Range<usize>| names[range].join(" ");
        let expected = format!(
            "(lib\n\t(jumper_pin_groups\n\t\t({}\n\t\t\t{}\n\t\t\t{}\n\t\t)\n\t)\n)\n",
            run(0..14),
            run(14..26),
            run(26..30)
        );
        assert_eq!(prettify_kicad_source(&source).unwrap(), expected);
    }
}

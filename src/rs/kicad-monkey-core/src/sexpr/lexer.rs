use super::*;

impl<'a> Lexer<'a> {
    /// Create a lexer over UTF-8 source text.
    #[must_use]
    pub const fn new(source: &'a str) -> Self {
        Self {
            source,
            position: Position::START,
            line_start: 0,
            finished: false,
        }
    }

    /// Current scanner position.
    #[must_use]
    pub const fn position(&self) -> Position {
        self.position
    }

    fn scan_token(&mut self) -> Result<Option<Token<'a>>, Error> {
        self.skip_layout();
        if self.position.offset >= self.source.len() {
            return Ok(None);
        }
        let start = self.position;
        match self.source.as_bytes()[start.offset] {
            b'(' => Ok(Some(self.single_byte_token(start, TokenKind::Left))),
            b')' => Ok(Some(self.single_byte_token(start, TokenKind::Right))),
            b'"' => self.scan_quoted(start).map(Some),
            _ => Ok(Some(self.scan_atom(start))),
        }
    }

    fn single_byte_token(&mut self, start: Position, kind: TokenKind) -> Token<'a> {
        self.advance_ascii_run(start.offset + 1);
        Token {
            kind,
            lexeme: &self.source[start.offset..start.offset + 1],
            position: start,
        }
    }

    fn skip_layout(&mut self) {
        loop {
            self.skip_whitespace();
            if !self.starts_line_comment() {
                return;
            }
            self.skip_line_comment();
        }
    }

    fn skip_whitespace(&mut self) {
        while self.position.offset < self.source.len() {
            let offset = self.position.offset;
            match self.source.as_bytes()[offset] {
                b' ' | b'\t' | 0x0b | 0x0c => self.skip_ascii_horizontal_space(),
                b'\r' | b'\n' => self.advance_newline(),
                byte if byte.is_ascii() => break,
                _ => {
                    let character = self.current_non_ascii_char();
                    if !character.is_whitespace() {
                        break;
                    }
                    self.advance_non_ascii(character);
                }
            }
        }
    }

    fn skip_ascii_horizontal_space(&mut self) {
        let mut end = self.position.offset + 1;
        while end < self.source.len()
            && matches!(self.source.as_bytes()[end], b' ' | b'\t' | 0x0b | 0x0c)
        {
            end += 1;
        }
        self.advance_ascii_run(end);
    }

    fn starts_line_comment(&self) -> bool {
        self.position.offset < self.source.len()
            && self.source.as_bytes()[self.position.offset] == b'#'
            && self.source[self.line_start..self.position.offset]
                .trim()
                .is_empty()
    }

    fn skip_line_comment(&mut self) {
        let start = self.position.offset;
        let end = self.source.as_bytes()[start..]
            .iter()
            .position(|byte| matches!(byte, b'\r' | b'\n'))
            .map_or(self.source.len(), |relative| start + relative);
        self.advance_text_run(end);
    }

    fn scan_quoted(&mut self, start: Position) -> Result<Token<'a>, Error> {
        self.advance_ascii_run(start.offset + 1);
        while self.position.offset < self.source.len() {
            let offset = self.position.offset;
            match self.source.as_bytes()[offset] {
                b'"' => {
                    self.advance_ascii_run(offset + 1);
                    return Ok(Token {
                        kind: TokenKind::QuotedString,
                        lexeme: &self.source[start.offset..self.position.offset],
                        position: start,
                    });
                }
                b'\\' => {
                    self.advance_ascii_run(offset + 1);
                    self.advance_one_scalar();
                }
                b'\r' | b'\n' => self.advance_newline(),
                byte if byte.is_ascii() => self.advance_quoted_ascii_run(),
                _ => {
                    let character = self.current_non_ascii_char();
                    self.advance_non_ascii(character);
                }
            }
        }
        Err(Error::at(
            ErrorPhase::Lex,
            ErrorKind::UnterminatedString,
            "Unterminated delimited string",
            start,
        ))
    }

    fn advance_quoted_ascii_run(&mut self) {
        let mut end = self.position.offset + 1;
        while end < self.source.len()
            && self.source.as_bytes()[end].is_ascii()
            && !matches!(self.source.as_bytes()[end], b'"' | b'\\' | b'\r' | b'\n')
        {
            end += 1;
        }
        self.advance_ascii_run(end);
    }

    fn scan_atom(&mut self, start: Position) -> Token<'a> {
        while self.position.offset < self.source.len() {
            let offset = self.position.offset;
            let byte = self.source.as_bytes()[offset];
            if byte.is_ascii() {
                if byte.is_ascii_whitespace() || matches!(byte, b'(' | b')') {
                    break;
                }
                self.advance_atom_ascii_run();
            } else {
                let character = self.current_non_ascii_char();
                if character.is_whitespace() {
                    break;
                }
                self.advance_non_ascii(character);
            }
        }
        let lexeme = &self.source[start.offset..self.position.offset];
        Token {
            kind: classify_bare_token(lexeme),
            lexeme,
            position: start,
        }
    }

    fn advance_atom_ascii_run(&mut self) {
        let mut end = self.position.offset + 1;
        while end < self.source.len() {
            let candidate = self.source.as_bytes()[end];
            if !candidate.is_ascii()
                || candidate.is_ascii_whitespace()
                || matches!(candidate, b'(' | b')')
            {
                break;
            }
            end += 1;
        }
        self.advance_ascii_run(end);
    }

    fn current_non_ascii_char(&self) -> char {
        self.source[self.position.offset..]
            .chars()
            .next()
            .expect("offset is in bounds and source is valid UTF-8")
    }

    fn advance_one_scalar(&mut self) {
        let offset = self.position.offset;
        if offset >= self.source.len() {
            return;
        }
        match self.source.as_bytes()[offset] {
            b'\r' | b'\n' => self.advance_newline(),
            byte if byte.is_ascii() => self.advance_ascii_run(offset + 1),
            _ => {
                let character = self.current_non_ascii_char();
                self.advance_non_ascii(character);
            }
        }
    }

    fn advance_newline(&mut self) {
        let offset = self.position.offset;
        if self.source.as_bytes()[offset] == b'\r'
            && self.source.as_bytes().get(offset + 1) == Some(&b'\n')
        {
            self.position.offset += 2;
        } else {
            self.position.offset += 1;
        }
        self.position.line += 1;
        self.position.column = 1;
        self.line_start = self.position.offset;
    }

    fn advance_ascii_run(&mut self, end: usize) {
        debug_assert!(end >= self.position.offset);
        debug_assert!(
            self.source.as_bytes()[self.position.offset..end]
                .iter()
                .all(u8::is_ascii)
        );
        debug_assert!(
            !self.source.as_bytes()[self.position.offset..end]
                .iter()
                .any(|byte| matches!(byte, b'\r' | b'\n'))
        );
        self.position.column += end - self.position.offset;
        self.position.offset = end;
    }

    fn advance_non_ascii(&mut self, character: char) {
        debug_assert!(!character.is_ascii());
        self.position.offset += character.len_utf8();
        self.position.column += 1;
    }

    fn advance_text_run(&mut self, end: usize) {
        debug_assert!(
            !self.source.as_bytes()[self.position.offset..end]
                .iter()
                .any(|byte| matches!(byte, b'\r' | b'\n'))
        );
        self.position.column += self.source[self.position.offset..end].chars().count();
        self.position.offset = end;
    }

    pub(super) fn advance_to(&mut self, end: usize) {
        while self.position.offset < end {
            let offset = self.position.offset;
            match self.source.as_bytes()[offset] {
                b'\r' | b'\n' => self.advance_newline(),
                byte if byte.is_ascii() => {
                    let mut run_end = offset + 1;
                    while run_end < end
                        && self.source.as_bytes()[run_end].is_ascii()
                        && !matches!(self.source.as_bytes()[run_end], b'\r' | b'\n')
                    {
                        run_end += 1;
                    }
                    self.advance_ascii_run(run_end);
                }
                _ => {
                    let character = self.current_non_ascii_char();
                    self.advance_non_ascii(character);
                }
            }
        }
    }

    /// Skip the remaining body of the currently open list through its matching
    /// `)`, returning the position of that `)` without tokenizing inner forms.
    ///
    /// Returns `None` without mutating lexer state when a nested `(teardrops`
    /// form, unterminated string, or unbalanced EOF is encountered so the caller
    /// can fall back to the normal token stream with identical diagnostics.
    pub(crate) fn skip_balanced_list_body(&mut self) -> Option<Position> {
        let state = scan_balanced_body(self.source, self.position, self.line_start)?;
        let close_pos = state.close_position(self.source, self.position);
        self.position = Position {
            offset: close_pos.offset + 1,
            line: close_pos.line,
            column: close_pos.column + 1,
        };
        self.line_start = state.line_start;
        Some(close_pos)
    }
}

struct FastSkipState {
    close_offset: usize,
    newlines: usize,
    line_start: usize,
}

impl FastSkipState {
    fn close_position(&self, source: &str, start: Position) -> Position {
        let column = if self.newlines == 0 {
            start.column + scalar_count(&source[start.offset..self.close_offset])
        } else {
            1 + scalar_count(&source[self.line_start..self.close_offset])
        };
        Position {
            offset: self.close_offset,
            line: start.line + self.newlines,
            column,
        }
    }
}

fn scalar_count(slice: &str) -> usize {
    if slice.is_ascii() {
        slice.len()
    } else {
        slice.chars().count()
    }
}

fn scan_balanced_body(
    source: &str,
    start: Position,
    mut line_start: usize,
) -> Option<FastSkipState> {
    let bytes = source.as_bytes();
    let mut offset = start.offset;
    let mut depth = 1usize;
    let mut newlines = 0usize;
    while offset < bytes.len() {
        match bytes[offset] {
            b'(' => {
                if starts_teardrops_form(bytes, offset + 1) {
                    return None;
                }
                depth += 1;
                offset += 1;
            }
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(FastSkipState {
                        close_offset: offset,
                        newlines,
                        line_start,
                    });
                }
                offset += 1;
            }
            b'"' => {
                offset = skip_quoted_bytes(bytes, offset + 1, &mut newlines, &mut line_start)?;
            }
            b'#' if source[line_start..offset].trim().is_empty() => {
                offset = skip_to_newline(bytes, offset + 1);
            }
            b'\n' | b'\r' => {
                offset = advance_newline(bytes, offset, &mut newlines, &mut line_start);
            }
            _ => {
                offset += 1;
            }
        }
    }
    None
}

fn advance_newline(
    bytes: &[u8],
    offset: usize,
    newlines: &mut usize,
    line_start: &mut usize,
) -> usize {
    let step = 1 + usize::from(bytes[offset] == b'\r' && bytes.get(offset + 1) == Some(&b'\n'));
    let next = offset + step;
    *newlines += 1;
    *line_start = next;
    next
}

fn starts_teardrops_form(bytes: &[u8], mut offset: usize) -> bool {
    while offset < bytes.len() && bytes[offset].is_ascii_whitespace() {
        offset += 1;
    }
    bytes
        .get(offset..)
        .is_some_and(|rest| rest.starts_with(b"teardrops") || rest.starts_with(b"\"teardrops\""))
}

fn skip_quoted_bytes(
    bytes: &[u8],
    mut offset: usize,
    newlines: &mut usize,
    line_start: &mut usize,
) -> Option<usize> {
    while offset < bytes.len() {
        match bytes[offset] {
            b'"' => return Some(offset + 1),
            b'\\' => {
                offset += 1;
                if offset >= bytes.len() {
                    return None;
                }
                offset = advance_escaped_byte(bytes, offset, newlines, line_start);
            }
            b'\n' | b'\r' => {
                offset = advance_newline(bytes, offset, newlines, line_start);
            }
            _ => {
                offset += 1;
            }
        }
    }
    None
}

fn advance_escaped_byte(
    bytes: &[u8],
    offset: usize,
    newlines: &mut usize,
    line_start: &mut usize,
) -> usize {
    match bytes[offset] {
        b'\n' | b'\r' => advance_newline(bytes, offset, newlines, line_start),
        _ => offset + 1,
    }
}

fn skip_to_newline(bytes: &[u8], mut offset: usize) -> usize {
    while offset < bytes.len() && !matches!(bytes[offset], b'\r' | b'\n') {
        offset += 1;
    }
    offset
}

impl<'a> Iterator for Lexer<'a> {
    type Item = Result<Token<'a>, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        match self.scan_token() {
            Ok(Some(token)) => Some(Ok(token)),
            Ok(None) => {
                self.finished = true;
                None
            }
            Err(error) => {
                self.finished = true;
                Some(Err(error))
            }
        }
    }
}

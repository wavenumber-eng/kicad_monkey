use super::*;
use crate::sexpr::lexer::SkipStop;

pub(super) fn scan_form_spans_unsorted(
    source: &str,
    selector: &Selector,
) -> Result<Vec<FormSpan>, Error> {
    selector.validate()?;
    let mut scanner = FormScanner::new(selector);
    let mut skip = FastSkip::default();
    let mut lexer = Lexer::new(source);
    while let Some(token) = lexer.next() {
        scanner.consume(token?)?;
        if let Some(list_start) = scanner.skippable_list_start()
            && let Some(close_position) = skip.try_skip(&mut lexer, list_start)
        {
            scanner.close(close_position)?;
        }
    }
    scanner.finish()
}

/// Remembers where the list-body skip stopped early so that it never scans
/// the same bytes twice, which keeps the whole scan linear.
#[derive(Default)]
struct FastSkip {
    /// Start offsets of the list whose skip was blocked and of the nested
    /// lists around the blocking list, in source order.
    blocked_lists: Vec<usize>,
    /// Offset of the blocking list. The lists above may skip again once the
    /// lexer has passed it.
    blocked_at: usize,
    /// Set after a malformed body; the token stream reports the error.
    disabled: bool,
    chain: Vec<usize>,
}

impl FastSkip {
    fn try_skip(&mut self, lexer: &mut Lexer<'_>, list_start: usize) -> Option<Position> {
        if self.disabled || self.is_blocked(list_start, Lexer::position(lexer).offset) {
            return None;
        }
        match lexer.skip_balanced_list_body(&mut self.chain) {
            Ok(close_position) => Some(close_position),
            Err(SkipStop::Blocked(at)) => {
                self.blocked_at = at;
                self.blocked_lists.clear();
                self.blocked_lists.push(list_start);
                self.blocked_lists.extend_from_slice(&self.chain);
                None
            }
            Err(SkipStop::Malformed) => {
                self.disabled = true;
                None
            }
        }
    }

    fn is_blocked(&self, list_start: usize, offset: usize) -> bool {
        offset <= self.blocked_at && self.blocked_lists.binary_search(&list_start).is_ok()
    }
}

struct FormScanner<'selector, 'source> {
    selector: &'selector Selector,
    stack: Vec<Frame<Cow<'source, str>>>,
    spans: Vec<FormSpan>,
    saw_root: bool,
}

impl<'selector, 'source> FormScanner<'selector, 'source> {
    fn new(selector: &'selector Selector) -> Self {
        Self {
            selector,
            stack: Vec::new(),
            spans: Vec::new(),
            saw_root: false,
        }
    }

    fn consume(&mut self, token: Token<'source>) -> Result<(), Error> {
        match token.kind {
            TokenKind::Left => self.open(token.position),
            TokenKind::Right => self.close(token.position),
            _ => self.scalar(token),
        }
    }

    /// Start offset of the open list when nothing inside it can be selected.
    fn skippable_list_start(&self) -> Option<usize> {
        self.stack
            .last()
            .filter(|frame| {
                !frame.awaiting_head
                    && !frame.scan_children
                    && frame.head.as_deref() != Some("teardrops")
            })
            .map(|frame| frame.start.offset)
    }

    fn open(&mut self, position: Position) -> Result<(), Error> {
        // The scanner keeps an explicit stack, so nesting has no ceiling.
        self.finish_missing_parent_head();
        let visible = self.stack.last().is_none_or(|parent| parent.scan_children);
        self.stack.push(Frame {
            head: None,
            depth: self.stack.len(),
            start: position,
            visible,
            scan_children: visible,
            awaiting_head: true,
            teardrop_bare_field: TeardropBareField::None,
        });
        self.saw_root = true;
        Ok(())
    }

    fn finish_missing_parent_head(&mut self) {
        if self.stack.last().is_some_and(|parent| parent.awaiting_head) {
            let (visible, depth) = {
                let parent = self.stack.last_mut().expect("checked above");
                parent.awaiting_head = false;
                (parent.visible, parent.depth)
            };
            let scan_children = visible
                && self.selector.should_scan_children(
                    None,
                    self.stack.iter().filter_map(|frame| frame.head.as_deref()),
                    depth,
                );
            self.stack.last_mut().expect("checked above").scan_children = scan_children;
        }
    }

    fn close(&mut self, position: Position) -> Result<(), Error> {
        if self.consume_teardrop_close() {
            return Ok(());
        }
        let frame = self.stack.last().ok_or_else(|| {
            Error::at(
                ErrorPhase::Tree,
                ErrorKind::UnbalancedClosingParenthesis,
                "Unbalanced closing parenthesis",
                position,
            )
        })?;
        let selected = frame.visible
            && self.selector.matches_parts(
                frame.head.as_deref(),
                self.stack.iter().filter_map(|item| item.head.as_deref()),
                frame.depth,
            );
        let frame = self.stack.pop().expect("checked above");
        if !selected {
            return Ok(());
        }
        let mut path = self
            .stack
            .iter()
            .filter_map(|item| item.head.as_ref().map(|head| head.to_string()))
            .collect::<Vec<_>>();
        if let Some(head) = frame.head.as_ref() {
            path.push(head.to_string());
        }
        let span = closed_span(frame, path, position);
        self.retain_selected_span(span)
    }

    fn consume_teardrop_close(&mut self) -> bool {
        let Some(frame) = self.stack.last_mut() else {
            return false;
        };
        if frame.head.as_deref() != Some("teardrops")
            || frame.teardrop_bare_field != TeardropBareField::AwaitingClose
        {
            return false;
        }
        frame.teardrop_bare_field = TeardropBareField::None;
        true
    }

    fn retain_selected_span(&mut self, span: FormSpan) -> Result<(), Error> {
        self.spans.push(span);
        Ok(())
    }

    fn scalar(&mut self, token: Token<'source>) -> Result<(), Error> {
        let Some(frame) = self.stack.last() else {
            return Err(Error::at(
                ErrorPhase::Tree,
                ErrorKind::MissingOpeningParenthesis,
                "Missing initial opening parenthesis",
                token.position,
            )
            .with_token(token.lexeme));
        };
        if frame.awaiting_head {
            return self.set_frame_head(token);
        }
        let frame = self.stack.last_mut().expect("checked above");
        update_frame_teardrop_state(frame, token.lexeme);
        Ok(())
    }

    fn finish(self) -> Result<Vec<FormSpan>, Error> {
        if let Some(frame) = self.stack.last() {
            return Err(Error::at(
                ErrorPhase::Tree,
                ErrorKind::UnbalancedOpeningParenthesis,
                "Unbalanced opening parenthesis",
                frame.start,
            ));
        }
        if !self.saw_root {
            return Err(Error::at(
                ErrorPhase::Tree,
                ErrorKind::EmptyExpression,
                "No or empty expression",
                Position::START,
            ));
        }
        Ok(self.spans)
    }

    fn set_frame_head(&mut self, token: Token<'source>) -> Result<(), Error> {
        let head = token_head(&token);
        let (visible, depth) = {
            let frame = self.stack.last_mut().expect("head has an active frame");
            frame.head = Some(head);
            frame.awaiting_head = false;
            (frame.visible, frame.depth)
        };
        let scan_children = visible
            && self.selector.should_scan_children(
                self.stack.last().and_then(|frame| frame.head.as_deref()),
                self.stack.iter().filter_map(|frame| frame.head.as_deref()),
                depth,
            );
        self.stack
            .last_mut()
            .expect("head has an active frame")
            .scan_children = scan_children;
        Ok(())
    }
}

fn closed_span(frame: Frame<Cow<'_, str>>, path: Vec<String>, position: Position) -> FormSpan {
    FormSpan {
        head: frame.head.map(Cow::into_owned),
        path,
        depth: frame.depth,
        range: frame.start.offset..position.offset + 1,
        start: frame.start,
        end: Position {
            offset: position.offset + 1,
            line: position.line,
            column: position.column + 1,
        },
    }
}

fn update_frame_teardrop_state(frame: &mut Frame<Cow<'_, str>>, lexeme: &str) {
    if frame.head.as_deref() != Some("teardrops") {
        return;
    }
    frame.teardrop_bare_field = match frame.teardrop_bare_field {
        TeardropBareField::None if is_teardrop_numeric_key(lexeme) => {
            TeardropBareField::AwaitingValue
        }
        TeardropBareField::AwaitingValue => TeardropBareField::AwaitingClose,
        state => state,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top_level(source: &str) -> Result<Vec<FormSpan>, Error> {
        scan_form_spans_unsorted(
            source,
            &Selector {
                min_depth: Some(0),
                max_depth: Some(1),
                ..Selector::default()
            },
        )
    }

    #[test]
    fn fast_skip_matches_the_token_stream() {
        let cases = [
            concat!(
                "(kicad_pcb\r\n",
                "  (zone\r\n",
                "    (name \"a \\\" ) ( \\\\\r\n",
                "      café\")\r\n",
                "    # comment with unbalanced (((\r\n",
                "    (filled_polygon (pts (xy 1 2) (xy 3 4))))\r\n",
                "  (segment (start 0 0) (end 1 1))\r\n",
                ")\r\n",
            ),
            r#"(kicad_pcb (zone (tag 1/4"hex)) (segment (name "real")))"#,
            "(kicad_pcb (zone (tag a\u{b}\"b)) (segment (name \"x\")))",
            "(kicad_pcb (pad (teardrops 1 2)) (net 0 \"\"))",
            "(kicad_pcb (pad (\n  # comment\n  teardrops 1 2)) (net 0 \"\"))",
            "(kicad_pcb (pad (\u{b}teardrops best_length_ratio 0.5) x)) (net 0))",
            "(kicad_pcb (pad (\"\\x74eardrops\" best_length_ratio 0.5) x)) (net 0))",
            "(kicad_pcb (pad (\"teardrops\" best_length_ratio 0.5) x)) (net 0))",
            "(kicad_pcb (fp (a (b (teardrops best_length_ratio 0.5) c) d) e)) (net 0))",
        ];
        for source in cases {
            let full: Vec<FormSpan> = scan_form_spans_unsorted(source, &Selector::default())
                .expect("full scan should succeed")
                .into_iter()
                .filter(|span| span.depth <= 1)
                .collect();
            assert_eq!(top_level(source).expect("fast scan"), full, "{source:?}");
        }
    }

    #[test]
    fn fast_skip_leaves_malformed_input_to_the_token_stream() {
        let err = top_level("(kicad_pcb (zone \"unterminated))")
            .expect_err("unterminated string must error");
        assert_eq!(err.kind, ErrorKind::UnterminatedString);
    }
}

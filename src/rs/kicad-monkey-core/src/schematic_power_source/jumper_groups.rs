//! Definition-only original jumper declarations; no occurrence or model graph.
use super::*;
use crate::sexpr::{Lexer, TokenKind};

/// Original kind-relative library pin selector, independent of any placement.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SchematicJumperPinSelector {
    pub library_ordinal: usize,
    pub drawing_ordinal: usize,
    pub pin_ordinal: usize,
}

/// A unique, propagating original pin admitted for one explicit jumper member.
#[derive(Clone, Debug)]
pub struct SchematicJumperPin {
    selector: SchematicJumperPinSelector,
    source_range: Range<usize>,
    raw_pin_number: String,
    number: String,
}
impl SchematicJumperPin {
    pub fn selector(&self) -> SchematicJumperPinSelector {
        self.selector
    }
    pub fn source_range(&self) -> Range<usize> {
        self.source_range.clone()
    }
    pub fn raw_pin_number(&self) -> &str {
        &self.raw_pin_number
    }
    /// Native loaded pin number; group strings themselves are never normalized.
    pub fn number(&self) -> &str {
        &self.number
    }
}

/// Immutable checked declaration. No-op groups issue no pin-binding authority.
#[derive(Clone, Debug)]
pub struct SchematicNativeJumperGroup<'a> {
    _source: &'a str,
    raw_members: Vec<String>,
    members: Vec<SchematicJumperPin>,
    no_op: bool,
}
impl SchematicNativeJumperGroup<'_> {
    /// Decoded original member strings, including repeated entries, in file order.
    pub fn raw_members(&self) -> &[String] {
        &self.raw_members
    }
    /// Unique member pins in first-authored-member order, never native set order.
    pub fn members(&self) -> &[SchematicJumperPin] {
        &self.members
    }
    pub fn is_noop(&self) -> bool {
        self.no_op
    }
}

/// Original group/list-item selector. A malformed block has one refusal row
/// covering that block, with group_ordinal zero; it grants no group authority.
#[derive(Clone, Debug)]
pub struct SchematicJumperGroupRecord<'a> {
    pub block_ordinal: usize,
    pub group_ordinal: usize,
    pub source_range: Range<usize>,
    pub group: Result<SchematicNativeJumperGroup<'a>, SourceBundleError>,
}

/// Original selected/root definitions and their effective root declarations.
#[derive(Clone, Debug)]
pub struct SchematicLibraryJumperGroups<'a> {
    selected: SchematicLibrarySource<'a>,
    root: SchematicLibrarySource<'a>,
    groups: Vec<SchematicJumperGroupRecord<'a>>,
}
impl<'a> SchematicLibraryJumperGroups<'a> {
    pub fn selected(&self) -> &SchematicLibrarySource<'a> {
        &self.selected
    }
    pub fn root(&self) -> &SchematicLibrarySource<'a> {
        &self.root
    }
    pub fn groups(&self) -> &[SchematicJumperGroupRecord<'a>] {
        &self.groups
    }
}

struct Work<'a> {
    source: Budget<'a>,
    rows: usize,
    comparisons: usize,
}
impl<'a> Work<'a> {
    fn new(view: &SchematicPowerSourceView<'a>) -> Self {
        Self {
            source: Budget::new(view.limits, view.path),
            rows: 0,
            comparisons: 0,
        }
    }
    fn rows(&mut self, count: usize) -> Result<(), SourceBundleError> {
        self.rows = self
            .rows
            .checked_add(count)
            .ok_or_else(|| self.source.limit("jumper row count overflow"))?;
        if self.rows > self.source.limits.max_pin_rows {
            return Err(self
                .source
                .limit("jumper combined row/member budget exceeded"));
        }
        Ok(())
    }
    fn compare(&mut self, a: &str, b: &str) -> Result<bool, SourceBundleError> {
        self.comparisons = self
            .comparisons
            .checked_add(1)
            .ok_or_else(|| self.source.limit("jumper candidate count overflow"))?;
        if self.comparisons > self.source.limits.max_contacts {
            return Err(self.source.limit("jumper member candidate budget exceeded"));
        }
        self.source.scan(
            a.len()
                .checked_add(b.len())
                .ok_or_else(|| self.source.limit("jumper comparison byte count overflow"))?,
        )?;
        Ok(a == b)
    }
    fn reserve<T>(&self, rows: &mut Vec<T>, count: usize) -> Result<(), SourceBundleError> {
        rows.try_reserve(count)
            .map_err(|_| self.source.limit("jumper output allocation failed"))
    }
    fn owned(&self, text: &str) -> Result<String, SourceBundleError> {
        let mut result = String::new();
        result
            .try_reserve(text.len())
            .map_err(|_| self.source.limit("jumper text allocation failed"))?;
        result.push_str(text);
        Ok(result)
    }
}

fn facet<T>(
    result: Result<T, SourceBundleError>,
) -> Result<Result<T, SourceBundleError>, SourceBundleError> {
    match result {
        Err(error) if error.kind != SourceBundleErrorKind::Schematic => Err(error),
        other => Ok(other),
    }
}

impl<'a> SchematicPowerSourceView<'a> {
    /// Read effective root jumper declarations for a complete single-unit,
    /// single-body-style definition. No placement pose/alternate is selected.
    /// Missing keys return None; content refusals stay local to group records.
    /// Resource/contract failures return no partially issued receipt.
    pub fn library_jumper_groups(
        &self,
        selected_library_key: &str,
    ) -> Result<Option<SchematicLibraryJumperGroups<'_>>, SourceBundleError> {
        let mut work = Work::new(self);
        if selected_library_key.len() > self.limits.max_source_bytes {
            return Err(work.source.limit("jumper library key byte budget exceeded"));
        }
        work.source.scan(selected_library_key.len())?;
        let Some(selected) = self
            .symbols
            .library_symbol_source_for_key(selected_library_key)
        else {
            return Ok(None);
        };
        let root = self.jumper_root(selected.clone(), &mut work)?;
        let blocks = direct(root.form.source, &["jumper_pin_groups"], &mut work.source)?;
        let mut groups = Vec::new();
        let mut inventory = None;
        for (block_ordinal, block) in blocks.into_iter().enumerate() {
            let block_source = &root.form.source[block.range.clone()];
            let block_start = root.form.source_range.start + block.range.start;
            let parsed = facet(parse_block(block_source, &mut work))?;
            let spans = match parsed {
                Ok(spans) => spans,
                Err(error) => {
                    work.rows(1)?;
                    work.reserve(&mut groups, 1)?;
                    groups.push(SchematicJumperGroupRecord {
                        block_ordinal,
                        group_ordinal: 0,
                        source_range: block_start..block_start + block_source.len(),
                        group: Err(error),
                    });
                    continue;
                }
            };
            for (group_ordinal, span) in spans.into_iter().enumerate() {
                let raw = facet(parse_members(&block_source[span.range.clone()], &mut work))?;
                let group = match raw {
                    Err(error) => Err(error),
                    Ok((raw_members, unique)) if unique.len() < 2 => {
                        Ok(SchematicNativeJumperGroup {
                            _source: self.source,
                            raw_members,
                            members: Vec::new(),
                            no_op: true,
                        })
                    }
                    Ok((raw_members, unique)) => {
                        if inventory.is_none() {
                            inventory = Some(facet(self.jumper_pins(&root, &mut work))?);
                        }
                        match inventory.as_ref().expect("prepared jumper pin inventory") {
                            Err(error) => Err(error.clone()),
                            Ok(pins) => facet(resolve_members(
                                self.source,
                                raw_members,
                                &unique,
                                pins,
                                &mut work,
                            ))?,
                        }
                    }
                };
                work.reserve(&mut groups, 1)?;
                groups.push(SchematicJumperGroupRecord {
                    block_ordinal,
                    group_ordinal,
                    source_range: (block_start + span.range.start)..(block_start + span.range.end),
                    group,
                });
            }
        }
        Ok(Some(SchematicLibraryJumperGroups {
            selected,
            root,
            groups,
        }))
    }

    fn jumper_root<'view>(
        &'view self,
        mut current: SchematicLibrarySource<'view>,
        work: &mut Work<'_>,
    ) -> Result<SchematicLibrarySource<'view>, SourceBundleError> {
        let mut visited = Vec::new();
        loop {
            native_named_header(current.form.source, "symbol", &mut work.source)?;
            work.source
                .scans(visited.len(), std::mem::size_of::<usize>())?;
            if visited.contains(&current.form.ordinal) {
                return Err(content(self.path, "jumper definition inheritance cycle"));
            }
            if visited.len() >= self.limits.max_inheritance_depth {
                return Err(work
                    .source
                    .limit("jumper inheritance depth budget exceeded"));
            }
            work.reserve(&mut visited, 1)?;
            visited.push(current.form.ordinal);
            let parents = direct(current.form.source, &["extends"], &mut work.source)?;
            let Some(parent) = one_span(&parents, "extends", self.path)? else {
                return Ok(current);
            };
            let source = &current.form.source[parent.range.clone()];
            native_named_header(source, "extends", &mut work.source)?;
            let form = parse_form(source, &mut work.source)?;
            let name = scalar(&form, "extends", self.path)?
                .ok_or_else(|| content(self.path, "jumper parent name is missing"))?;
            // Native parseLibSymbol replaces this legacy LIB_ID escape before
            // linking the parent. No whitespace/case normalization is applied.
            let parent = name.replace("{slash}", "/");
            current = self
                .symbols
                .library_symbol_source_for_key(&parent)
                .ok_or_else(|| content(self.path, "jumper definition parent is missing"))?;
        }
    }

    fn jumper_pins(
        &self,
        root: &SchematicLibrarySource<'_>,
        work: &mut Work<'_>,
    ) -> Result<PinInventory, SourceBundleError> {
        let drawings = direct(
            root.form.source,
            &["symbol", "body_styles"],
            &mut work.source,
        )?;
        if body_style_count(root.form.source, &drawings, &mut work.source)? != 1 {
            return Err(content(
                self.path,
                "jumper transcode requires exactly one body style",
            ));
        }
        let mut pins = Vec::new();
        let mut numbers_complete = true;
        for (drawing_ordinal, drawing) in drawings
            .iter()
            .filter(|span| span.head.as_deref() == Some("symbol"))
            .enumerate()
        {
            let source = &root.form.source[drawing.range.clone()];
            native_named_header(source, "symbol", &mut work.source)?;
            native_tokens(source, "symbol", &mut work.source)?;
            let (unit, style) = self.drawing_header(root, drawing, &mut work.source)?;
            if unit > 1 || style > 1 {
                return Err(content(
                    self.path,
                    "jumper transcode requires exactly one unit and body style",
                ));
            }
            for (pin_ordinal, pin) in direct(source, &["pin"], &mut work.source)?
                .into_iter()
                .enumerate()
            {
                work.rows(1)?;
                let pin_source = &source[pin.range.clone()];
                let form = parse_form(pin_source, &mut work.source)?;
                let raw_number = facet(original_number(&form, pin_source, work))?;
                let number = match &raw_number {
                    Ok(number) => facet(native_pin_text(number, self.file_version, self.path))?,
                    Err(error) => Err(error.clone()),
                };
                numbers_complete &= number.is_ok();
                let qualified = facet((|| {
                    native_tokens(pin_source, "pin", &mut work.source)?;
                    native_pin_roles(pin_source, &mut work.source)?;
                    if children(&form, "alternate").next().is_some() {
                        return Err(content(
                            self.path,
                            "alternate-dependent jumper member is outside the definition-only profile",
                        ));
                    }
                    let facts = pin_facts(
                        &form,
                        None,
                        SchematicNativePowerKind::Ordinary,
                        self.file_version,
                        self.path,
                    )?;
                    if !facts.electrical_type.propagates() {
                        return Err(content(
                            self.path,
                            "native unconnected jumper member is outside this transcode profile",
                        ));
                    }
                    Ok(())
                })())?;
                let start = root.form.source_range.start + drawing.range.start + pin.range.start;
                work.reserve(&mut pins, 1)?;
                pins.push(PinRow {
                    selector: SchematicJumperPinSelector {
                        library_ordinal: root.form.ordinal,
                        drawing_ordinal,
                        pin_ordinal,
                    },
                    source_range: start..start + pin_source.len(),
                    raw_number,
                    number,
                    qualified,
                });
            }
        }
        Ok(PinInventory {
            pins,
            numbers_complete,
        })
    }
}

struct PinRow {
    selector: SchematicJumperPinSelector,
    source_range: Range<usize>,
    raw_number: Result<String, SourceBundleError>,
    number: Result<String, SourceBundleError>,
    qualified: Result<(), SourceBundleError>,
}

struct PinInventory {
    pins: Vec<PinRow>,
    numbers_complete: bool,
}

fn parse_block(source: &str, work: &mut Work<'_>) -> Result<Vec<FormSpan>, SourceBundleError> {
    native_tokens(source, "jumper_pin_groups", &mut work.source)?;
    // Count both anonymous groups and their scalar payloads BEFORE either
    // block/group AST allocates decoded strings. The existing general helper
    // counts list forms only, so it cannot enforce this additional row budget.
    work.source.scan(source.len())?;
    let mut depth = 0usize;
    for token in Lexer::new(source) {
        let token = token.map_err(|error| {
            failure(
                work.source.path,
                if error.kind == ErrorKind::ResourceLimit {
                    SourceBundleErrorKind::ResourceLimit
                } else {
                    SourceBundleErrorKind::Schematic
                },
                error,
            )
        })?;
        match token.kind {
            TokenKind::Left => {
                depth += 1;
                if depth >= 2 {
                    work.rows(1)?;
                }
            }
            TokenKind::Right => depth = depth.saturating_sub(1),
            _ if depth >= 2 => work.rows(1)?,
            _ => {}
        }
    }
    let form = parse_form(source, &mut work.source)?;
    if list(&form)
        .iter()
        .skip(1)
        .any(|item| !matches!(item, Sexp::List(_)))
    {
        return Err(content(
            work.source.path,
            "jumper block requires lists of quoted pin numbers",
        ));
    }
    work.source.scan(source.len())?;
    let spans = scan_form_spans(
        source,
        &Selector {
            min_depth: Some(1),
            max_depth: Some(1),
            ..Default::default()
        },
    )
    .map_err(|error| {
        failure(
            work.source.path,
            if error.kind == ErrorKind::ResourceLimit {
                SourceBundleErrorKind::ResourceLimit
            } else {
                SourceBundleErrorKind::Schematic
            },
            error,
        )
    })?;
    Ok(spans)
}

fn parse_members(
    source: &str,
    work: &mut Work<'_>,
) -> Result<(Vec<String>, Vec<usize>), SourceBundleError> {
    work.source.scan(source.len())?;
    for token in Lexer::new(source) {
        let token = token.map_err(|error| {
            failure(
                work.source.path,
                if error.kind == ErrorKind::ResourceLimit {
                    SourceBundleErrorKind::ResourceLimit
                } else {
                    SourceBundleErrorKind::Schematic
                },
                error,
            )
        })?;
        if token.kind == TokenKind::QuotedString {
            quoted_profile(token.lexeme, work.source.path)?;
        }
    }
    let form = parse_form(source, &mut work.source)?;
    let mut members: Vec<String> = Vec::new();
    let mut unique: Vec<usize> = Vec::new();
    work.reserve(&mut members, list(&form).len())?;
    work.reserve(&mut unique, list(&form).len())?;
    for item in list(&form) {
        let Sexp::Quoted(member) = item else {
            return Err(content(
                work.source.path,
                "native jumper members require quoted string tokens",
            ));
        };
        let mut repeated = false;
        for &index in &unique {
            if work.compare(member, &members[index])? {
                repeated = true;
                break;
            }
        }
        if !repeated {
            unique.push(members.len());
        }
        members.push(work.owned(member)?);
    }
    Ok((members, unique))
}

fn resolve_members<'a>(
    source: &'a str,
    raw_members: Vec<String>,
    unique: &[usize],
    inventory: &PinInventory,
    work: &mut Work<'_>,
) -> Result<SchematicNativeJumperGroup<'a>, SourceBundleError> {
    if !inventory.numbers_complete {
        return Err(content(
            work.source.path,
            "unknown original pin number prevents complete unique jumper matching",
        ));
    }
    let mut members = Vec::new();
    work.reserve(&mut members, unique.len())?;
    for &index in unique {
        let number = &raw_members[index];
        let mut found = None;
        for pin in &inventory.pins {
            let candidate = pin.number.as_ref().expect("checked pin-number inventory");
            if work.compare(number, candidate)? {
                if found.is_some() {
                    return Err(content(
                        work.source.path,
                        format!("jumper member {number:?} has ambiguous original pins"),
                    ));
                }
                found = Some(pin);
            }
        }
        let pin = found.ok_or_else(|| content(work.source.path, format!("jumper member {number:?} has no original pin; native missing-member skipping is outside this transcode profile")))?;
        pin.qualified.as_ref().map_err(Clone::clone)?;
        let raw_pin_number = pin.raw_number.as_ref().expect("qualified raw pin number");
        members.push(SchematicJumperPin {
            selector: pin.selector,
            source_range: pin.source_range.clone(),
            raw_pin_number: work.owned(raw_pin_number)?,
            number: work.owned(pin.number.as_ref().expect("qualified pin number"))?,
        });
    }
    Ok(SchematicNativeJumperGroup {
        _source: source,
        raw_members,
        members,
        no_op: false,
    })
}

fn original_number(
    form: &Sexp,
    source: &str,
    work: &mut Work<'_>,
) -> Result<String, SourceBundleError> {
    let raw = child_scalar_prefix(form, "number", work.source.path)?
        .ok_or_else(|| content(work.source.path, "jumper pin number is missing"))?;
    let spans = direct(source, &["number"], &mut work.source)?;
    let span = one_span(&spans, "number", work.source.path)?
        .ok_or_else(|| content(work.source.path, "jumper pin number source is missing"))?;
    let number_source = &source[span.range.clone()];
    // Keep the decoded number independently of role qualification: a quoted
    // role is a local pin refusal, not permission to match that pin. Unknown
    // byte-decoding, in contrast, prevents a complete unique-number inventory.
    let value = Lexer::new(number_source)
        .nth(2)
        .transpose()
        .map_err(|error| {
            failure(
                work.source.path,
                if error.kind == ErrorKind::ResourceLimit {
                    SourceBundleErrorKind::ResourceLimit
                } else {
                    SourceBundleErrorKind::Schematic
                },
                error,
            )
        })?
        .ok_or_else(|| content(work.source.path, "jumper pin number token is missing"))?;
    if value.kind == TokenKind::QuotedString {
        quoted_profile(value.lexeme, work.source.path)?;
    }
    Ok(raw)
}

fn native_header(
    source: &str,
    expected: &str,
    budget: &mut Budget<'_>,
) -> Result<(), SourceBundleError> {
    let head = Lexer::new(source)
        .nth(1)
        .transpose()
        .map_err(|error| {
            failure(
                budget.path,
                if error.kind == ErrorKind::ResourceLimit {
                    SourceBundleErrorKind::ResourceLimit
                } else {
                    SourceBundleErrorKind::Schematic
                },
                error,
            )
        })?
        .ok_or_else(|| content(budget.path, "native jumper definition header is missing"))?;
    native_tokens(
        &source[..head.position.offset + head.lexeme.len()],
        expected,
        budget,
    )
}

fn native_named_header(
    source: &str,
    expected: &str,
    budget: &mut Budget<'_>,
) -> Result<(), SourceBundleError> {
    native_header(source, expected, budget)?;
    let value = Lexer::new(source)
        .nth(2)
        .transpose()
        .map_err(|error| {
            failure(
                budget.path,
                if error.kind == ErrorKind::ResourceLimit {
                    SourceBundleErrorKind::ResourceLimit
                } else {
                    SourceBundleErrorKind::Schematic
                },
                error,
            )
        })?
        .ok_or_else(|| content(budget.path, "native jumper name token is missing"))?;
    // The Source lexer admits separators that DSN does not. Prove the whole
    // keyword-to-name gap too; native_tokens charges this prefix before reading.
    native_tokens(
        &source[..value.position.offset + value.lexeme.len()],
        expected,
        budget,
    )?;
    if !matches!(value.kind, TokenKind::Atom | TokenKind::QuotedString) {
        return Err(content(
            budget.path,
            "native jumper name requires a SYMBOL token, not a bare number",
        ));
    }
    if value.kind == TokenKind::QuotedString {
        quoted_profile(value.lexeme, budget.path)?;
    }
    Ok(())
}

fn native_pin_roles(source: &str, budget: &mut Budget<'_>) -> Result<(), SourceBundleError> {
    budget.scan(source.len())?;
    let mut head = false;
    for token in Lexer::new(source) {
        let token = token.map_err(|error| {
            failure(
                budget.path,
                if error.kind == ErrorKind::ResourceLimit {
                    SourceBundleErrorKind::ResourceLimit
                } else {
                    SourceBundleErrorKind::Schematic
                },
                error,
            )
        })?;
        if token.kind == TokenKind::Left {
            head = true;
        } else if head {
            if token.kind != TokenKind::Atom {
                return Err(content(
                    budget.path,
                    "consumed native pin roles require bare keywords",
                ));
            }
            head = false;
        }
    }
    Ok(())
}

/// Existing Source decoding agrees with native DSN bytes for literal UTF-8 and
/// these ASCII escapes. Non-ASCII byte escapes need a different FromUTF8 proof;
/// they must not alias a literal Unicode pin through the generic tree decoder.
fn quoted_profile(lexeme: &str, path: &str) -> Result<(), SourceBundleError> {
    let bytes = &lexeme.as_bytes()[1..lexeme.len() - 1];
    let mut index = 0;
    while index < bytes.len() {
        if matches!(bytes[index], b'\r' | b'\n' | 0) {
            return Err(content(
                path,
                "literal line-break/NUL pin strings are outside the checked jumper profile",
            ));
        }
        if bytes[index] != b'\\' {
            index += 1;
            continue;
        }
        index += 1;
        let Some(&escape) = bytes.get(index) else {
            return Err(content(path, "incomplete jumper string escape"));
        };
        match escape {
            b'"' | b'\\' | b'a' | b'b' | b'f' | b'n' | b'r' | b't' | b'v' => index += 1,
            b'x' | b'0'..=b'7' => {
                let (radix, maximum) = if escape == b'x' {
                    index += 1;
                    (16, 2)
                } else {
                    (8, 3)
                };
                let mut value = 0;
                let mut count = 0;
                while count < maximum {
                    let Some(digit) = bytes
                        .get(index)
                        .and_then(|byte| char::from(*byte).to_digit(radix))
                    else {
                        break;
                    };
                    value = value * radix + digit;
                    index += 1;
                    count += 1;
                }
                if count > 0 && (value == 0 || value >= 128) {
                    return Err(content(
                        path,
                        "NUL/non-ASCII byte escape is outside the checked jumper string profile",
                    ));
                }
            }
            _ => return Err(content(path, "unqualified jumper string escape")),
        }
    }
    Ok(())
}

/// New facet only: reject Source-only separators/quoted roles, preserving Unicode
/// inside quoted strings and source line comments. No global lexer change.
fn native_tokens(
    source: &str,
    expected_head: &str,
    budget: &mut Budget<'_>,
) -> Result<(), SourceBundleError> {
    budget.scan(source.len())?;
    let mut end = 0;
    let mut line_has_content = false;
    let mut first = true;
    let mut head = false;
    for token in Lexer::new(source) {
        let token = token.map_err(|error| {
            failure(
                budget.path,
                if error.kind == ErrorKind::ResourceLimit {
                    SourceBundleErrorKind::ResourceLimit
                } else {
                    SourceBundleErrorKind::Schematic
                },
                error,
            )
        })?;
        let mut gap = source[end..token.position.offset].bytes();
        while let Some(byte) = gap.next() {
            match byte {
                b' ' | b'\t' | b'\0' => {}
                b'\n' | b'\r' => line_has_content = false,
                b'#' if !line_has_content => {
                    for byte in gap.by_ref() {
                        if matches!(byte, b'\n' | b'\r') {
                            break;
                        }
                    }
                    line_has_content = false;
                }
                _ => {
                    return Err(content(
                        budget.path,
                        "jumper native syntax requires DSN ASCII separators",
                    ));
                }
            }
        }
        if first {
            if token.kind != TokenKind::Left {
                return Err(content(budget.path, "native jumper source requires a list"));
            }
            first = false;
            head = true;
        } else if head {
            if token.kind != TokenKind::Atom || token.lexeme != expected_head {
                return Err(content(
                    budget.path,
                    "native jumper role requires its bare keyword",
                ));
            }
            head = false;
        }
        end = token.position.offset + token.lexeme.len();
        line_has_content = true;
    }
    Ok(())
}

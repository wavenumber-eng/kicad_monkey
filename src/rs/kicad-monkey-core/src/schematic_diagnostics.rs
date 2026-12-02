//! Schematic diagnostics that travel beside the Plotter IR, never inside it.
//!
//! KiCad Monkey does not stop a page or a project for something it does not
//! fully handle. It draws by KiCad's rule, or by its best rule, and reports a
//! diagnostic here, so the Plotter IR stays comparable with KiCad's own plot.
//! The codes are shared with Python's `kicad_monkey.kicad_diagnostics`.
//! Citations are paths in the KiCad source tree.

use std::fmt;

/// How a diagnostic relates to what was drawn.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum KiCadDiagnosticSeverity {
    /// The object was left out.
    Error,
    /// The object was drawn by a rule not yet checked against KiCad.
    Warning,
    /// The object was skipped the way KiCad skips it.
    Info,
}

impl KiCadDiagnosticSeverity {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Info => "info",
        }
    }
}

/// Stable diagnostic codes. Each one names the KiCad behaviour it follows.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum KiCadDiagnosticCode {
    /// A sheet whose file is missing keeps its sheet symbol and gets an empty
    /// page; loading continues
    /// (eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:264-296).
    SheetFileMissing,
    /// A sheet whose file cannot be read or parsed gets an empty page and the
    /// rest of the hierarchy loads; only the root sheet stops KiCad
    /// (eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:269-283). KiCad
    /// Monkey also draws an empty root page instead of stopping.
    SheetFileUnreadable,
    /// A sheet that repeats one of its direct ancestors is not loaded, gets no
    /// page, and its sheet symbol is removed from the parent page
    /// (eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:217-237;
    /// eeschema/sch_sheet_path.cpp:1116-1144).
    SheetRecursion,
    /// A UUID repeated within one file is made unique while loading, by
    /// incrementing it until it is unused
    /// (eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp:118-128).
    UuidRepeated,
    /// KiCad Monkey could not draw this object; it is left out and the rest of
    /// the page is drawn.
    ObjectNotDrawn,
    /// Several symbols claim the same unit of one reference. KiCad's netlist
    /// takes a multi-unit reference once and keeps one pin per pin number
    /// (eeschema/netlist_exporters/netlist_exporter_base.cpp:231-270,457).
    ComponentUnitRepeated,
    /// Units of one reference use different cached library symbols. Each unit
    /// draws its own; the netlist takes the component's library facts from
    /// its first unit
    /// (eeschema/netlist_exporters/netlist_exporter_base.cpp:254-303).
    ComponentUnitDefinitionsDiffer,
    /// The project file could not be read; its settings are left out and
    /// KiCad's defaults are used.
    ProjectUnreadable,
    /// KiCad Monkey could not compile the design's connectivity. Every page
    /// is still drawn; nets, terminals and their bindings are left out.
    ConnectivityNotCompiled,
    /// Drawn pins of one symbol that share a number reach one contact with
    /// different source or no-connect evidence. KiCad's netlist keeps one pin
    /// per number (eeschema/netlist_exporters/netlist_exporter_base.cpp:
    /// 402-447); the contact keeps the first pin's evidence. Not yet checked
    /// against KiCad for the no-connect marker.
    PinContactEvidenceDiffers,
    /// Drawn pins of one symbol that share a number have no saved pin UUID to
    /// tell them apart and reach different nets. KiCad gives each a new UUID
    /// on load and keeps them apart (eeschema/sch_symbol.cpp:1288-1311); the
    /// compiled graph has no stable identity for the later pin, so its
    /// terminal keeps the first pin's net. The netlist lists every net.
    PinIdentityRepeated,
    /// A bus label's expansion met an alias again inside its own expansion;
    /// the repeated alias is one scalar bus member. KiCad looks a name up as
    /// an alias only where it is a bus group member and configures each alias
    /// member as a label, so a bare member name is a plain net and aliases
    /// cannot loop (eeschema/sch_connection.cpp:184-205). KiCad Monkey also
    /// expands bare alias members, so its members can differ from KiCad's.
    BusAliasCycle,
}

impl KiCadDiagnosticCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SheetFileMissing => "sheet_file_missing",
            Self::SheetFileUnreadable => "sheet_file_unreadable",
            Self::SheetRecursion => "sheet_recursion",
            Self::UuidRepeated => "uuid_repeated",
            Self::ObjectNotDrawn => "object_not_drawn",
            Self::ComponentUnitRepeated => "component_unit_repeated",
            Self::ComponentUnitDefinitionsDiffer => "component_unit_definitions_differ",
            Self::ProjectUnreadable => "project_unreadable",
            Self::ConnectivityNotCompiled => "connectivity_not_compiled",
            Self::PinContactEvidenceDiffers => "pin_contact_evidence_differs",
            Self::PinIdentityRepeated => "pin_identity_repeated",
            Self::BusAliasCycle => "bus_alias_cycle",
        }
    }

    pub const fn severity(self) -> KiCadDiagnosticSeverity {
        match self {
            Self::SheetFileMissing
            | Self::SheetFileUnreadable
            | Self::ObjectNotDrawn
            | Self::ProjectUnreadable
            | Self::ConnectivityNotCompiled => KiCadDiagnosticSeverity::Error,
            Self::PinContactEvidenceDiffers | Self::PinIdentityRepeated | Self::BusAliasCycle => {
                KiCadDiagnosticSeverity::Warning
            }
            Self::SheetRecursion
            | Self::UuidRepeated
            | Self::ComponentUnitRepeated
            | Self::ComponentUnitDefinitionsDiffer => KiCadDiagnosticSeverity::Info,
        }
    }
}

impl KiCadDiagnosticCode {
    /// Whether the diagnostic is about what a page draws. Connectivity and
    /// component facts stay on the compilation and are not page diagnostics.
    pub const fn concerns_drawing(self) -> bool {
        !matches!(
            self,
            Self::ComponentUnitRepeated
                | Self::ComponentUnitDefinitionsDiffer
                | Self::ConnectivityNotCompiled
                | Self::PinContactEvidenceDiffers
                | Self::PinIdentityRepeated
                | Self::BusAliasCycle
        )
    }
}

impl fmt::Display for KiCadDiagnosticCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One diagnostic about one source object.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct KiCadDiagnostic {
    /// Hierarchy occurrence address of the page it belongs to, when known.
    pub occurrence: Option<String>,
    /// Bundle path of the source file that holds the object.
    pub source_path: String,
    pub code: KiCadDiagnosticCode,
    /// Source form head, for example `sheet`, `symbol` or `wire`.
    pub object_kind: String,
    pub object_uuid: Option<String>,
    pub message: String,
}

impl KiCadDiagnostic {
    pub fn new(
        code: KiCadDiagnosticCode,
        source_path: impl Into<String>,
        object_kind: impl Into<String>,
        object_uuid: Option<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            occurrence: None,
            source_path: source_path.into(),
            code,
            object_kind: object_kind.into(),
            object_uuid: object_uuid.filter(|value| !value.is_empty()),
            message: message.into(),
        }
    }

    #[must_use]
    pub fn on_occurrence(mut self, occurrence: impl Into<String>) -> Self {
        self.occurrence = Some(occurrence.into());
        self
    }

    pub const fn severity(&self) -> KiCadDiagnosticSeverity {
        self.code.severity()
    }
}

/// Stable order shared with Python: occurrence, source path, code, object
/// kind, object UUID, message. Repeats are removed.
pub fn sorted_diagnostics(
    diagnostics: impl IntoIterator<Item = KiCadDiagnostic>,
) -> Vec<KiCadDiagnostic> {
    let mut rows = diagnostics.into_iter().collect::<Vec<_>>();
    rows.sort_by(|left, right| sort_key(left).cmp(&sort_key(right)));
    rows.dedup();
    rows
}

fn sort_key(diagnostic: &KiCadDiagnostic) -> (&str, &str, &str, &str, &str, &str) {
    (
        diagnostic.occurrence.as_deref().unwrap_or(""),
        &diagnostic.source_path,
        diagnostic.code.as_str(),
        &diagnostic.object_kind,
        diagnostic.object_uuid.as_deref().unwrap_or(""),
        &diagnostic.message,
    )
}

/// Placed-symbol pin UUIDs written before this version are ignored by KiCad
/// (eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp:4124-4134).
pub const PIN_UUID_MIN_VERSION: i64 = 20_210_126;

/// One `(uuid ...)` value KiCad would make unique while loading.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepeatedUuid {
    pub offset: usize,
    pub original: String,
    pub replacement: String,
    /// Head of the form that owns the UUID.
    pub owner: String,
}

/// Apply KiCad's load rule for repeated UUIDs to one schematic file.
///
/// KiCad's parser keeps a set of the UUIDs it has read from the file and
/// increments a repeat until it is unused
/// (eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp:118-128;
/// common/kiid.cpp:299-311). Ellipse bodies keep their raw value (:5422), and
/// placed-symbol pin UUIDs in files older than 20210126 are ignored
/// (:4124-4134). Replacements keep the textual width, so byte offsets into the
/// text stay valid. Returns `None` when nothing repeats.
pub fn effective_uuid_text(text: &str) -> Option<(String, Vec<RepeatedUuid>)> {
    let mut scanner = UuidScanner::default();
    let mut repeats = Vec::new();
    for token in tokens(text) {
        if let Some(repeat) = scanner.feed(token) {
            repeats.push(repeat);
        }
    }
    if repeats.is_empty() {
        return None;
    }
    let mut output = String::with_capacity(text.len());
    let mut cursor = 0;
    for repeat in &repeats {
        output.push_str(&text[cursor..repeat.offset]);
        output.push_str(&repeat.replacement);
        cursor = repeat.offset + repeat.original.len();
    }
    output.push_str(&text[cursor..]);
    Some((output, repeats))
}

#[derive(Clone, Copy)]
struct Token<'a> {
    text: &'a str,
    offset: usize,
}

fn tokens(text: &str) -> impl Iterator<Item = Token<'_>> {
    let bytes = text.as_bytes();
    let mut index = 0;
    std::iter::from_fn(move || {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() {
            return None;
        }
        let start = index;
        index = match bytes[index] {
            b'(' | b')' => index + 1,
            b'"' => quoted_end(bytes, index),
            _ => atom_end(bytes, index),
        };
        Some(Token {
            text: text.get(start..index).unwrap_or(""),
            offset: start,
        })
    })
}

/// Byte after the closing quote of the string starting at `start`.
fn quoted_end(bytes: &[u8], start: usize) -> usize {
    let mut index = start + 1;
    while index < bytes.len() && bytes[index] != b'"' {
        index += if bytes[index] == b'\\' { 2 } else { 1 };
    }
    (index + 1).min(bytes.len())
}

/// Byte after the bare atom starting at `start`.
fn atom_end(bytes: &[u8], start: usize) -> usize {
    let mut index = start;
    while index < bytes.len()
        && !bytes[index].is_ascii_whitespace()
        && !matches!(bytes[index], b'(' | b')' | b'"')
    {
        index += 1;
    }
    index
}

#[derive(Default)]
struct UuidScanner {
    heads: Vec<String>,
    expect_head: bool,
    version: Option<i64>,
    pending_version: bool,
    pending_uuid: Option<String>,
    used: std::collections::HashSet<String>,
}

impl UuidScanner {
    fn feed(&mut self, token: Token<'_>) -> Option<RepeatedUuid> {
        match token.text {
            "(" => {
                self.expect_head = true;
                return None;
            }
            ")" => {
                self.heads.pop();
                self.expect_head = false;
                self.pending_version = false;
                self.pending_uuid = None;
                return None;
            }
            _ => {}
        }
        if self.expect_head {
            self.expect_head = false;
            self.heads.push(token.text.to_owned());
            self.pending_version = token.text == "version" && self.heads.len() == 2;
            self.pending_uuid = (token.text == "uuid").then(|| self.uuid_owner());
            return None;
        }
        if self.pending_version {
            self.pending_version = false;
            self.version = token.text.parse().ok();
            return None;
        }
        let owner = self.pending_uuid.take()?;
        if owner.is_empty() {
            return None;
        }
        let quoted = token.text.starts_with('"');
        let value = if quoted {
            token.text.get(1..token.text.len().saturating_sub(1))?
        } else {
            token.text
        };
        let offset = token.offset + usize::from(quoted);
        let mut replacement = value.to_owned();
        let mut key = uuid_key(&replacement);
        while self.used.contains(&key) {
            let next = increment_uuid_text(&replacement);
            if next == replacement {
                break;
            }
            replacement = next;
            key = uuid_key(&replacement);
        }
        self.used.insert(key);
        (replacement != value).then(|| RepeatedUuid {
            offset,
            original: value.to_owned(),
            replacement,
            owner,
        })
    }

    /// Head of the form owning a `(uuid ...)`, or empty when KiCad does not
    /// enter it in its set of read UUIDs.
    fn uuid_owner(&self) -> String {
        let depth = self.heads.len();
        let parent = depth
            .checked_sub(2)
            .map_or("", |index| self.heads[index].as_str());
        let grandparent = depth
            .checked_sub(3)
            .map_or("", |index| self.heads[index].as_str());
        let old_pin = parent == "pin"
            && grandparent == "symbol"
            && depth == 4
            && self.version.unwrap_or(0) < PIN_UUID_MIN_VERSION;
        if old_pin || matches!(parent, "ellipse" | "ellipse_arc") {
            String::new()
        } else {
            parent.to_owned()
        }
    }
}

fn uuid_key(value: &str) -> String {
    let text = value.to_ascii_lowercase();
    if text.len() == 8 && text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        format!("00000000-0000-0000-0000-0000{text}")
    } else {
        text
    }
}

/// The `(uuid ...)` value directly inside one form's text, if any.
pub(crate) fn direct_uuid(form: &str) -> Option<String> {
    let mut depth = 0_usize;
    let mut expect_head = false;
    let mut in_uuid = false;
    for token in tokens(form) {
        match token.text {
            "(" => {
                depth += 1;
                expect_head = true;
            }
            ")" => {
                depth = depth.saturating_sub(1);
                in_uuid = false;
            }
            text if expect_head => {
                expect_head = false;
                in_uuid = depth == 2 && text == "uuid";
            }
            text if in_uuid => {
                return Some(text.trim_matches('"').to_owned());
            }
            _ => {}
        }
    }
    None
}

/// Increment a hexadecimal UUID by one, keeping its textual width and dashes,
/// as KiCad's `KIID::Increment` adds one to the 128-bit value
/// (common/kiid.cpp:299-311). A value that is not hexadecimal is returned
/// unchanged.
pub fn increment_uuid_text(value: &str) -> String {
    let digits = value
        .bytes()
        .filter(|byte| *byte != b'-')
        .collect::<Vec<_>>();
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_hexdigit) {
        return value.to_owned();
    }
    let mut nibbles = digits
        .iter()
        .map(|byte| char::from(*byte).to_digit(16).unwrap_or(0))
        .collect::<Vec<_>>();
    for nibble in nibbles.iter_mut().rev() {
        *nibble = (*nibble + 1) % 16;
        if *nibble != 0 {
            break;
        }
    }
    let mut next = nibbles.into_iter();
    value
        .chars()
        .map(|character| {
            if character == '-' {
                '-'
            } else {
                next.next()
                    .and_then(|nibble| char::from_digit(nibble, 16))
                    .unwrap_or('0')
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn increments_with_carry_like_kiid() {
        assert_eq!(
            increment_uuid_text("7cd130fb-b637-4ed5-853c-146668691e1f"),
            "7cd130fb-b637-4ed5-853c-146668691e20"
        );
        assert_eq!(
            increment_uuid_text("ffffffff-ffff-ffff-ffff-ffffffffffff"),
            "00000000-0000-0000-0000-000000000000"
        );
    }

    #[test]
    fn repeats_follow_file_order_and_skip_old_pins_and_ellipses() {
        let text = "(kicad_sch (version 20200512) (uuid \"a\")\n\
            (wire (uuid 7cd130fb-b637-4ed5-853c-146668691e13))\n\
            (wire (uuid 7cd130fb-b637-4ed5-853c-146668691e13))\n\
            (symbol (uuid 7cd130fb-b637-4ed5-853c-146668691e14) (pin \"1\" (uuid 7cd130fb-b637-4ed5-853c-146668691e14)))\n\
            (ellipse (uuid 7cd130fb-b637-4ed5-853c-146668691e13)))";
        let (output, repeats) = effective_uuid_text(text).unwrap();
        assert_eq!(repeats.len(), 2);
        assert_eq!(
            repeats[0].replacement,
            "7cd130fb-b637-4ed5-853c-146668691e14"
        );
        assert_eq!(repeats[1].original, "7cd130fb-b637-4ed5-853c-146668691e14");
        assert_eq!(
            repeats[1].replacement,
            "7cd130fb-b637-4ed5-853c-146668691e15"
        );
        assert_eq!(output.len(), text.len());
        assert!(effective_uuid_text("(kicad_sch (uuid a) (wire (uuid b)))").is_none());
    }
}

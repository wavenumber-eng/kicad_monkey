//! Checked, additive KiCad10.0.5 pin/power reads and local contact permission.
//! No model identity, net naming, wire splitting, source repair or legacy
//! connectivity behavior is supplied by this surface.
use crate::sexpr::{ErrorKind, Sexp, parse};
use crate::sexpr_projection::{FormSpan, Selector, scan_form_spans};
use crate::{
    SchematicConnectionSourceView, SchematicDocument, SchematicLibrarySource,
    SchematicNativeLoadedPoint, SchematicPoint, SchematicSourceForm, SchematicSymbolSourceView,
    SourceBundleError, SourceBundleErrorKind, native_loaded_library_pin_point,
};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

mod jumper_groups;
pub use jumper_groups::{
    SchematicJumperGroupRecord, SchematicJumperPin, SchematicJumperPinSelector,
    SchematicLibraryJumperGroups, SchematicNativeJumperGroup,
};

#[derive(Clone, Copy, Debug)]
pub struct SchematicPowerSourceLimits {
    pub max_source_bytes: usize,
    pub max_scan_bytes: usize,
    pub max_pin_rows: usize,
    pub max_inheritance_depth: usize,
    pub max_contacts: usize,
}
impl Default for SchematicPowerSourceLimits {
    fn default() -> Self {
        Self {
            max_source_bytes: 32 * 1024 * 1024,
            max_scan_bytes: 64 * 1024 * 1024,
            max_pin_rows: 100_000,
            max_inheritance_depth: 128,
            max_contacts: 1_000_000,
        }
    }
}

/// Explicit source selection, obtained by the caller's existing effective
/// occurrence resolver. This operation neither chooses an occurrence nor
/// substitutes raw placement units for a resolved legacy override.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SchematicPowerPinSelection {
    pub unit: i64,
    pub body_style: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicNativePowerKind {
    Ordinary,
    Global,
    Local,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicNativePinElectricalType {
    Input,
    Output,
    Bidirectional,
    TriState,
    Passive,
    Unspecified,
    PowerInput,
    PowerOutput,
    OpenCollector,
    OpenEmitter,
    Free,
    NoConnect,
}
impl SchematicNativePinElectricalType {
    pub fn propagates(self) -> bool {
        self != Self::NoConnect
    }
}

/// Naming authority, not an evaluated net name. Effective SymbolValue must
/// come from the same selected source occurrence; library names are separately
/// normalized under the pinned native pin-name rules.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SchematicPowerNameSource {
    None,
    SymbolValue,
    LibraryPinName(String),
}

/// Original kind-relative source selectors. Neither UUID nor pin number is a
/// unique selector; duplicate/missing authored identities do not merge rows.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SchematicNativePinSelector {
    pub placement_ordinal: usize,
    pub library_ordinal: usize,
    pub drawing_ordinal: usize,
    pub pin_ordinal: usize,
}

#[derive(Clone, Debug)]
pub struct SchematicNativePowerPinFacts {
    pub parent_power: SchematicNativePowerKind,
    pub electrical_type: SchematicNativePinElectricalType,
    pub hidden: bool,
    pub base_name: String,
    pub power_kind: SchematicNativePowerKind,
    pub name_source: SchematicPowerNameSource,
    pub position: SchematicNativeLoadedPoint,
}

/// Issued only by a checked source view. Immutable private facts prevent a
/// caller from fabricating electrical permission by editing a public carrier.
#[derive(Clone, Debug)]
pub struct SchematicNativePowerPin<'a> {
    source: &'a str,
    selector: SchematicNativePinSelector,
    selection: SchematicPowerPinSelection,
    facts: SchematicNativePowerPinFacts,
}
impl SchematicNativePowerPin<'_> {
    pub(crate) fn selection(&self) -> SchematicPowerPinSelection {
        self.selection
    }
    pub(crate) fn belongs_to_source(&self, source: &str) -> bool {
        self.source.len() == source.len() && std::ptr::eq(self.source.as_ptr(), source.as_ptr())
    }
    pub fn selector(&self) -> SchematicNativePinSelector {
        self.selector
    }
    pub fn facts(&self) -> &SchematicNativePowerPinFacts {
        &self.facts
    }
}

#[derive(Clone, Debug)]
pub struct SchematicNativePowerPinRecord<'a> {
    pub selector: SchematicNativePinSelector,
    pub source_range: Range<usize>,
    pub uuid: Result<Option<String>, SourceBundleError>,
    pub number: Result<Option<String>, SourceBundleError>,
    pub pin: Result<SchematicNativePowerPin<'a>, SourceBundleError>,
}

#[derive(Clone, Debug)]
pub struct SchematicPowerParent<'a> {
    pub source: SchematicSourceForm<'a>,
    pub selected_library: String,
    pub root_library: String,
    pub parent_power: SchematicNativePowerKind,
}

/// Checked native selection inventory. Counts are private so callers cannot
/// substitute a fabricated inventory for the original source request.
#[derive(Clone, Debug)]
pub struct SchematicPowerSelectionInventory<'a> {
    pub source: SchematicSourceForm<'a>,
    unit_count: i64,
    body_style_count: i64,
}
impl SchematicPowerSelectionInventory<'_> {
    pub fn admits(&self, selection: SchematicPowerPinSelection) -> bool {
        selection.unit > 0
            && selection.unit <= self.unit_count
            && selection.body_style > 0
            && selection.body_style <= self.body_style_count
    }
}

#[derive(Clone, Debug)]
pub struct SchematicPowerPlacement<'a> {
    pub source: SchematicSourceForm<'a>,
    pub selected_library: String,
    pub root_library: String,
    pub parent_power: SchematicNativePowerKind,
    pub pins: Vec<SchematicNativePowerPinRecord<'a>>,
}

#[derive(Clone, Debug)]
pub struct SchematicNativePinContextIssue {
    pub placement_ordinal: usize,
    pub pin: Option<SchematicNativePinSelector>,
    pub error: SourceBundleError,
}

/// Native context includes nonpropagating selected pins as well as electrical
/// targets. Completeness belongs to Source, not a consumer-provided boolean.
#[derive(Clone, Debug)]
pub struct SchematicNativePinContext<'a> {
    source: &'a str,
    complete: bool,
    pins: Vec<SchematicNativePowerPin<'a>>,
    issues: Vec<SchematicNativePinContextIssue>,
}
impl<'a> SchematicNativePinContext<'a> {
    pub(crate) fn without_selections(
        source: &'a str,
        path: &str,
        placement_count: usize,
    ) -> Result<Self, SourceBundleError> {
        let mut issues = Vec::new();
        issues.try_reserve_exact(placement_count).map_err(|_| {
            failure(
                path,
                SourceBundleErrorKind::ResourceLimit,
                "unselected native pin context issue allocation failed",
            )
        })?;
        for placement_ordinal in 0..placement_count {
            issues.push(SchematicNativePinContextIssue { placement_ordinal, pin: None,
                error: content(path, "native pin context has no qualified effective selection for this original placement") });
        }
        Ok(Self {
            source,
            complete: placement_count == 0,
            pins: Vec::new(),
            issues,
        })
    }
    pub fn is_complete(&self) -> bool {
        self.complete
    }
    pub fn pins(&self) -> &[SchematicNativePowerPin<'a>] {
        &self.pins
    }
    pub fn issues(&self) -> &[SchematicNativePinContextIssue] {
        &self.issues
    }
    pub(crate) fn belongs_to_source(&self, source: &str) -> bool {
        self.source.len() == source.len() && std::ptr::eq(self.source.as_ptr(), source.as_ptr())
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum SchematicNativePinContactTarget {
    WireEndpoint { wire_ordinal: usize, vertex: u8 },
    Junction { junction_ordinal: usize },
    Pin(SchematicNativePinSelector),
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SchematicNativePinContact {
    pub pin: SchematicNativePinSelector,
    pub target: SchematicNativePinContactTarget,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicPowerContactIssueKind {
    Wire,
    Junction,
}
#[derive(Clone, Debug)]
pub struct SchematicPowerContactIssue {
    pub kind: SchematicPowerContactIssueKind,
    pub ordinal: usize,
    pub source_range: Range<usize>,
    pub error: SourceBundleError,
}
#[derive(Clone, Debug, Default)]
pub struct SchematicNativePinContacts {
    pub contacts: Vec<SchematicNativePinContact>,
    pub issues: Vec<SchematicPowerContactIssue>,
}

#[derive(Debug)]
pub struct SchematicPowerSourceView<'a> {
    source: &'a str,
    path: &'a str,
    symbols: SchematicSymbolSourceView<'a>,
    connections: SchematicConnectionSourceView<'a>,
    limits: SchematicPowerSourceLimits,
    file_version: Option<u32>,
}

struct ResolvedPowerRoot<'view, 'source> {
    placed: SchematicSourceForm<'source>,
    root: SchematicLibrarySource<'view>,
    selected_library: String,
    parent_power: SchematicNativePowerKind,
}
impl SchematicDocument {
    pub fn power_sources(
        &self,
        limits: SchematicPowerSourceLimits,
    ) -> Result<SchematicPowerSourceView<'_>, SourceBundleError> {
        if self.source().len() > limits.max_source_bytes {
            return Err(failure(
                self.source_path(),
                SourceBundleErrorKind::ResourceLimit,
                "power source byte budget exceeded",
            ));
        }
        let mut budget = Budget::new(limits, self.source_path());
        row_preflight(self.source(), RowSelection::Views, &mut budget)?;
        let root = direct(self.source(), &["version"], &mut budget)?;
        let file_version = match root.as_slice() {
            [] => None,
            [version] => {
                let form = parse_form(&self.source()[version.range.clone()], &mut budget)?;
                match list(&form) {
                    [_, Sexp::Integer(value)] => Some(
                        u32::try_from(*value)
                            .map_err(|_| content(self.source_path(), "file version exceeds u32"))?,
                    ),
                    _ => {
                        return Err(content(
                            self.source_path(),
                            "file version requires one native integer",
                        ));
                    }
                }
            }
            _ => return Err(content(self.source_path(), "ambiguous file version")),
        };
        // Both existing borrowed views scan the source once. Charge those
        // passes before their span vectors can allocate.
        budget.scan(self.source().len())?;
        budget.scan(self.source().len())?;
        Ok(SchematicPowerSourceView {
            source: self.source(),
            path: self.source_path(),
            symbols: self.symbol_sources()?,
            connections: self.connection_sources()?,
            limits,
            file_version,
        })
    }
}

impl<'a> SchematicPowerSourceView<'a> {
    /// Classify only the selected definition's checked root flag. This read
    /// does not select a unit/style, qualify artwork or issue electrical pins.
    pub fn parent_power(
        &self,
        ordinal: usize,
    ) -> Result<Option<SchematicPowerParent<'a>>, SourceBundleError> {
        let mut budget = Budget::new(self.limits, self.path);
        Ok(self
            .resolve_root(ordinal, &mut budget)?
            .map(|resolved| SchematicPowerParent {
                source: resolved.placed,
                selected_library: resolved.selected_library,
                root_library: resolved.root.name.to_owned(),
                parent_power: resolved.parent_power,
            }))
    }

    /// Qualify an authored effective unit/style before requesting active pins.
    /// This issues no pin, pose, artwork or contact authority.
    pub fn selection_inventory(
        &self,
        ordinal: usize,
    ) -> Result<Option<SchematicPowerSelectionInventory<'a>>, SourceBundleError> {
        let mut budget = Budget::new(self.limits, self.path);
        self.selection_inventory_with_budget(ordinal, &mut budget)
    }

    fn selection_inventory_with_budget(
        &self,
        ordinal: usize,
        budget: &mut Budget<'_>,
    ) -> Result<Option<SchematicPowerSelectionInventory<'a>>, SourceBundleError> {
        let Some(resolved) = self.resolve_root(ordinal, budget)? else {
            return Ok(None);
        };
        let root = resolved.root;
        let drawings = direct(root.form.source, &["symbol", "body_styles"], budget)?;
        let mut unit_count = 1;
        let mut style_count = body_style_count(root.form.source, &drawings, budget)?;
        for drawing in drawings
            .iter()
            .filter(|span| span.head.as_deref() == Some("symbol"))
        {
            let (unit, style) = self.drawing_header(&root, drawing, budget)?;
            unit_count = unit_count.max(unit);
            style_count = style_count.max(style);
        }
        Ok(Some(SchematicPowerSelectionInventory {
            source: resolved.placed,
            unit_count,
            body_style_count: style_count,
        }))
    }

    fn drawing_header(
        &self,
        root: &SchematicLibrarySource<'_>,
        drawing: &FormSpan,
        budget: &mut Budget<'_>,
    ) -> Result<(i64, i64), SourceBundleError> {
        let name = parse_header(&root.form.source[drawing.range.clone()], budget)?;
        drawing_selection(&name, root.name, self.path)
    }

    /// Read the selected root's active original pin rows. A malformed pin stays
    /// local to its record; an unqualified parent selection refuses this call.
    pub fn placement_pins(
        &self,
        ordinal: usize,
        selection: SchematicPowerPinSelection,
    ) -> Result<Option<SchematicPowerPlacement<'a>>, SourceBundleError> {
        let mut budget = Budget::new(self.limits, self.path);
        self.placement_pins_with_budget(ordinal, selection, &mut budget)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "power-pin placement reader resolves symbol geometry, transforms, and budget checks together"
    )]
    fn placement_pins_with_budget(
        &self,
        ordinal: usize,
        selection: SchematicPowerPinSelection,
        budget: &mut Budget<'_>,
    ) -> Result<Option<SchematicPowerPlacement<'a>>, SourceBundleError> {
        if selection.unit <= 0 || selection.body_style <= 0 {
            return Err(failure(
                self.path,
                SourceBundleErrorKind::Contract,
                "power pin selection requires positive unit/body style",
            ));
        }
        let Some(ResolvedPowerRoot {
            placed,
            root: current,
            selected_library,
            parent_power,
        }) = self.resolve_root(ordinal, budget)?
        else {
            return Ok(None);
        };
        let pose = self.symbols.native_loaded_pose(ordinal).and_then(|pose| {
            pose.ok_or_else(|| {
                failure(
                    self.path,
                    SourceBundleErrorKind::Contract,
                    "enumerated placement disappeared",
                )
            })
        });
        let placed_rows = placed_selections(&placed, budget)?;
        let drawings = direct(current.form.source, &["symbol", "body_styles"], budget)?;
        let mut rows = Vec::new();
        let mut active = Vec::new();
        let mut counts = BTreeMap::<String, usize>::new();
        let mut unknown_library_number = false;
        let mut checked_rows = 0;
        let mut max_unit = 1;
        let mut max_style = body_style_count(current.form.source, &drawings, budget)?;
        for (drawing_ordinal, drawing) in drawings
            .into_iter()
            .filter(|span| span.head.as_deref() == Some("symbol"))
            .enumerate()
        {
            let source = &current.form.source[drawing.range.clone()];
            let (unit, style) = self.drawing_header(&current, &drawing, budget)?;
            max_unit = max_unit.max(unit);
            max_style = max_style.max(style);
            if !(style == 0 || style == selection.body_style) {
                continue;
            }
            for (pin_ordinal, pin) in direct(source, &["pin"], budget)?.into_iter().enumerate() {
                if checked_rows >= self.limits.max_pin_rows {
                    return Err(budget.limit("power pin row budget exceeded"));
                }
                checked_rows += 1;
                let start = current.form.source_range.start + drawing.range.start + pin.range.start;
                let source_range = start..start + pin.range.len();
                let form = parse_form(&source[pin.range], budget)?;
                let selector = SchematicNativePinSelector {
                    placement_ordinal: ordinal,
                    library_ordinal: current.form.ordinal,
                    drawing_ordinal,
                    pin_ordinal,
                };
                let uuid = child_scalar(&form, "uuid", self.path);
                let number = child_scalar_prefix(&form, "number", self.path);
                let matching_number = number.as_ref().map_err(Clone::clone).and_then(|number| {
                    number
                        .as_deref()
                        .map(|number| native_pin_text(number, self.file_version, self.path))
                        .transpose()
                });
                if let Ok(Some(number)) = &matching_number {
                    *counts.entry(number.clone()).or_default() += 1;
                } else {
                    unknown_library_number = true;
                }
                if !(unit == 0 || unit == selection.unit) {
                    continue;
                }
                active.push((selector, source_range, form, uuid, number, matching_number));
            }
        }
        if selection.unit > max_unit || selection.body_style > max_style {
            return Err(failure(
                self.path,
                SourceBundleErrorKind::Contract,
                "selected unit/body style is outside this root definition",
            ));
        }
        for (selector, source_range, form, uuid, number, matching_number) in active {
            let pin: Result<SchematicNativePowerPin<'a>, SourceBundleError> = (|| {
                let number = matching_number
                    .as_ref()
                    .map_err(Clone::clone)?
                    .as_deref()
                    .ok_or_else(|| content(self.path, "library pin number is missing"))?;
                let alternate = placed_rows.selection(number, counts[number], self.path)?;
                if alternate.is_some() && unknown_library_number {
                    return Err(content(
                        self.path,
                        "unqualified library pin number prevents unambiguous native alternate selection",
                    ));
                }
                let facts =
                    pin_facts(&form, alternate, parent_power, self.file_version, self.path)?;
                let position = pose
                    .as_ref()
                    .map_err(Clone::clone)?
                    .place_library_pin(native_loaded_library_pin_point(&form)?)?;
                Ok(SchematicNativePowerPin {
                    source: self.source,
                    selector,
                    selection,
                    facts: SchematicNativePowerPinFacts { position, ..facts },
                })
            })();
            if let Err(error) = &pin
                && error.kind != SourceBundleErrorKind::Schematic
            {
                return Err(error.clone());
            }
            rows.push(SchematicNativePowerPinRecord {
                selector,
                source_range,
                uuid,
                number,
                pin,
            });
        }
        Ok(Some(SchematicPowerPlacement {
            source: placed,
            selected_library,
            root_library: current.name.to_owned(),
            parent_power,
            pins: rows,
        }))
    }

    /// Explicit source-read selections, independently qualified against the
    /// existing inventory, not a new occurrence resolver. Consumers must prove
    /// these equal their existing effective occurrence selections. Unrequested
    /// placements and malformed native pins make context incomplete; they are
    /// never silently treated as nonexistent veto points.
    #[allow(
        clippy::too_many_lines,
        reason = "native pin context collects all placement pins and malformed diagnostics in one pass"
    )]
    pub fn native_pin_context(
        &self,
        selections: &[(usize, SchematicPowerPinSelection)],
    ) -> Result<SchematicNativePinContext<'a>, SourceBundleError> {
        let mut budget = Budget::new(self.limits, self.path);
        if selections.len() > self.limits.max_pin_rows
            || self.symbols.placed_count() > self.limits.max_pin_rows
        {
            return Err(budget.limit("native pin context row budget exceeded"));
        }
        let mut requested = BTreeMap::new();
        for &(ordinal, selection) in selections {
            if selection.unit <= 0 || selection.body_style <= 0 {
                return Err(failure(
                    self.path,
                    SourceBundleErrorKind::Contract,
                    "native pin context selection requires positive unit/body style",
                ));
            }
            if ordinal >= self.symbols.placed_count()
                || requested.insert(ordinal, selection).is_some()
            {
                return Err(failure(
                    self.path,
                    SourceBundleErrorKind::Contract,
                    "foreign or repeated native pin context placement selector",
                ));
            }
        }
        let mut result = SchematicNativePinContext {
            source: self.source,
            complete: true,
            pins: Vec::new(),
            issues: Vec::new(),
        };
        for ordinal in 0..self.symbols.placed_count() {
            let Some(&selection) = requested.get(&ordinal) else {
                if result.pins.len().saturating_add(result.issues.len()) >= self.limits.max_pin_rows
                {
                    return Err(budget.limit("native pin context aggregate pin budget exceeded"));
                }
                result.complete = false;
                result.issues.push(SchematicNativePinContextIssue {
                    placement_ordinal: ordinal, pin: None,
                    error: content(self.path, "native pin context has no qualified effective selection for this original placement"),
                });
                continue;
            };
            let read = (|| {
                let inventory = self
                    .selection_inventory_with_budget(ordinal, &mut budget)?
                    .expect("checked original placement");
                if !inventory.admits(selection) {
                    return Err(failure(
                        self.path,
                        SourceBundleErrorKind::Contract,
                        "native pin context selection is outside the checked source inventory",
                    ));
                }
                self.placement_pins_with_budget(ordinal, selection, &mut budget)
            })();
            let read = match read {
                Ok(Some(read)) => read,
                Ok(None) => unreachable!("checked original placement"),
                Err(error) if error.kind == SourceBundleErrorKind::Schematic => {
                    if result.pins.len().saturating_add(result.issues.len())
                        >= self.limits.max_pin_rows
                    {
                        return Err(
                            budget.limit("native pin context aggregate pin budget exceeded")
                        );
                    }
                    result.complete = false;
                    result.issues.push(SchematicNativePinContextIssue {
                        placement_ordinal: ordinal,
                        pin: None,
                        error,
                    });
                    continue;
                }
                Err(error) => return Err(error),
            };
            if result
                .pins
                .len()
                .saturating_add(result.issues.len())
                .saturating_add(read.pins.len())
                > self.limits.max_pin_rows
            {
                return Err(budget.limit("native pin context aggregate pin budget exceeded"));
            }
            for row in read.pins {
                match row.pin {
                    Ok(pin) => result.pins.push(pin),
                    Err(error) if error.kind == SourceBundleErrorKind::Schematic => {
                        result.complete = false;
                        result.issues.push(SchematicNativePinContextIssue {
                            placement_ordinal: ordinal,
                            pin: Some(row.selector),
                            error,
                        });
                    }
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(result)
    }

    fn resolve_root(
        &self,
        ordinal: usize,
        budget: &mut Budget<'_>,
    ) -> Result<Option<ResolvedPowerRoot<'_, 'a>>, SourceBundleError> {
        let Some(placed) = self.symbols.placed_symbol_source(ordinal) else {
            return Ok(None);
        };
        row_preflight(placed.source, RowSelection::AllForms, budget)?;
        // Preserve the checked placement-reader budget before invoking its
        // eager existing embedded-definition selector.
        budget.scans(placed.source.len(), 8)?;
        let mut current = self
            .symbols
            .selected_library_symbol_source(ordinal)?
            .ok_or_else(|| {
                content(
                    self.path,
                    "selected embedded power/pin definition is missing",
                )
            })?;
        let selected_library = current.name.to_owned();
        let mut visited = BTreeSet::new();
        let mut declarations = Vec::new();
        loop {
            if !visited.insert(current.form.ordinal) {
                return Err(content(self.path, "power definition inheritance cycle"));
            }
            if visited.len() > self.limits.max_inheritance_depth {
                return Err(budget.limit("power inheritance depth budget exceeded"));
            }
            let header = direct(current.form.source, &["power", "extends"], budget)?;
            declarations.push(power_kind(current.form.source, &header, budget)?);
            let parent = one_span(&header, "extends", self.path)?
                .map(|span| parse_form(&current.form.source[span.range.clone()], budget))
                .transpose()?
                .map(|form| scalar(&form, "extends", self.path))
                .transpose()?
                .flatten();
            let Some(parent) = parent else { break };
            current = self
                .symbols
                .library_symbol_source_for_key(&parent)
                .ok_or_else(|| content(self.path, "power definition parent is missing"))?;
        }
        let parent_power = declarations
            .last()
            .copied()
            .flatten()
            .unwrap_or(SchematicNativePowerKind::Ordinary);
        if declarations
            .iter()
            .flatten()
            .any(|kind| *kind != parent_power)
        {
            return Err(content(
                self.path,
                "contradictory derived power flags are outside the checked root-power profile",
            ));
        }
        Ok(Some(ResolvedPowerRoot {
            placed,
            root: current,
            selected_library,
            parent_power,
        }))
    }

    /// Exact pinned-native incidence for a caller's retained original subset.
    /// No pin-on-wire-interior or crossing inference is performed. Explicit
    /// junction targets name the nodes already realized by a connection stage.
    #[allow(
        clippy::cognitive_complexity,
        clippy::too_many_lines,
        reason = "power-pin contact resolution checks pins, wires, and junctions explicitly"
    )]
    pub fn contacts(
        &self,
        pins: &[&SchematicNativePowerPin<'a>],
        wire_ordinals: &[usize],
        junction_ordinals: &[usize],
    ) -> Result<SchematicNativePinContacts, SourceBundleError> {
        let mut budget = Budget::new(self.limits, self.path);
        if pins.len() > self.limits.max_pin_rows
            || wire_ordinals.len().saturating_add(junction_ordinals.len())
                > self.limits.max_pin_rows
        {
            return Err(budget.limit("power contact row budget exceeded"));
        }
        let mut seen = BTreeSet::new();
        let mut selections = BTreeMap::new();
        let mut by_point = BTreeMap::<SchematicPoint, Vec<SchematicNativePinSelector>>::new();
        for pin in pins {
            if pin.source.len() != self.source.len()
                || !std::ptr::eq(pin.source.as_ptr(), self.source.as_ptr())
                || !seen.insert(pin.selector)
            {
                return Err(failure(
                    self.path,
                    SourceBundleErrorKind::Contract,
                    "foreign or repeated power pin handle",
                ));
            }
            if selections
                .insert(pin.selector.placement_ordinal, pin.selection)
                .is_some_and(|old| old != pin.selection)
            {
                return Err(failure(
                    self.path,
                    SourceBundleErrorKind::Contract,
                    "mixed effective selections for one original placement",
                ));
            }
            if pin.facts.electrical_type.propagates() {
                by_point
                    .entry(pin.facts.position.at)
                    .or_default()
                    .push(pin.selector);
            }
        }
        validate_ordinals(wire_ordinals, self.connections.wire_count(), self.path)?;
        validate_ordinals(
            junction_ordinals,
            self.connections.junction_count(),
            self.path,
        )?;
        for &ordinal in wire_ordinals {
            let form = self
                .connections
                .wire_source_form(ordinal)
                .expect("checked wire");
            row_preflight(form.source, RowSelection::AllForms, &mut budget)?;
            budget.scans(form.source.len(), 32)?;
        }
        for &ordinal in junction_ordinals {
            let form = self
                .connections
                .junction_source_form(ordinal)
                .expect("checked junction");
            row_preflight(form.source, RowSelection::AllForms, &mut budget)?;
            budget.scans(form.source.len(), 32)?;
        }
        let mut result = SchematicNativePinContacts::default();
        let mut emit = |pin, target| -> Result<(), SourceBundleError> {
            if result.contacts.len() >= self.limits.max_contacts {
                return Err(budget.limit("power contact output budget exceeded"));
            }
            result
                .contacts
                .push(SchematicNativePinContact { pin, target });
            Ok(())
        };
        for group in by_point.values_mut() {
            group.sort_unstable();
            for (i, &pin) in group.iter().enumerate() {
                for &other in group.iter().skip(i + 1) {
                    emit(pin, SchematicNativePinContactTarget::Pin(other))?;
                }
            }
        }
        for &ordinal in wire_ordinals {
            let row = self
                .connections
                .native_loaded_wire(ordinal)
                .expect("checked original wire selector");
            match row.points {
                Ok([a, b]) if a.at != b.at => {
                    for (vertex, at) in [(0, a.at), (1, b.at)] {
                        for &pin in by_point.get(&at).into_iter().flatten() {
                            emit(
                                pin,
                                SchematicNativePinContactTarget::WireEndpoint {
                                    wire_ordinal: ordinal,
                                    vertex,
                                },
                            )?;
                        }
                    }
                }
                points => {
                    let error = points.err().unwrap_or_else(|| {
                        content(
                            self.path,
                            "native zero-length wire has no retained contact target",
                        )
                    });
                    if error.kind != SourceBundleErrorKind::Schematic {
                        return Err(error);
                    }
                    result.issues.push(SchematicPowerContactIssue {
                        kind: SchematicPowerContactIssueKind::Wire,
                        ordinal,
                        source_range: row.source.form.source_range,
                        error,
                    });
                }
            }
        }
        for &ordinal in junction_ordinals {
            let row = self
                .connections
                .native_loaded_junction(ordinal)
                .expect("checked original junction selector");
            match row.at {
                Ok(point) => {
                    for &pin in by_point.get(&point.at).into_iter().flatten() {
                        emit(
                            pin,
                            SchematicNativePinContactTarget::Junction {
                                junction_ordinal: ordinal,
                            },
                        )?;
                    }
                }
                Err(error) => {
                    if error.kind != SourceBundleErrorKind::Schematic {
                        return Err(error);
                    }
                    result.issues.push(SchematicPowerContactIssue {
                        kind: SchematicPowerContactIssueKind::Junction,
                        ordinal,
                        source_range: row.source.form.source_range,
                        error,
                    });
                }
            }
        }
        result.contacts.sort_unstable();
        result.issues.sort_by_key(|issue| {
            (
                match issue.kind {
                    SchematicPowerContactIssueKind::Wire => 0,
                    SchematicPowerContactIssueKind::Junction => 1,
                },
                issue.ordinal,
            )
        });
        Ok(result)
    }
}

struct Budget<'a> {
    limits: SchematicPowerSourceLimits,
    path: &'a str,
    scanned: usize,
}
impl<'a> Budget<'a> {
    fn new(limits: SchematicPowerSourceLimits, path: &'a str) -> Self {
        Self {
            limits,
            path,
            scanned: 0,
        }
    }
    fn limit(&self, reason: &str) -> SourceBundleError {
        failure(self.path, SourceBundleErrorKind::ResourceLimit, reason)
    }
    fn scan(&mut self, bytes: usize) -> Result<(), SourceBundleError> {
        self.scanned = self
            .scanned
            .checked_add(bytes)
            .ok_or_else(|| self.limit("power scan byte count overflow"))?;
        if self.scanned > self.limits.max_scan_bytes {
            return Err(self.limit("power scan byte budget exceeded"));
        }
        Ok(())
    }
    fn scans(&mut self, bytes: usize, passes: usize) -> Result<(), SourceBundleError> {
        self.scan(
            bytes
                .checked_mul(passes)
                .ok_or_else(|| self.limit("power scan byte count overflow"))?,
        )
    }
}
fn failure(path: &str, kind: SourceBundleErrorKind, reason: impl ToString) -> SourceBundleError {
    SourceBundleError::new(kind, Some(path), reason.to_string())
}
fn content(path: &str, reason: impl ToString) -> SourceBundleError {
    failure(path, SourceBundleErrorKind::Schematic, reason)
}
fn parse_form(source: &str, budget: &mut Budget<'_>) -> Result<Sexp, SourceBundleError> {
    row_preflight(source, RowSelection::AllForms, budget)?;
    budget.scan(source.len())?;
    let path = budget.path;
    parse(source).map_err(|error| {
        failure(
            path,
            if error.kind == ErrorKind::ResourceLimit {
                SourceBundleErrorKind::ResourceLimit
            } else {
                SourceBundleErrorKind::Schematic
            },
            error,
        )
    })
}
fn direct(
    source: &str,
    heads: &[&str],
    budget: &mut Budget<'_>,
) -> Result<Vec<FormSpan>, SourceBundleError> {
    row_preflight(source, RowSelection::Direct(heads), budget)?;
    budget.scan(source.len())?;
    let spans = scan_form_spans(
        source,
        &Selector {
            heads: Some(heads.iter().map(|head| (*head).to_owned()).collect()),
            min_depth: Some(1),
            max_depth: Some(1),
            ..Default::default()
        },
    )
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
    })?;
    if spans.len() > budget.limits.max_pin_rows {
        return Err(budget.limit("power selected row budget exceeded"));
    }
    Ok(spans)
}
enum RowSelection<'a> {
    Views,
    Direct(&'a [&'a str]),
    AllForms,
}
/// Count selected list heads before allocating structural span carriers. This
/// lexer walk keeps only depth/state and never decodes unrelated source text.
fn row_preflight(
    source: &str,
    selection: RowSelection<'_>,
    budget: &mut Budget<'_>,
) -> Result<(), SourceBundleError> {
    use crate::sexpr::{Lexer, TokenKind};
    budget.scan(source.len())?;
    let mut depth = 0usize;
    let mut head = false;
    let mut count = 0usize;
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
        match token.kind {
            TokenKind::Left => {
                depth += 1;
                if matches!(&selection, RowSelection::AllForms) {
                    if count >= budget.limits.max_pin_rows {
                        return Err(
                            budget.limit("power selected form budget exceeded before allocation")
                        );
                    }
                    count += 1;
                }
                head = true;
            }
            TokenKind::Right => {
                depth = depth.saturating_sub(1);
                head = false;
            }
            _ if head => {
                // Structural selection decodes quoted heads and allocates
                // symbol candidates before filtering their full paths. Count
                // quoted heads conservatively without allocating their text.
                let quoted = token.kind == TokenKind::QuotedString;
                let selected = match &selection {
                    RowSelection::Views => {
                        (depth == 2
                            && (quoted || matches!(token.lexeme, "symbol" | "wire" | "junction")))
                            || (depth == 3 && (quoted || token.lexeme == "symbol"))
                    }
                    RowSelection::Direct(heads) => {
                        depth == 2 && (quoted || heads.contains(&token.lexeme))
                    }
                    RowSelection::AllForms => false,
                };
                if selected {
                    if count >= budget.limits.max_pin_rows {
                        return Err(budget
                            .limit("power selected row budget exceeded before span allocation"));
                    }
                    count += 1;
                }
                head = false;
            }
            _ => {}
        }
    }
    Ok(())
}
fn list(form: &Sexp) -> &[Sexp] {
    match form {
        Sexp::List(items) => items,
        _ => &[],
    }
}
fn text(form: &Sexp) -> Option<&str> {
    match form {
        Sexp::Atom(value) | Sexp::Quoted(value) => Some(value),
        _ => None,
    }
}
fn children<'a>(form: &'a Sexp, key: &'a str) -> impl Iterator<Item = &'a Sexp> {
    list(form)
        .iter()
        .filter(move |item| list(item).first().and_then(text) == Some(key))
}
fn scalar(form: &Sexp, key: &str, path: &str) -> Result<Option<String>, SourceBundleError> {
    if list(form).len() != 2 {
        return Err(content(
            path,
            format!("{key} requires one string/atom scalar"),
        ));
    }
    text(&list(form)[1])
        .map(|text| Some(text.to_owned()))
        .ok_or_else(|| content(path, format!("{key} requires one string/atom scalar")))
}
fn child_scalar(form: &Sexp, key: &str, path: &str) -> Result<Option<String>, SourceBundleError> {
    let mut values = children(form, key);
    let Some(value) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(content(path, format!("ambiguous {key}")));
    }
    scalar(value, key, path)
}
fn child_scalar_prefix(
    form: &Sexp,
    key: &str,
    path: &str,
) -> Result<Option<String>, SourceBundleError> {
    let mut values = children(form, key);
    let Some(value) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(content(path, format!("ambiguous {key}")));
    }
    if list(value)
        .iter()
        .skip(1)
        .filter(|item| !matches!(item, Sexp::List(_)))
        .count()
        != 1
    {
        return Err(content(
            path,
            format!("{key} requires exactly one leading string/atom scalar"),
        ));
    }
    text(
        list(value)
            .get(1)
            .ok_or_else(|| content(path, format!("missing {key}")))?,
    )
    .map(|value| Some(value.to_owned()))
    .ok_or_else(|| content(path, format!("invalid {key}")))
}
fn one_span<'a>(
    spans: &'a [FormSpan],
    key: &str,
    path: &str,
) -> Result<Option<&'a FormSpan>, SourceBundleError> {
    let mut found = spans
        .iter()
        .filter(|span| span.head.as_deref() == Some(key));
    let one = found.next();
    if found.next().is_some() {
        return Err(content(path, format!("ambiguous {key}")));
    }
    Ok(one)
}
fn power_kind(
    source: &str,
    header: &[FormSpan],
    budget: &mut Budget<'_>,
) -> Result<Option<SchematicNativePowerKind>, SourceBundleError> {
    let path = budget.path;
    let Some(span) = one_span(header, "power", path)? else {
        return Ok(None);
    };
    let form = parse_form(&source[span.range.clone()], budget)?;
    Ok(Some(match list(&form) {
        [_] => SchematicNativePowerKind::Global,
        [_, Sexp::Atom(value)] if value == "global" => SchematicNativePowerKind::Global,
        [_, Sexp::Atom(value)] if value == "local" => SchematicNativePowerKind::Local,
        _ => {
            return Err(content(
                path,
                "power requires bare/global/local native grammar",
            ));
        }
    }))
}
/// Only the root header is needed; do not allocate an AST for all body graphics.
fn parse_header(source: &str, budget: &mut Budget<'_>) -> Result<String, SourceBundleError> {
    budget.scan(source.len())?;
    let mut tokens = crate::sexpr::Lexer::new(source);
    let mut values = Vec::new();
    for _ in 0..3 {
        values.push(
            tokens
                .next()
                .ok_or_else(|| content(budget.path, "incomplete drawing header"))?
                .map_err(|e| content(budget.path, e))?,
        );
    }
    let name = &values[2];
    match name.kind {
        crate::sexpr::TokenKind::QuotedString => Ok(crate::sexpr::decode_quoted(name.lexeme)),
        crate::sexpr::TokenKind::Atom => Ok(name.lexeme.to_owned()),
        _ => Err(content(budget.path, "drawing name must be a string/atom")),
    }
}
fn drawing_selection(name: &str, root: &str, path: &str) -> Result<(i64, i64), SourceBundleError> {
    let local = root.rsplit(':').next().unwrap_or(root);
    let suffix = name
        .strip_prefix(&format!("{root}_"))
        .or_else(|| name.strip_prefix(&format!("{local}_")))
        .ok_or_else(|| content(path, "drawing name does not select its root symbol"))?;
    let (unit, style) = suffix
        .split_once('_')
        .ok_or_else(|| content(path, "drawing unit/style suffix is missing"))?;
    let unit = unit
        .parse::<i64>()
        .map_err(|_| content(path, "invalid drawing unit"))?;
    let style = style
        .parse::<i64>()
        .map_err(|_| content(path, "invalid drawing body style"))?;
    if unit < 0 || style < 0 {
        return Err(content(path, "negative drawing unit/style"));
    }
    Ok((unit, style))
}
fn body_style_count(
    source: &str,
    spans: &[FormSpan],
    budget: &mut Budget<'_>,
) -> Result<i64, SourceBundleError> {
    let path = budget.path;
    let Some(span) = one_span(spans, "body_styles", path)? else {
        return Ok(1);
    };
    let form = parse_form(&source[span.range.clone()], budget)?;
    match &list(&form)[1..] {
        [Sexp::Atom(value)] if value == "demorgan" => Ok(2),
        values
            if !values.is_empty()
                && values.iter().all(|value| matches!(value, Sexp::Quoted(_))) =>
        {
            i64::try_from(values.len()).map_err(|_| {
                failure(
                    path,
                    SourceBundleErrorKind::ResourceLimit,
                    "body style count exceeds i64",
                )
            })
        }
        _ => Err(content(
            path,
            "invalid pinned-native body style declaration",
        )),
    }
}
struct PlacedSelections {
    rows: BTreeMap<String, Vec<Result<Option<String>, SourceBundleError>>>,
    unknown: bool,
}
impl PlacedSelections {
    fn selection<'a>(
        &'a self,
        number: &str,
        library_count: usize,
        path: &str,
    ) -> Result<Option<&'a str>, SourceBundleError> {
        if self.unknown {
            return Err(content(
                path,
                "unreadable placed pin number prevents checked alternate selection",
            ));
        }
        let Some(rows) = self.rows.get(number) else {
            return Ok(None);
        };
        let mut selected = None;
        for row in rows {
            if let Some(name) = row
                .as_ref()
                .map_err(Clone::clone)?
                .as_deref()
                .filter(|name| !name.is_empty())
            {
                selected = Some(name);
            }
        }
        if selected.is_some() && (rows.len() != 1 || library_count != 1) {
            return Err(content(path, "ambiguous placed alternate selection"));
        }
        Ok(selected)
    }
}
fn placed_selections(
    placed: &SchematicSourceForm<'_>,
    budget: &mut Budget<'_>,
) -> Result<PlacedSelections, SourceBundleError> {
    let mut result = PlacedSelections {
        rows: BTreeMap::new(),
        unknown: false,
    };
    for span in direct(placed.source, &["pin"], budget)? {
        if result.rows.len() >= budget.limits.max_pin_rows {
            return Err(budget.limit("placed pin row budget exceeded"));
        }
        let form = parse_form(&placed.source[span.range], budget)?;
        let number = list(&form).get(1).and_then(text);
        let leading = list(&form)
            .iter()
            .skip(1)
            .filter(|item| !matches!(item, Sexp::List(_)))
            .count();
        match number.filter(|_| leading == 1) {
            Some(number) => result
                .rows
                .entry(number.to_owned())
                .or_default()
                .push(child_scalar(&form, "alternate", budget.path)),
            None => result.unknown = true,
        }
    }
    Ok(result)
}
fn electrical(
    form: &Sexp,
    path: &str,
) -> Result<SchematicNativePinElectricalType, SourceBundleError> {
    use SchematicNativePinElectricalType::*;
    match form {
        Sexp::Atom(value) => Ok(match value.as_str() {
            "input" => Input,
            "output" => Output,
            "bidirectional" => Bidirectional,
            "tri_state" => TriState,
            "passive" => Passive,
            "unspecified" => Unspecified,
            "power_in" => PowerInput,
            "power_out" => PowerOutput,
            "open_collector" => OpenCollector,
            "open_emitter" => OpenEmitter,
            "free" => Free,
            "no_connect" | "unconnected" => NoConnect,
            _ => return Err(content(path, "unknown native electrical pin type")),
        }),
        _ => Err(content(
            path,
            "electrical pin type must be a bare native keyword",
        )),
    }
}
fn hidden(form: &Sexp, path: &str) -> Result<bool, SourceBundleError> {
    let bare = list(form)
        .iter()
        .filter(|item| matches!(item,Sexp::Atom(value)if value=="hide"))
        .count();
    let values = children(form, "hide").collect::<Vec<_>>();
    if bare + values.len() > 1 {
        return Err(content(path, "ambiguous pin hide flag"));
    }
    if bare == 1 {
        return Ok(true);
    }
    let Some(value) = values.first() else {
        return Ok(false);
    };
    match list(value) {
        [_] => Ok(true),
        [_, Sexp::Atom(value)] if value == "yes" => Ok(true),
        [_, Sexp::Atom(value)] if value == "no" => Ok(false),
        _ => Err(content(path, "invalid native pin hide flag")),
    }
}
fn pin_facts(
    form: &Sexp,
    alternate: Option<&str>,
    parent_power: SchematicNativePowerKind,
    version: Option<u32>,
    path: &str,
) -> Result<SchematicNativePowerPinFacts, SourceBundleError> {
    let primary = electrical(
        list(form)
            .get(1)
            .ok_or_else(|| content(path, "pin electrical type is missing"))?,
        path,
    )?;
    shape(list(form).get(2), path)?;
    let raw_name = child_scalar_prefix(form, "name", path)?.unwrap_or_default();
    let base_name = native_pin_text(&raw_name, version, path)?;
    let mut selected = primary;
    if let Some(name) = alternate.filter(|name| !name.is_empty() && *name != base_name) {
        let mut found = None;
        for alt in children(form, "alternate") {
            let values = list(alt);
            if values.get(1).and_then(text) != Some(name) {
                continue;
            }
            if found.is_some() || values.len() != 4 {
                return Err(content(
                    path,
                    "ambiguous/malformed selected native alternate",
                ));
            }
            shape(values.get(3), path)?;
            found = Some(electrical(&values[2], path)?);
        }
        selected =
            found.ok_or_else(|| content(path, "selected native alternate is unavailable"))?;
    }
    let hidden = hidden(form, path)?;
    let power_kind = if selected != SchematicNativePinElectricalType::PowerInput {
        SchematicNativePowerKind::Ordinary
    } else {
        match parent_power {
            SchematicNativePowerKind::Ordinary if hidden => SchematicNativePowerKind::Global,
            kind => kind,
        }
    };
    let name_source = match (power_kind, parent_power) {
        (SchematicNativePowerKind::Ordinary, _) => SchematicPowerNameSource::None,
        (_, SchematicNativePowerKind::Ordinary) => {
            SchematicPowerNameSource::LibraryPinName(base_name.clone())
        }
        _ => SchematicPowerNameSource::SymbolValue,
    };
    Ok(SchematicNativePowerPinFacts {
        parent_power,
        electrical_type: selected,
        hidden,
        base_name,
        power_kind,
        name_source,
        position: SchematicNativeLoadedPoint {
            at: SchematicPoint { x_iu: 0, y_iu: 0 },
            normalized: false,
            clamped: false,
        },
    })
}
fn shape(form: Option<&Sexp>, path: &str) -> Result<(), SourceBundleError> {
    match form {
        Some(Sexp::Atom(value))
            if matches!(
                value.as_str(),
                "line"
                    | "inverted"
                    | "clock"
                    | "inverted_clock"
                    | "input_low"
                    | "clock_low"
                    | "output_low"
                    | "edge_clock_high"
                    | "non_logic"
            ) =>
        {
            Ok(())
        }
        _ => Err(content(path, "invalid native pin graphic shape")),
    }
}
/// Library names/numbers normalize before UpdatePins; placed number selectors
/// retain their authored spelling. Old overbar conversion is not guessed.
fn native_pin_text(
    raw: &str,
    version: Option<u32>,
    path: &str,
) -> Result<String, SourceBundleError> {
    if raw.contains('~') && version.is_none() {
        return Err(content(
            path,
            "native tilde pin text requires the source file version",
        ));
    }
    if raw != "~" && raw.contains('~') && version.is_some_and(|version| version < 20210606) {
        return Err(content(
            path,
            "pre20210606 pin overbar conversion is outside the checked native profile",
        ));
    }
    if raw == "~" && version.is_some_and(|version| version < 20250318) {
        Ok(String::new())
    } else {
        Ok(raw.replace(' ', "_"))
    }
}
fn validate_ordinals(
    ordinals: &[usize],
    count: usize,
    path: &str,
) -> Result<(), SourceBundleError> {
    let mut seen = BTreeSet::new();
    for &ordinal in ordinals {
        if ordinal >= count || !seen.insert(ordinal) {
            return Err(failure(
                path,
                SourceBundleErrorKind::Contract,
                "foreign or repeated original connection selector",
            ));
        }
    }
    Ok(())
}

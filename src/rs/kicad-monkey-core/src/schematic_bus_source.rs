//! Checked, bounded authored bus facts and optional fixed-vector qualification.
//! This does not invoke the legacy bus builder or assemble a project.
use crate::sexpr::{ErrorKind, Lexer, TokenKind};
use crate::sexpr_projection::{Selector, scan_form_spans};
use crate::{
    SchematicDocument, SchematicNativeLoadedPoint, SchematicNativeWireParameter, SchematicPoint,
    SchematicSourceForm, SchematicWireStroke, SourceBundleError, SourceBundleErrorKind,
};
use std::collections::{BTreeMap, BTreeSet};

mod declarations;
mod facts;
mod qualify;
pub use declarations::{SchematicBusAliasDeclarationRecord, SchematicBusAliasDeclarations};

#[derive(Clone, Copy, Debug)]
pub struct SchematicBusSourceLimits {
    pub max_source_bytes: usize,
    pub max_scan_bytes: usize,
    pub max_list_forms: usize,
    pub max_depth: usize,
    pub max_vector_width: usize,
    pub max_expanded_slots: usize,
    pub max_work: usize,
    /// The widest pen, IU, a bus stored with no width can resolve to
    /// (`SCH_LINE::GetPenWidth`): KiCad's 12 mil default, which a freshly
    /// loaded bus keeps while its connectivity is dirty, or its net class's
    /// bus width, so in a project the widest of its net classes' bus widths
    /// too. `GetBus` reaches no farther from such a bus than one unit plus
    /// half this pen (`SCH_SCREEN::GetLine`, `SCH_LINE::HitTest`), so a point
    /// beyond that is off it whatever pen the bus resolves to.
    pub widest_default_bus_pen_iu: i64,
}
/// KiCad's default bus width, 12 mil (`DEFAULT_BUS_WIDTH_MILS`), in IU.
const KICAD_DEFAULT_BUS_PEN_IU: i64 = 3048;
impl Default for SchematicBusSourceLimits {
    fn default() -> Self {
        Self {
            max_source_bytes: 32 * 1024 * 1024,
            max_scan_bytes: 64 * 1024 * 1024,
            max_list_forms: 100_000,
            max_depth: 256,
            max_vector_width: 4096,
            max_expanded_slots: 1_000_000,
            max_work: 10_000_000,
            widest_default_bus_pen_iu: KICAD_DEFAULT_BUS_PEN_IU,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum SchematicBusSourceKind {
    Bus,
    Entry,
    Junction,
    Wire,
    LocalLabel,
    GlobalLabel,
    HierarchicalLabel,
    DirectiveLabel,
    LegacyNetclassFlag,
    Alias,
    Sheet,
    Symbol,
    NoConnect,
}
impl SchematicBusSourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bus => "bus",
            Self::Entry => "bus_entry",
            Self::Junction => "junction",
            Self::Wire => "wire",
            Self::LocalLabel => "label",
            Self::GlobalLabel => "global_label",
            Self::HierarchicalLabel => "hierarchical_label",
            Self::DirectiveLabel => "directive_label",
            Self::LegacyNetclassFlag => "netclass_flag",
            Self::Alias => "bus_alias",
            Self::Sheet => "sheet",
            Self::Symbol => "symbol",
            Self::NoConnect => "no_connect",
        }
    }
    fn from_head(head: &str) -> Option<Self> {
        [
            Self::Bus,
            Self::Entry,
            Self::Junction,
            Self::Wire,
            Self::LocalLabel,
            Self::GlobalLabel,
            Self::HierarchicalLabel,
            Self::DirectiveLabel,
            Self::LegacyNetclassFlag,
            Self::Alias,
            Self::Sheet,
            Self::Symbol,
            Self::NoConnect,
        ]
        .into_iter()
        .find(|kind| kind.as_str() == head)
    }
    fn label(self) -> bool {
        matches!(
            self,
            Self::LocalLabel | Self::GlobalLabel | Self::HierarchicalLabel
        )
    }
    fn label_anchor(self) -> bool {
        self.label() || matches!(self, Self::DirectiveLabel | Self::LegacyNetclassFlag)
    }
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SchematicBusSourceSelector {
    pub kind: SchematicBusSourceKind,
    pub ordinal: usize,
}

/// Written bounds stay distinct from ascending electrical order. No member
/// strings are allocated to establish this fact.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicBusVectorFacts {
    pub prefix: String,
    pub written_first: i32,
    pub written_last: i32,
    pub low_index: i32,
    pub high_index: i32,
    pub width: u32,
}
#[derive(Clone, Debug)]
pub struct SchematicBusLabelFacts {
    pub text: String,
    pub vector: Option<SchematicBusVectorFacts>,
}
#[derive(Clone, Debug)]
pub enum SchematicBusGeometry {
    Line([SchematicNativeLoadedPoint; 2]),
    Entry([SchematicNativeLoadedPoint; 2]),
    Point(SchematicNativeLoadedPoint),
}
#[derive(Clone, Debug)]
pub struct SchematicBusSourceRecord<'a> {
    pub selector: SchematicBusSourceSelector,
    pub form: SchematicSourceForm<'a>,
    pub uuid: Result<Option<String>, SourceBundleError>,
    pub geometry: Result<Option<SchematicBusGeometry>, SourceBundleError>,
    pub stroke: Result<Option<SchematicWireStroke>, SourceBundleError>,
    /// Native GetBus hit radius from an explicit positive source width. None
    /// means effective/default pen settings are deliberately unresolved.
    pub native_bus_hit_radius_iu: Result<Option<i64>, SourceBundleError>,
    pub label: Result<Option<SchematicBusLabelFacts>, SourceBundleError>,
}
#[derive(Clone, Debug)]
pub struct SchematicBusSourceIssue {
    pub selector: SchematicBusSourceSelector,
    pub source_range: std::ops::Range<usize>,
    pub reason: String,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicBusContactAuthority {
    StoredEndpoint,
    Junction,
    LabelOverlap,
    LabelFallback,
}
#[derive(Clone, Debug)]
pub struct SchematicBusLineContact {
    pub bus: SchematicBusSourceSelector,
    pub vertex: Option<u8>,
    pub parameter: SchematicNativeWireParameter,
    pub tolerant: bool,
}
/// One original source point authorizes these incidences. The point is not
/// permission to snap retained geometry; tolerant contacts keep their parameter.
#[derive(Clone, Debug)]
pub struct SchematicBusContactSite {
    pub source: SchematicBusSourceSelector,
    pub position: SchematicPoint,
    pub authority: SchematicBusContactAuthority,
    pub contacts: Vec<SchematicBusLineContact>,
}
#[derive(Clone, Debug)]
pub struct SchematicBusGroupFacts {
    pub buses: Vec<SchematicBusSourceSelector>,
    pub vector: SchematicBusVectorFacts,
    pub providers: Vec<SchematicBusSourceSelector>,
    pub sites: Vec<SchematicBusContactSite>,
}
/// Physical bus incidence, independent of a membership declaration or width.
/// Labels are only those whose native contact context was independently proved.
#[derive(Clone, Debug)]
pub struct SchematicAuthoredBusGroupFacts {
    pub buses: Vec<SchematicBusSourceSelector>,
    pub labels: Vec<SchematicBusSourceSelector>,
    pub sites: Vec<SchematicBusContactSite>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicBusEntryArtworkRole {
    /// GetBus is proved to succeed at this endpoint. Its native scalar veto
    /// prevents through-entry scalar bridging; no RTree candidate is selected.
    NativeBusVeto {
        endpoint: u8,
    },
    ElectricallyInert,
    /// Geometry and paint remain usable, but artwork-only lowering has not
    /// been proved to preserve all native scalar connectivity.
    UnqualifiedConnectivity,
}
#[derive(Clone, Debug)]
pub struct SchematicBusEntryArtworkFacts {
    pub entry: SchematicBusSourceSelector,
    pub endpoints: [SchematicNativeLoadedPoint; 2],
    pub role: SchematicBusEntryArtworkRole,
    /// Original 1-IU line-hit witnesses, not the stroke-aware GetBus candidate
    /// inventory or a native RTree selection. No member binding is implied.
    pub bus_line_witnesses: Vec<SchematicBusSourceSelector>,
}
#[derive(Clone, Debug)]
pub struct SchematicBusMemberNameLink {
    pub provider: SchematicBusSourceSelector,
    pub scalar_label: SchematicBusSourceSelector,
    pub index: i32,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicBusJunctionRole {
    Scalar,
    Bus,
    Unqualified,
}
#[derive(Clone, Debug)]
pub struct SchematicBusJunctionFacts {
    pub junction: SchematicBusSourceSelector,
    pub role: SchematicBusJunctionRole,
}

/// Source-issued receipt. Public facts are borrowed through getters; a consumer
/// cannot construct a receipt or substitute facts from an equal-text document.
#[derive(Debug)]
pub struct SchematicStandaloneBusSource<'a> {
    source: &'a str,
    records: Vec<SchematicBusSourceRecord<'a>>,
    groups: Vec<SchematicBusGroupFacts>,
    authored_groups: Vec<SchematicAuthoredBusGroupFacts>,
    entries: Vec<SchematicBusEntryArtworkFacts>,
    links: Vec<SchematicBusMemberNameLink>,
    junctions: Vec<SchematicBusJunctionFacts>,
    issues: Vec<SchematicBusSourceIssue>,
}
impl SchematicStandaloneBusSource<'_> {
    pub fn belongs_to(&self, document: &SchematicDocument) -> bool {
        self.source.len() == document.source().len()
            && std::ptr::eq(self.source.as_ptr(), document.source().as_ptr())
    }
    pub fn records(&self) -> &[SchematicBusSourceRecord<'_>] {
        &self.records
    }
    pub fn groups(&self) -> &[SchematicBusGroupFacts] {
        &self.groups
    }
    pub fn authored_groups(&self) -> &[SchematicAuthoredBusGroupFacts] {
        &self.authored_groups
    }
    pub fn entry_artwork(&self) -> &[SchematicBusEntryArtworkFacts] {
        &self.entries
    }
    pub fn member_name_links(&self) -> &[SchematicBusMemberNameLink] {
        &self.links
    }
    pub fn junctions(&self) -> &[SchematicBusJunctionFacts] {
        &self.junctions
    }
    pub fn issues(&self) -> &[SchematicBusSourceIssue] {
        &self.issues
    }
    pub fn record(
        &self,
        selector: SchematicBusSourceSelector,
    ) -> Option<&SchematicBusSourceRecord<'_>> {
        self.records.iter().find(|row| row.selector == selector)
    }
}

impl SchematicDocument {
    pub fn standalone_bus_sources(
        &self,
        limits: SchematicBusSourceLimits,
    ) -> Result<SchematicStandaloneBusSource<'_>, SourceBundleError> {
        self.standalone_bus_with_context(limits, None, true)
    }
    pub fn standalone_bus_sources_with_pin_context(
        &self,
        limits: SchematicBusSourceLimits,
        context: &crate::SchematicNativePinContext<'_>,
    ) -> Result<SchematicStandaloneBusSource<'_>, SourceBundleError> {
        if !context.belongs_to_source(self.source()) {
            return Err(contract(
                self.source_path(),
                "foreign bus native pin context",
            ));
        }
        self.standalone_bus_with_context(limits, Some(context), true)
    }
    /// Retain original bus drawing and qualified physical contacts without
    /// parsing ranges, expanding members, or requiring a naming driver.
    pub fn authored_bus_sources(
        &self,
        limits: SchematicBusSourceLimits,
    ) -> Result<SchematicStandaloneBusSource<'_>, SourceBundleError> {
        self.standalone_bus_with_context(limits, None, false)
    }
    pub fn authored_bus_sources_with_pin_context(
        &self,
        limits: SchematicBusSourceLimits,
        context: &crate::SchematicNativePinContext<'_>,
    ) -> Result<SchematicStandaloneBusSource<'_>, SourceBundleError> {
        if !context.belongs_to_source(self.source()) {
            return Err(contract(
                self.source_path(),
                "foreign authored bus pin context",
            ));
        }
        self.standalone_bus_with_context(limits, Some(context), false)
    }
    fn standalone_bus_with_context(
        &self,
        limits: SchematicBusSourceLimits,
        context: Option<&crate::SchematicNativePinContext<'_>>,
        qualify_vectors: bool,
    ) -> Result<SchematicStandaloneBusSource<'_>, SourceBundleError> {
        let (source, path) = (self.source(), self.source_path());
        let mut budget = Budget::new(limits, path);
        budget.preflight(source)?;
        budget.scan(source.len())?;
        let spans = scan_form_spans(
            source,
            &Selector {
                heads: Some(BTreeSet::from(
                    [
                        "bus",
                        "bus_entry",
                        "junction",
                        "wire",
                        "label",
                        "global_label",
                        "hierarchical_label",
                        "directive_label",
                        "netclass_flag",
                        "bus_alias",
                        "sheet",
                        "symbol",
                        "no_connect",
                    ]
                    .map(str::to_owned),
                )),
                min_depth: Some(1),
                max_depth: Some(1),
                ..Default::default()
            },
        )
        .map_err(|error| sexpr_error(path, error))?;
        let mut counts = BTreeMap::new();
        let mut records = Vec::new();
        // Charge a conservative fixed workspace for selected rows before
        // record/line/union/map/reason allocation. Variable contact and member
        // expansions have their own preflight charges during qualification.
        budget.slots(
            spans
                .len()
                .checked_mul(24)
                .ok_or_else(|| resource(path, "bus row workspace overflow"))?,
        )?;
        budget.work(
            spans
                .len()
                .checked_mul(12)
                .ok_or_else(|| resource(path, "bus row work overflow"))?,
        )?;
        records
            .try_reserve_exact(spans.len())
            .map_err(|_| resource(path, "bus record allocation failed"))?;
        for span in spans {
            let kind = SchematicBusSourceKind::from_head(span.head.as_deref().unwrap())
                .ok_or_else(|| contract(path, "selected bus family disappeared"))?;
            let ordinal = counts.entry(kind).or_insert(0usize);
            let selector = SchematicBusSourceSelector {
                kind,
                ordinal: *ordinal,
            };
            *ordinal += 1;
            records.push(facts::record(
                source,
                path,
                selector,
                span.range,
                &mut budget,
                qualify_vectors,
            )?);
        }
        let mut out = SchematicStandaloneBusSource {
            source,
            records,
            groups: Vec::new(),
            authored_groups: Vec::new(),
            entries: Vec::new(),
            links: Vec::new(),
            junctions: Vec::new(),
            issues: Vec::new(),
        };
        qualify::apply(&mut out, &mut budget, context, qualify_vectors)?;
        Ok(out)
    }
}

struct Budget<'a> {
    limits: SchematicBusSourceLimits,
    path: &'a str,
    scanned: usize,
    work: usize,
    slots: usize,
}
impl<'a> Budget<'a> {
    fn new(limits: SchematicBusSourceLimits, path: &'a str) -> Self {
        Self {
            limits,
            path,
            scanned: 0,
            work: 0,
            slots: 0,
        }
    }
    fn preflight(&mut self, source: &str) -> Result<(), SourceBundleError> {
        if source.len() > self.limits.max_source_bytes {
            return Err(resource(self.path, "bus source byte limit exceeded"));
        }
        self.scan(source.len())?;
        let (mut count, mut depth) = (0usize, 0usize);
        for token in Lexer::new(source) {
            match token.map_err(|error| sexpr_error(self.path, error))?.kind {
                TokenKind::Left => {
                    count += 1;
                    depth += 1;
                    if count > self.limits.max_list_forms || depth > self.limits.max_depth {
                        return Err(resource(
                            self.path,
                            "bus list/depth limit exceeded before span/AST allocation",
                        ));
                    }
                }
                TokenKind::Right => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        Ok(())
    }
    fn scan(&mut self, n: usize) -> Result<(), SourceBundleError> {
        self.scanned = self
            .scanned
            .checked_add(n)
            .filter(|n| *n <= self.limits.max_scan_bytes)
            .ok_or_else(|| resource(self.path, "bus charged scan limit exceeded"))?;
        Ok(())
    }
    fn work(&mut self, n: usize) -> Result<(), SourceBundleError> {
        self.work = self
            .work
            .checked_add(n)
            .filter(|n| *n <= self.limits.max_work)
            .ok_or_else(|| resource(self.path, "bus qualification work limit exceeded"))?;
        Ok(())
    }
    fn slots(&mut self, n: usize) -> Result<(), SourceBundleError> {
        self.slots = self
            .slots
            .checked_add(n)
            .filter(|n| *n <= self.limits.max_expanded_slots)
            .ok_or_else(|| {
                resource(
                    self.path,
                    "bus expanded slot limit exceeded before allocation",
                )
            })?;
        Ok(())
    }
}
fn failure(path: &str, kind: SourceBundleErrorKind, reason: impl ToString) -> SourceBundleError {
    SourceBundleError::new(kind, Some(path), reason.to_string())
}
fn content(path: &str, reason: impl ToString) -> SourceBundleError {
    failure(path, SourceBundleErrorKind::Schematic, reason)
}
fn resource(path: &str, reason: impl ToString) -> SourceBundleError {
    failure(path, SourceBundleErrorKind::ResourceLimit, reason)
}
fn contract(path: &str, reason: impl ToString) -> SourceBundleError {
    failure(path, SourceBundleErrorKind::Contract, reason)
}
fn sexpr_error(path: &str, error: crate::sexpr::Error) -> SourceBundleError {
    failure(
        path,
        if error.kind == ErrorKind::ResourceLimit {
            SourceBundleErrorKind::ResourceLimit
        } else {
            SourceBundleErrorKind::Schematic
        },
        error,
    )
}
fn facet<T>(
    value: Result<T, SourceBundleError>,
) -> Result<Result<T, SourceBundleError>, SourceBundleError> {
    match value {
        Err(error) if error.kind != SourceBundleErrorKind::Schematic => Err(error),
        value => Ok(value),
    }
}

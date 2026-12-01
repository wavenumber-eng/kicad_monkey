//! Advisory real-schematic sweep through KiCad Monkey's own Rust path.
//!
//! Each requested root goes through parse, schematic compilation, page plot to
//! Plotter IR, the a0 projection and SVG. Every stage outcome is recorded per
//! file and per page instead of stopping the run; panics are caught and
//! reported with their location. Real-world projects are a sweep, not tests:
//! the JSON report is advisory evidence for grouping failures.
//!
//! usage: schematic_corpus_sweep REQUEST.json REPORT.json [--svg-dir DIRECTORY]
//!        schematic_corpus_sweep --load
//!
//! `--svg-dir` writes each page's SVG and a0 Plotter IR JSON.
//!
//! `--load` is the parse-only pass: it reads frames from stdin, each a JSON
//! header line `{"key": "...", "kind": "schematic" | "project" | "sym_lib_table",
//! "bytes": N}` followed by N source bytes, and writes one JSON outcome line per
//! frame to stdout. Bytes come from the caller, so archive members never touch
//! the disk.
//!
//! REQUEST.json: {"roots": [{"id": "...", "root_schematic": "/abs/x.kicad_sch",
//! "project": "/abs/x.kicad_pro" | null}]}

use kicad_monkey_contracts::generated::schematic_plot_document::SchematicPlotDocumentA0;
use kicad_monkey_contracts::generated::source_bundle_manifest::{
    CanonicalUint64Decimal, SourceBundleManifestA0, SourceBundleSource, SourceKind, SourceSlot,
};
use kicad_monkey_core::{
    KiCadCompiledPagePlot, KiCadDiagnostic, KiCadDiagnosticSeverity, KiCadPagePlotError,
    KiCadPagePlotOptions, KiCadSchematicCompilation, SchematicDefinition, SchematicDocument,
    SchematicOccurrence, SourceBundle, project_schematic_plot_document_a0, sexpr,
};
use kicad_monkey_svg::{SvgArtifact, SvgRenderContextA1, SvgViewport, ViewportPolicy};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

/// Coverage notes every page carries when no fonts or worksheet are supplied.
const STANDARD_ISSUES: [&str; 2] = [
    "External worksheet bytes were not supplied",
    "External font resources were not supplied",
];

static LAST_PANIC: Mutex<Option<String>> = Mutex::new(None);

#[derive(Deserialize)]
struct Request {
    roots: Vec<RootRequest>,
}

#[derive(Deserialize)]
struct RootRequest {
    id: String,
    root_schematic: PathBuf,
    project: Option<PathBuf>,
}

#[derive(Serialize)]
struct Report {
    implementation: &'static str,
    roots: Vec<RootReport>,
    elapsed_ms: f64,
}

#[derive(Serialize, Default)]
struct Outcome {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_path: Option<String>,
    panic: bool,
}

impl Outcome {
    fn ok() -> Self {
        Self {
            ok: true,
            ..Self::default()
        }
    }

    fn error(kind: impl Into<String>, message: impl Into<String>, source: Option<&str>) -> Self {
        Self {
            ok: false,
            kind: Some(kind.into()),
            message: Some(message.into()),
            source_path: source.map(str::to_owned),
            panic: false,
        }
    }

    fn panicked() -> Self {
        let message = LAST_PANIC
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
            .unwrap_or_else(|| "panic without a recorded message".to_owned());
        Self {
            ok: false,
            kind: Some("panic".to_owned()),
            message: Some(message),
            source_path: None,
            panic: true,
        }
    }
}

#[derive(Serialize)]
struct FileReport {
    path: String,
    parse: Outcome,
    forms: BTreeMap<String, usize>,
}

#[derive(Serialize, Default)]
struct RootReport {
    id: String,
    root_schematic: String,
    project: Option<String>,
    bundle_root: String,
    files: Vec<FileReport>,
    /// Sheet references that did not resolve to a readable file.
    discovery_issues: Vec<String>,
    /// Hierarchy occurrences counted from sheet references alone.
    expected_pages: usize,
    bundle: Outcome,
    compile: Outcome,
    compile_issues: Vec<String>,
    /// Compilation diagnostics: what was repaired instead of stopping.
    diagnostics: Vec<DiagnosticReport>,
    pages: Vec<PageReport>,
    elapsed_ms: f64,
}

#[derive(Serialize)]
struct DiagnosticReport {
    severity: &'static str,
    code: &'static str,
    source_path: String,
    object_kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    object_uuid: Option<String>,
    message: String,
}

impl From<&KiCadDiagnostic> for DiagnosticReport {
    fn from(value: &KiCadDiagnostic) -> Self {
        Self {
            severity: value.severity().as_str(),
            code: value.code.as_str(),
            source_path: value.source_path.clone(),
            object_kind: value.object_kind.clone(),
            object_uuid: value.object_uuid.clone(),
            message: value.message.clone(),
        }
    }
}

#[derive(Serialize)]
struct PageReport {
    occurrence_index: usize,
    occurrence_address: String,
    human_address: String,
    source_path: String,
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    stage: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Outcome>,
    issues: Vec<String>,
    diagnostics: Vec<DiagnosticReport>,
    svg_warnings: Vec<String>,
    records: BTreeMap<String, usize>,
    /// Plot records of each kind that carry no operations at all.
    empty: BTreeMap<String, usize>,
    /// Source object kinds with fewer plot records than top-level source forms.
    missing: BTreeMap<String, [usize; 2]>,
    svg_bytes: usize,
    elapsed_ms: f64,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() == Some("--load") {
        install_panic_hook();
        return load_frames();
    }
    let mut args = std::env::args().skip(1);
    let usage = "usage: schematic_corpus_sweep REQUEST.json REPORT.json [--svg-dir DIRECTORY]";
    let request_path = PathBuf::from(args.next().ok_or(usage)?);
    let report_path = PathBuf::from(args.next().ok_or(usage)?);
    let mut svg_dir = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--svg-dir" => svg_dir = Some(PathBuf::from(args.next().ok_or(usage)?)),
            _ => return Err(format!("unknown argument {arg}").into()),
        }
    }
    install_panic_hook();
    let request: Request = serde_json::from_slice(&std::fs::read(&request_path)?)?;
    let started = Instant::now();
    let mut roots = Vec::new();
    for root in &request.roots {
        eprintln!("rust sweep: {}", root.id);
        roots.push(sweep_root(root, svg_dir.as_deref()));
    }
    let report = Report {
        implementation: "rust",
        roots,
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
    };
    std::fs::write(&report_path, serde_json::to_vec_pretty(&report)?)?;
    Ok(())
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let location = info
            .location()
            .map(|at| format!("{}:{}", at.file().replace('\\', "/"), at.line()))
            .unwrap_or_default();
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        if let Ok(mut slot) = LAST_PANIC.lock() {
            *slot = Some(format!("{payload} at {location}"));
        }
    }));
}

#[derive(Deserialize)]
struct LoadFrame {
    key: String,
    kind: String,
    bytes: usize,
}

#[derive(Serialize)]
struct LoadOutcome {
    key: String,
    #[serde(flatten)]
    outcome: Outcome,
    elapsed_ms: f64,
}

/// Parse-only pass over stdin frames; see the module documentation.
fn load_frames() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{BufRead, Read, Write};
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut output = std::io::stdout().lock();
    let mut header = String::new();
    loop {
        header.clear();
        if input.read_line(&mut header)? == 0 {
            return Ok(());
        }
        let frame: LoadFrame = serde_json::from_str(header.trim_end())?;
        let mut bytes = vec![0_u8; frame.bytes];
        input.read_exact(&mut bytes)?;
        let started = Instant::now();
        let outcome = match catch_unwind(AssertUnwindSafe(|| load_one(&frame.kind, &bytes))) {
            Ok(outcome) => outcome,
            Err(_) => Outcome::panicked(),
        };
        let line = serde_json::to_string(&LoadOutcome {
            key: frame.key,
            outcome,
            elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
        })?;
        writeln!(output, "{line}")?;
        output.flush()?;
    }
}

fn load_one(kind: &str, bytes: &[u8]) -> Outcome {
    match kind {
        "schematic" => match parse_definition(Path::new("loaded.kicad_sch"), bytes) {
            Ok(_) => Outcome::ok(),
            Err(outcome) => outcome,
        },
        "project" => match kicad_monkey_core::ProjectDocument::from_reader(bytes) {
            Ok(_) => Outcome::ok(),
            Err(error) => Outcome::error(format!("{:?}", error.kind), error.to_string(), None),
        },
        "sym_lib_table" => match sexpr::parse_bytes(bytes) {
            Ok(tree)
                if matches!(&tree, sexpr::Sexp::List(items)
                    if matches!(items.first(), Some(sexpr::Sexp::Atom(head)) if head == "sym_lib_table")) =>
            {
                Outcome::ok()
            }
            Ok(_) => Outcome::error(
                "not_a_sym_lib_table",
                "root is not (sym_lib_table ...)",
                None,
            ),
            Err(error) => Outcome::error(format!("{:?}", error.kind), error.message, None),
        },
        other => Outcome::error("unknown_kind", format!("unknown load kind {other}"), None),
    }
}

struct Discovered {
    files: Vec<(PathBuf, Vec<u8>, FileReport)>,
    issues: Vec<String>,
    expected_pages: usize,
}

fn sweep_root(root: &RootRequest, svg_dir: Option<&Path>) -> RootReport {
    let started = Instant::now();
    let mut report = RootReport {
        id: root.id.clone(),
        root_schematic: portable(&root.root_schematic),
        project: root.project.as_deref().map(portable),
        ..RootReport::default()
    };
    let discovered = discover(&root.root_schematic);
    report.discovery_issues = discovered.issues;
    report.expected_pages = discovered.expected_pages;
    let mut all_paths = discovered
        .files
        .iter()
        .map(|(path, _, _)| path.clone())
        .collect::<Vec<_>>();
    all_paths.extend(root.project.iter().cloned());
    let bundle_root = common_directory(&all_paths);
    report.bundle_root = portable(&bundle_root);
    let forms_by_path = discovered
        .files
        .iter()
        .map(|(path, _, file)| (relative(&bundle_root, path), file.forms.clone()))
        .collect::<HashMap<_, _>>();
    let bundle = build_bundle(root, &bundle_root, &discovered.files);
    report.files = discovered
        .files
        .into_iter()
        .map(|(_, _, file)| file)
        .collect();
    let bundle = match bundle {
        Ok(bundle) => {
            report.bundle = Outcome::ok();
            bundle
        }
        Err(outcome) => {
            report.bundle = outcome;
            report.compile = Outcome::error("not_run", "bundle was not built", None);
            report.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            return report;
        }
    };
    let compiled = catch_unwind(AssertUnwindSafe(|| {
        KiCadSchematicCompilation::build(bundle)
    }));
    let owner = match compiled {
        Ok(Ok(owner)) => {
            report.compile = Outcome::ok();
            owner
        }
        Ok(Err(error)) => {
            report.compile = Outcome::error(
                format!("{:?}", error.kind),
                error.message.clone(),
                error.source_path.as_deref(),
            );
            report.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            return report;
        }
        Err(_) => {
            report.compile = Outcome::panicked();
            report.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            return report;
        }
    };
    report.compile_issues = owner
        .issues()
        .iter()
        .map(|issue| format!("{:?}: {}", issue.area, issue.reason))
        .collect();
    report.diagnostics = owner
        .diagnostics()
        .iter()
        .map(DiagnosticReport::from)
        .collect();
    for occurrence in owner.index().occurrences() {
        let forms = forms_by_path.get(&occurrence.source_path);
        report.pages.push(sweep_page(
            &owner,
            occurrence,
            forms,
            svg_dir.map(|dir| (dir, root.id.as_str())),
        ));
    }
    report.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    report
}

fn sweep_page(
    owner: &KiCadSchematicCompilation,
    occurrence: &SchematicOccurrence,
    forms: Option<&BTreeMap<String, usize>>,
    svg_out: Option<(&Path, &str)>,
) -> PageReport {
    let started = Instant::now();
    let mut page = PageReport {
        occurrence_index: occurrence.index,
        occurrence_address: occurrence.occurrence_address.clone(),
        human_address: occurrence.human_address.clone(),
        source_path: occurrence.source_path.clone(),
        status: "stopped",
        stage: None,
        error: None,
        issues: Vec::new(),
        diagnostics: Vec::new(),
        svg_warnings: Vec::new(),
        records: BTreeMap::new(),
        empty: BTreeMap::new(),
        missing: BTreeMap::new(),
        svg_bytes: 0,
        elapsed_ms: 0.0,
    };
    if let Err((stage, error)) = run_page(owner, occurrence, forms, svg_out, &mut page) {
        page.stage = Some(stage);
        page.error = Some(error);
    }
    page.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    page
}

type StageResult<T> = Result<T, (&'static str, Outcome)>;

fn run_page(
    owner: &KiCadSchematicCompilation,
    occurrence: &SchematicOccurrence,
    forms: Option<&BTreeMap<String, usize>>,
    svg_out: Option<(&Path, &str)>,
    page: &mut PageReport,
) -> StageResult<()> {
    let source_path = occurrence.source_path.as_str();
    let plot = caught(|| plot_stage(owner, occurrence.index, source_path))
        .map_err(|error| ("plot", error))?;
    page.issues = plot
        .issues()
        .iter()
        .filter(|issue| {
            !STANDARD_ISSUES
                .iter()
                .any(|standard| issue.reason.starts_with(standard))
        })
        .map(|issue| issue.reason.clone())
        .collect();
    page.diagnostics = plot
        .diagnostics()
        .iter()
        .map(DiagnosticReport::from)
        .collect();
    let document = caught(|| {
        project_schematic_plot_document_a0(plot.document()).map_err(|error| {
            Outcome::error(
                format!("{:?}", error.kind),
                error.to_string(),
                Some(source_path),
            )
        })
    })
    .map_err(|error| ("projection", error))?;
    count_records(&document, page);
    if let Some(forms) = forms {
        page.missing = missing_records(forms, &page.records);
    }
    let artifact = caught(|| svg_stage(&document, source_path)).map_err(|error| ("svg", error))?;
    page.svg_warnings = artifact
        .warnings
        .iter()
        .map(|warning| format!("{warning:?}"))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    page.svg_bytes = artifact.svg.len();
    if let Some((dir, id)) = svg_out {
        let name = format!("{}__page_{:03}.svg", safe_name(id), occurrence.index);
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(dir.join(&name), artifact.svg.as_bytes());
        if let Ok(json) = serde_json::to_vec(&document) {
            let _ = std::fs::write(dir.join(name.replace(".svg", ".plotter.json")), json);
        }
    }
    let left_out = plot
        .diagnostics()
        .iter()
        .any(|row| row.severity() == KiCadDiagnosticSeverity::Error);
    page.status = if page.missing.is_empty() && !left_out {
        "drawn"
    } else {
        "drawn_with_omissions"
    };
    Ok(())
}

/// Run one stage, turning a panic into a recorded outcome.
fn caught<T>(stage: impl FnOnce() -> Result<T, Outcome>) -> Result<T, Outcome> {
    catch_unwind(AssertUnwindSafe(stage)).unwrap_or_else(|_| Err(Outcome::panicked()))
}

fn plot_stage(
    owner: &KiCadSchematicCompilation,
    occurrence_index: usize,
    source_path: &str,
) -> Result<KiCadCompiledPagePlot, Outcome> {
    owner
        .page_plot(occurrence_index, KiCadPagePlotOptions::default())
        .map_err(|error| match &error {
            KiCadPagePlotError::Source(source) => Outcome::error(
                format!("Source::{:?}", source.kind),
                source.message.clone(),
                source.source_path.as_deref(),
            ),
            KiCadPagePlotError::Plot(plot) => Outcome::error(
                format!("Plot::{:?}", plot.kind),
                plot.message().to_owned(),
                Some(source_path),
            ),
        })
}

fn count_records(document: &SchematicPlotDocumentA0, page: &mut PageReport) {
    let Ok(value) = serde_json::to_value(document) else {
        return;
    };
    for record in value["records"].as_array().into_iter().flatten() {
        if let Some(kind) = record["kind"].as_str() {
            *page.records.entry(kind.to_owned()).or_default() += 1;
            if record["operations"].as_array().is_some_and(Vec::is_empty) {
                *page.empty.entry(kind.to_owned()).or_default() += 1;
            }
        }
    }
}

fn svg_stage(
    document: &SchematicPlotDocumentA0,
    source_path: &str,
) -> Result<SvgArtifact, Outcome> {
    let viewport = SvgViewport {
        min_x_nm: 0,
        min_y_nm: 0,
        width_nm: u64::try_from(document.canvas.width_nm.get()).unwrap_or(0),
        height_nm: u64::try_from(document.canvas.height_nm.get()).unwrap_or(0),
    };
    let context = SvgRenderContextA1::default()
        .validate()
        .map_err(|error| Outcome::error("svg_context", error.to_string(), None))?;
    kicad_monkey_svg::render_schematic_svg(document, ViewportPolicy::Explicit(viewport), &context)
        .map_err(|error| {
            Outcome::error(
                "svg",
                format!("{:?}: {}", error.kind(), error.message()),
                Some(source_path),
            )
        })
}

/// Top-level source form heads and the plot record kind each one draws as.
const FORM_RECORDS: [(&str, &str); 22] = [
    ("symbol", "symbol_instance"),
    ("wire", "wire"),
    ("bus", "bus"),
    ("bus_entry", "bus_entry"),
    ("junction", "junction"),
    ("no_connect", "no_connect"),
    ("label", "label"),
    ("global_label", "global_label"),
    ("hierarchical_label", "hierarchical_label"),
    ("netclass_flag", "netclass_flag"),
    ("directive_label", "netclass_flag"),
    ("text", "text"),
    ("text_box", "text_box"),
    ("polyline", "graphic_polyline"),
    ("arc", "graphic_arc"),
    ("circle", "graphic_circle"),
    ("rectangle", "graphic_rectangle"),
    ("bezier", "graphic_bezier"),
    ("rule_area", "rule_area"),
    ("image", "image"),
    ("table", "table"),
    ("sheet", "sheet"),
];

fn missing_records(
    forms: &BTreeMap<String, usize>,
    records: &BTreeMap<String, usize>,
) -> BTreeMap<String, [usize; 2]> {
    let mut expected = BTreeMap::<&str, usize>::new();
    for (form, record) in FORM_RECORDS {
        *expected.entry(record).or_default() += forms.get(form).copied().unwrap_or(0);
    }
    expected
        .into_iter()
        .filter_map(|(record, count)| {
            let drawn = records.get(record).copied().unwrap_or(0);
            (drawn < count).then(|| (record.to_owned(), [count, drawn]))
        })
        .collect()
}

fn discover(root: &Path) -> Discovered {
    let mut files = Vec::new();
    let mut issues = Vec::new();
    let mut seen = BTreeMap::<PathBuf, Vec<PathBuf>>::new();
    let mut pending = vec![lexical(root)];
    while let Some(path) = pending.pop() {
        if seen.contains_key(&path) {
            continue;
        }
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                issues.push(format!("{}: unreadable: {error}", portable(&path)));
                seen.insert(path, Vec::new());
                continue;
            }
        };
        let mut file = FileReport {
            path: portable(&path),
            parse: Outcome::ok(),
            forms: top_level_forms(&bytes),
        };
        let mut children = Vec::new();
        match parse_definition(&path, &bytes) {
            Ok(definition) => {
                let parent = path.parent().unwrap_or(Path::new("."));
                for sheet in &definition.sheets {
                    let child = lexical(&parent.join(sheet.sheet_file.replace('\\', "/")));
                    if child.is_file() {
                        children.push(child);
                    } else {
                        issues.push(format!(
                            "{}: sheet file {:?} not found",
                            portable(&path),
                            sheet.sheet_file
                        ));
                    }
                }
            }
            Err(outcome) => file.parse = outcome,
        }
        pending.extend(children.iter().rev().cloned());
        seen.insert(path.clone(), children);
        files.push((path, bytes, file));
    }
    let expected_pages = count_occurrences(&lexical(root), &seen, &mut Vec::new());
    Discovered {
        files,
        issues,
        expected_pages,
    }
}

/// Parse one file as KiCad Monkey's strict document parser reads it.
fn parse_definition(path: &Path, bytes: &[u8]) -> Result<SchematicDefinition, Outcome> {
    let shown = portable(path);
    let text = String::from_utf8(bytes.to_vec())
        .map_err(|error| Outcome::error("utf8", error.to_string(), Some(&shown)))?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    match catch_unwind(AssertUnwindSafe(|| {
        SchematicDocument::parse_named_with_definition(name, text)
    })) {
        Ok(Ok((_, definition))) => Ok(definition),
        Ok(Err(error)) => Err(Outcome::error(
            format!("{:?}", error.kind),
            error.message,
            Some(&shown),
        )),
        Err(_) => Err(Outcome::panicked()),
    }
}

/// Occurrences reachable from sheet references, skipping a repeated ancestor.
fn count_occurrences(
    path: &Path,
    children: &BTreeMap<PathBuf, Vec<PathBuf>>,
    stack: &mut Vec<PathBuf>,
) -> usize {
    if stack.iter().any(|ancestor| ancestor == path) {
        return 0;
    }
    stack.push(path.to_path_buf());
    let mut total = 1;
    for child in children.get(path).into_iter().flatten() {
        total += count_occurrences(child, children, stack);
    }
    stack.pop();
    total
}

fn top_level_forms(bytes: &[u8]) -> BTreeMap<String, usize> {
    let mut forms = BTreeMap::new();
    if let Ok(sexpr::Sexp::List(items)) = sexpr::parse_bytes(bytes).as_ref() {
        for item in items.iter().skip(1) {
            if let sexpr::Sexp::List(children) = item
                && let Some(sexpr::Sexp::Atom(head)) = children.first()
            {
                *forms.entry(head.clone()).or_default() += 1;
            }
        }
    }
    forms
}

fn build_bundle(
    root: &RootRequest,
    bundle_root: &Path,
    files: &[(PathBuf, Vec<u8>, FileReport)],
) -> Result<SourceBundle, Outcome> {
    let mut sources = Vec::new();
    let mut buffers = Vec::new();
    let mut push = |path: &Path, kind: SourceKind, bytes: Vec<u8>| {
        sources.push(SourceBundleSource {
            kind,
            path: relative(bundle_root, path),
            slot: SourceSlot(u32::try_from(buffers.len()).unwrap_or(u32::MAX)),
            source_bytes: CanonicalUint64Decimal(bytes.len().to_string()),
        });
        buffers.push(bytes);
    };
    if let Some(project) = &root.project {
        match std::fs::read(project) {
            Ok(bytes) => push(&lexical(project), SourceKind::Project, bytes),
            Err(error) => {
                return Err(Outcome::error(
                    "project_unreadable",
                    error.to_string(),
                    Some(&portable(project)),
                ));
            }
        }
    }
    for (path, bytes, _) in files {
        push(path, SourceKind::Schematic, bytes.clone());
    }
    let manifest = SourceBundleManifestA0 {
        project_path: root
            .project
            .as_deref()
            .map(|path| relative(bundle_root, &lexical(path))),
        root_schematic_path: relative(bundle_root, &lexical(&root.root_schematic)),
        schema: "kicad_monkey.source_bundle_manifest.a0".to_owned(),
        sources,
        type_: "kicad_monkey.source_bundle_manifest".to_owned(),
        version: "a0".to_owned(),
    };
    match catch_unwind(AssertUnwindSafe(|| {
        SourceBundle::from_manifest(manifest, buffers)
    })) {
        Ok(Ok(bundle)) => Ok(bundle),
        Ok(Err(error)) => Err(Outcome::error(
            format!("{:?}", error.kind),
            error.message,
            error.source_path.as_deref(),
        )),
        Err(_) => Err(Outcome::panicked()),
    }
}

fn lexical(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other.as_os_str()),
        }
    }
    result
}

fn common_directory(paths: &[PathBuf]) -> PathBuf {
    let mut common: Option<Vec<Component<'_>>> = None;
    for path in paths {
        let parent = path
            .parent()
            .unwrap_or(path)
            .components()
            .collect::<Vec<_>>();
        common = Some(match common {
            None => parent,
            Some(prefix) => prefix
                .into_iter()
                .zip(parent)
                .take_while(|(left, right)| left == right)
                .map(|(left, _)| left)
                .collect(),
        });
    }
    common
        .unwrap_or_default()
        .into_iter()
        .map(|component| component.as_os_str())
        .collect()
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .map(portable)
        .unwrap_or_else(|_| portable(path))
}

fn portable(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn safe_name(id: &str) -> String {
    id.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect()
}

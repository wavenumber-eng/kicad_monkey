//! `.kicad_pro` JSON source model and exact owned writer.

mod fabrication_rules;
pub(crate) mod json_preflight;
pub use fabrication_rules::ProjectFabricationRules;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fmt::{Display, Formatter};
use std::io::{Read, Write};

use json_preflight::preflight_json_structure;

/// Stack-safety bound on JSON nesting. serde_json builds, clones, serializes
/// and drops `Value` recursively, so deeper input could overflow the stack.
/// A project file that exceeds it is unreadable; the schematic still loads.
pub const PROJECT_MAX_JSON_DEPTH: usize = 512;

/// The root sheet's name when nothing names it: KiCad's untranslated
/// `_( "Root" )` (eeschema/eeschema_helpers.cpp:194), as kicad-cli prints it.
pub const ROOT_SHEET_DEFAULT_NAME: &str = "Root";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectErrorKind {
    InvalidUtf8,
    InvalidJson,
    RootNotObject,
    ResourceLimit,
    InvalidPath,
    Conflict,
    Io,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectError {
    pub kind: ProjectErrorKind,
    pub message: String,
}

impl ProjectError {
    fn new(kind: ProjectErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl Display for ProjectError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.message)
    }
}

impl std::error::Error for ProjectError {}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ProjectVariant {
    pub name: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ProjectBusAlias {
    pub name: String,
    pub members: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProjectNetClass {
    pub name: String,
    pub description: String,
    pub track_width: Option<f64>,
    pub clearance: Option<f64>,
    pub diff_pair_gap: Option<f64>,
    pub diff_pair_width: Option<f64>,
    pub diff_pair_via_gap: Option<f64>,
    pub via_diameter: Option<f64>,
    pub via_drill: Option<f64>,
    pub microvia_diameter: Option<f64>,
    pub microvia_drill: Option<f64>,
    pub bus_width: Option<f64>,
    pub wire_width: Option<f64>,
    pub pcb_color: String,
    pub schematic_color: String,
    pub line_style: Option<i64>,
    pub priority: Option<i64>,
    pub tuning_profile: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ProjectNetClassPattern {
    pub pattern: String,
    pub netclass_name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProjectNetSettings {
    pub classes: Vec<ProjectNetClass>,
    pub assignments: Vec<(String, Vec<String>)>,
    pub patterns: Vec<ProjectNetClassPattern>,
    pub colors: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProjectDiffPairDimensions {
    pub width: Option<f64>,
    pub gap: Option<f64>,
    pub via_gap: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProjectTuningDefaults {
    pub spacing: Option<f64>,
    pub min_amplitude: Option<f64>,
    pub max_amplitude: Option<f64>,
    pub corner_style: Option<i64>,
    pub corner_radius_percentage: Option<i64>,
    pub single_sided: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProjectTuningSettings {
    pub diff_pair_defaults: ProjectTuningDefaults,
    pub diff_pair_skew_defaults: ProjectTuningDefaults,
    pub single_track_defaults: ProjectTuningDefaults,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProjectBoardDesignSettings {
    pub diff_pair_dimensions: Vec<ProjectDiffPairDimensions>,
    pub tuning: ProjectTuningSettings,
}

#[derive(Clone, Copy, Debug)]
pub struct ProjectView<'a> {
    root: &'a Map<String, Value>,
}

impl<'a> ProjectView<'a> {
    #[must_use]
    pub const fn raw(&self) -> &'a Map<String, Value> {
        self.root
    }

    /// Exact selected schematic worksheet locator; an absent/empty value selects the default.
    /// The caller resolves a relative locator against the explicitly selected project directory.
    pub fn schematic_worksheet_path(&self) -> Result<Option<&'a str>, ProjectError> {
        let Some(value) = path(self.root, &["schematic", "page_layout_descr_file"]) else {
            return Ok(None);
        };
        let value = value.as_str().ok_or_else(|| {
            ProjectError::new(
                ProjectErrorKind::InvalidPath,
                "schematic.page_layout_descr_file must be a string",
            )
        })?;
        Ok((!value.is_empty()).then_some(value))
    }

    pub fn text_variables(&self) -> Result<Vec<(String, String)>, ProjectError> {
        let Some(values) = self.root.get("text_variables").and_then(Value::as_object) else {
            return Ok(Vec::new());
        };
        Ok(values
            .iter()
            .map(|(name, value)| (name.clone(), project_string(value)))
            .collect())
    }

    /// Return KiCad's schematic drawing settings in the units consumed by the
    /// typed plotter. Project line thickness is stored in mils.
    #[must_use]
    pub fn schematic_drawing_settings(&self) -> crate::SchematicDrawingSettings {
        const MIN_PLOT_PEN_WIDTH_NM: i64 = 84_700;
        let defaults = crate::SchematicDrawingSettings::default();
        let drawing = path(self.root, &["schematic", "drawing"]).and_then(Value::as_object);
        let text_offset_ratio = drawing
            .and_then(|value| value.get("text_offset_ratio"))
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && *value >= 0.0)
            .unwrap_or(defaults.text_offset_ratio);
        let default_line_width_nm = drawing
            .and_then(|value| value.get("default_line_thickness"))
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && *value >= 0.0)
            .map(|mils| (mils * 25_400.0).round_ties_even() as i64)
            .map_or(defaults.default_line_width_nm, |value| {
                value.max(MIN_PLOT_PEN_WIDTH_NM)
            });
        crate::SchematicDrawingSettings {
            text_offset_ratio,
            default_line_width_nm,
        }
    }

    /// The diameter KiCad draws a junction whose own diameter is zero
    /// (`SCHEMATIC_SETTINGS::GetJunctionSize`): the Default net class's wire
    /// width (6 mil unless the project sets one) times the multiplier
    /// `junction_size_choice` selects (None, Smallest, Small, Default, Large,
    /// Largest), rounded to KiCad's 100 nm unit, nanometres.
    #[must_use]
    pub fn schematic_junction_diameter_nm(&self) -> i64 {
        const MULTIPLIERS: [f64; 6] = [0.0, 1.7, 4.0, 6.0, 9.0, 12.0];
        const DEFAULT_CHOICE: usize = 3;
        const DEFAULT_WIRE_MILS: f64 = 6.0;
        let drawing = path(self.root, &["schematic", "drawing"]).and_then(Value::as_object);
        let choice = drawing
            .and_then(|value| value.get("junction_size_choice"))
            .and_then(Value::as_u64)
            .and_then(|choice| usize::try_from(choice).ok())
            .filter(|choice| *choice < MULTIPLIERS.len())
            .unwrap_or(DEFAULT_CHOICE);
        let wire_mils = self
            .net_settings()
            .ok()
            .and_then(|settings| settings.classes.into_iter().find(|c| c.name == "Default"))
            .and_then(|class| class.wire_width)
            .filter(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(DEFAULT_WIRE_MILS);
        let wire_iu = (wire_mils * 254.0).round();
        (wire_iu * MULTIPLIERS[choice]).round() as i64 * 100
    }

    /// `schematic.top_level_sheets`: each entry's `(filename, name)`, in order.
    /// A field that is not a string reads as empty.
    #[must_use]
    pub fn top_level_sheets(&self) -> Vec<(String, String)> {
        let text = |value: &Map<String, Value>, field: &str| {
            value
                .get(field)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        path(self.root, &["schematic", "top_level_sheets"])
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .filter_map(Value::as_object)
            .map(|value| (text(value, "filename"), text(value, "name")))
            .collect()
    }

    /// The name KiCad 10.0.8 gives the root sheet when it loads
    /// `root_schematic_file` (a `/`-separated path relative to the project
    /// directory) with this project, as `${SHEETNAME}` shows it.
    ///
    /// `PROJECT_FILE::LoadFromFile` (common/project/project_file.cpp:692-755)
    /// gives a project without top-level sheets one entry named for the
    /// project, `<project_name>.kicad_sch`, and points an entry whose file is
    /// missing at that file. `EESCHEMA_HELPERS::LoadSchematic`
    /// (eeschema/eeschema_helpers.cpp:140-196) then takes the name of the
    /// entry for the loaded file. With one entry, an empty name or no matching
    /// entry gives "Root"; with several, the entry's name is kept as it is.
    /// Without a project the name is "Root" (see [`ROOT_SHEET_DEFAULT_NAME`]).
    #[must_use]
    pub fn root_sheet_name(
        &self,
        project_name: &str,
        root_schematic_file: &str,
        file_exists: impl Fn(&str) -> bool,
    ) -> String {
        let project_file = format!("{project_name}.kicad_sch");
        let mut sheets = self.top_level_sheets();
        if sheets.is_empty() {
            sheets.push((project_file.clone(), project_name.to_owned()));
        }
        for (filename, name) in &mut sheets {
            if !file_exists(&normalized_sheet_file(filename)) && file_exists(&project_file) {
                filename.clone_from(&project_file);
                name.clear();
                name.push_str(project_name);
            }
        }
        let root = normalized_sheet_file(root_schematic_file);
        let named = sheets
            .iter()
            .find(|(filename, _)| normalized_sheet_file(filename) == root);
        match named {
            Some((_, name)) if sheets.len() > 1 => name.clone(),
            Some((_, name)) if !name.is_empty() => name.clone(),
            _ => ROOT_SHEET_DEFAULT_NAME.to_owned(),
        }
    }

    pub fn variants(&self) -> Result<Vec<ProjectVariant>, ProjectError> {
        let values = path(self.root, &["schematic", "variants"])
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        Ok(values
            .iter()
            .filter_map(Value::as_object)
            .map(|value| ProjectVariant {
                name: object_string(value, "name"),
                description: match value.get("description") {
                    None | Some(Value::Null) => None,
                    Some(value) => Some(project_string(value)),
                },
            })
            .collect())
    }
    pub fn bus_aliases(&self) -> Result<Vec<ProjectBusAlias>, ProjectError> {
        let Some(values) =
            path(self.root, &["schematic", "bus_aliases"]).and_then(Value::as_object)
        else {
            return Ok(Vec::new());
        };
        let mut aliases = Vec::<ProjectBusAlias>::new();
        for (raw_name, raw_members) in values {
            let Some(raw_members) = raw_members.as_array() else {
                continue;
            };
            let name = raw_name.trim();
            if name.is_empty() {
                continue;
            }
            let mut members = Vec::new();
            for raw_member in raw_members {
                let Some(raw_member) = raw_member.as_str() else {
                    continue;
                };
                let member = raw_member.trim();
                if member.is_empty() {
                    continue;
                }
                members.push(member.to_owned());
            }
            if let Some(position) = aliases.iter().position(|alias| alias.name == name) {
                aliases.remove(position);
            }
            aliases.push(ProjectBusAlias {
                name: name.to_owned(),
                members,
            });
        }
        Ok(aliases)
    }
    pub fn net_settings(&self) -> Result<ProjectNetSettings, ProjectError> {
        let settings = self.root.get("net_settings").and_then(Value::as_object);
        Ok(ProjectNetSettings {
            classes: net_classes(settings),
            assignments: net_assignments(settings),
            patterns: net_patterns(settings),
            colors: net_colors(settings),
        })
    }

    pub fn board_design_settings(&self) -> Result<ProjectBoardDesignSettings, ProjectError> {
        let settings = path(self.root, &["board", "design_settings"]).and_then(Value::as_object);
        let dimensions = settings
            .and_then(|value| value.get("diff_pair_dimensions"))
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        let diff_pair_dimensions = dimensions
            .iter()
            .filter_map(Value::as_object)
            .map(|value| ProjectDiffPairDimensions {
                width: optional_number(value, "width"),
                gap: optional_number(value, "gap"),
                via_gap: optional_number(value, "via_gap"),
            })
            .collect();
        let tuning = settings
            .and_then(|value| value.get("tuning_pattern_settings"))
            .and_then(Value::as_object);
        Ok(ProjectBoardDesignSettings {
            diff_pair_dimensions,
            tuning: ProjectTuningSettings {
                diff_pair_defaults: tuning_defaults(tuning, "diff_pair_defaults"),
                diff_pair_skew_defaults: tuning_defaults(tuning, "diff_pair_skew_defaults"),
                single_track_defaults: tuning_defaults(tuning, "single_track_defaults"),
            },
        })
    }

    #[must_use]
    pub fn get_path(&self, dotted_path: &str) -> Option<&'a Value> {
        let mut parts = dotted_path.split('.');
        let first = parts.next()?;
        if first.is_empty() {
            return None;
        }
        let mut value = self.root.get(first)?;
        for part in parts {
            value = value.as_object()?.get(part)?;
        }
        Some(value)
    }
}

#[derive(Clone, Debug)]
pub struct ProjectDocument {
    source: String,
    root: Map<String, Value>,
}

impl ProjectDocument {
    pub fn parse(source: String) -> Result<Self, ProjectError> {
        preflight_json_structure(&source)?;
        let value = deserialize_project(&source)?;
        let Value::Object(root) = value else {
            return Err(ProjectError::new(
                ProjectErrorKind::RootNotObject,
                ".kicad_pro root must be a JSON object",
            ));
        };
        Ok(Self { source, root })
    }

    pub fn from_reader(mut reader: impl Read) -> Result<Self, ProjectError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).map_err(io_error)?;
        let source = String::from_utf8(bytes).map_err(|error| {
            ProjectError::new(
                ProjectErrorKind::InvalidUtf8,
                format!(
                    "project source is not UTF-8 at byte {}",
                    error.utf8_error().valid_up_to()
                ),
            )
        })?;
        Self::parse(source)
    }

    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    #[must_use]
    pub const fn view(&self) -> ProjectView<'_> {
        ProjectView { root: &self.root }
    }

    pub fn write_to(&self, mut writer: impl Write) -> Result<(), ProjectError> {
        writer.write_all(self.source.as_bytes()).map_err(io_error)
    }

    pub fn canonical_text(&self) -> Result<String, ProjectError> {
        serialize_project(&self.root)
    }

    pub fn set_text_variable(&mut self, name: &str, value: &str) -> Result<bool, ProjectError> {
        let mut root = self.root.clone();
        let text_variables = object_field(&mut root, "text_variables", true)?;
        if text_variables.get(name).and_then(Value::as_str) == Some(value) {
            return Ok(false);
        }
        text_variables.insert(name.to_owned(), Value::String(value.to_owned()));
        self.commit(root)
    }

    pub fn remove_text_variable(&mut self, name: &str) -> Result<bool, ProjectError> {
        let mut root = self.root.clone();
        let Some(value) = root.get_mut("text_variables") else {
            return Ok(false);
        };
        let Some(values) = value.as_object_mut() else {
            return Ok(false);
        };
        if values.shift_remove(name).is_none() {
            return Ok(false);
        }
        self.commit(root)
    }

    pub fn add_variant(
        &mut self,
        name: &str,
        description: Option<&str>,
    ) -> Result<ProjectVariant, ProjectError> {
        if name.is_empty() {
            return Err(conflict_error("project variant name must not be empty"));
        }
        let mut root = self.root.clone();
        let variants = variants_mut(&mut root, true)?;
        if variants.iter().any(|value| {
            value
                .as_object()
                .and_then(|value| value.get("name"))
                .and_then(Value::as_str)
                == Some(name)
        }) {
            return Err(conflict_error("project variant already exists"));
        }
        let mut entry = Map::new();
        entry.insert("name".to_owned(), Value::String(name.to_owned()));
        if let Some(description) = description {
            entry.insert(
                "description".to_owned(),
                Value::String(description.to_owned()),
            );
        }
        variants.push(Value::Object(entry));
        self.commit(root)?;
        Ok(ProjectVariant {
            name: name.to_owned(),
            description: description.map(str::to_owned),
        })
    }

    pub fn remove_variant(&mut self, name: &str) -> Result<Option<ProjectVariant>, ProjectError> {
        if !variant_exists(&self.root, name)? {
            return Ok(None);
        }
        let mut root = self.root.clone();
        let variants = variants_mut(&mut root, false)?;
        let Some(index) = variants.iter().position(|value| {
            value
                .as_object()
                .and_then(|value| value.get("name"))
                .and_then(Value::as_str)
                == Some(name)
        }) else {
            return Ok(None);
        };
        let removed = variant_from_value(&variants.remove(index));
        self.commit(root)?;
        Ok(removed)
    }

    pub fn rename_variant(&mut self, old_name: &str, new_name: &str) -> Result<bool, ProjectError> {
        if new_name.is_empty() {
            return Err(conflict_error("project variant name must not be empty"));
        }
        if variant_exists(&self.root, new_name)? {
            return Err(conflict_error("project variant already exists"));
        }
        if !variant_exists(&self.root, old_name)? {
            return Ok(false);
        }
        let mut root = self.root.clone();
        let variants = variants_mut(&mut root, false)?;
        let Some(entry) = variants.iter_mut().find_map(|value| {
            let object = value.as_object_mut()?;
            (object.get("name").and_then(Value::as_str) == Some(old_name)).then_some(object)
        }) else {
            return Ok(false);
        };
        entry.insert("name".to_owned(), Value::String(new_name.to_owned()));
        self.commit(root)
    }

    pub fn set_path(&mut self, dotted_path: &str, value: Value) -> Result<bool, ProjectError> {
        let parts = valid_path_parts(dotted_path)?;
        let mut root = self.root.clone();
        let mut current = &mut root;
        for part in &parts[..parts.len() - 1] {
            if !current.contains_key(*part) {
                current.insert((*part).to_owned(), Value::Object(Map::new()));
            }
            current = current
                .get_mut(*part)
                .and_then(Value::as_object_mut)
                .ok_or_else(|| conflict_error("project path crosses a non-object value"))?;
        }
        let final_part = parts[parts.len() - 1];
        if current.get(final_part) == Some(&value) {
            return Ok(false);
        }
        current.insert(final_part.to_owned(), value);
        self.commit(root)
    }

    fn commit(&mut self, root: Map<String, Value>) -> Result<bool, ProjectError> {
        let candidate = serialize_project(&root)?;
        let parsed = Self::parse(candidate)?;
        validate_promoted(&parsed)?;
        self.source = parsed.source;
        self.root = parsed.root;
        Ok(true)
    }
}

fn net_classes(settings: Option<&Map<String, Value>>) -> Vec<ProjectNetClass> {
    array_field(settings, "classes")
        .iter()
        .filter_map(Value::as_object)
        .map(|value| ProjectNetClass {
            name: object_string(value, "name"),
            description: object_string(value, "description"),
            track_width: optional_number(value, "track_width"),
            clearance: optional_number(value, "clearance"),
            diff_pair_gap: optional_number(value, "diff_pair_gap"),
            diff_pair_width: optional_number(value, "diff_pair_width"),
            diff_pair_via_gap: optional_number(value, "diff_pair_via_gap"),
            via_diameter: optional_number(value, "via_diameter"),
            via_drill: optional_number(value, "via_drill"),
            microvia_diameter: optional_number(value, "microvia_diameter"),
            microvia_drill: optional_number(value, "microvia_drill"),
            bus_width: optional_number(value, "bus_width"),
            wire_width: optional_number(value, "wire_width"),
            pcb_color: object_string(value, "pcb_color"),
            schematic_color: object_string(value, "schematic_color"),
            line_style: optional_integer(value, "line_style"),
            priority: optional_integer(value, "priority"),
            tuning_profile: object_string(value, "tuning_profile"),
        })
        .collect()
}

fn validate_promoted(document: &ProjectDocument) -> Result<(), ProjectError> {
    let view = document.view();
    view.text_variables()?;
    view.variants()?;
    view.bus_aliases()?;
    view.net_settings()?;
    view.board_design_settings()?;
    Ok(())
}

fn net_assignments(settings: Option<&Map<String, Value>>) -> Vec<(String, Vec<String>)> {
    let Some(values) = settings
        .and_then(|value| value.get("netclass_assignments"))
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    values
        .iter()
        .map(|(name, classes)| {
            let typed = classes
                .as_array()
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .map(project_string)
                .filter(|class| !class.is_empty())
                .collect();
            (name.clone(), typed)
        })
        .collect()
}

fn net_patterns(settings: Option<&Map<String, Value>>) -> Vec<ProjectNetClassPattern> {
    array_field(settings, "netclass_patterns")
        .iter()
        .filter_map(Value::as_object)
        .map(|value| ProjectNetClassPattern {
            pattern: object_string(value, "pattern"),
            netclass_name: object_string(value, "netclass"),
        })
        .collect()
}

fn net_colors(settings: Option<&Map<String, Value>>) -> Vec<(String, String)> {
    let Some(values) = settings
        .and_then(|value| value.get("net_colors"))
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    values
        .iter()
        .map(|(name, value)| (name.clone(), project_string(value)))
        .collect()
}

fn tuning_defaults(settings: Option<&Map<String, Value>>, field: &str) -> ProjectTuningDefaults {
    let value = settings
        .and_then(|value| value.get(field))
        .and_then(Value::as_object);
    ProjectTuningDefaults {
        spacing: value.and_then(|value| optional_number(value, "spacing")),
        min_amplitude: value.and_then(|value| optional_number(value, "min_amplitude")),
        max_amplitude: value.and_then(|value| optional_number(value, "max_amplitude")),
        corner_style: value.and_then(|value| optional_integer(value, "corner_style")),
        corner_radius_percentage: value
            .and_then(|value| optional_integer(value, "corner_radius_percentage")),
        single_sided: value
            .and_then(|value| value.get("single_sided"))
            .and_then(Value::as_bool),
    }
}

fn variants_mut(
    root: &mut Map<String, Value>,
    create: bool,
) -> Result<&mut Vec<Value>, ProjectError> {
    let schematic = object_field(root, "schematic", create)?;
    if create && !schematic.contains_key("variants") {
        schematic.insert("variants".to_owned(), Value::Array(Vec::new()));
    }
    schematic
        .get_mut("variants")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| conflict_error("project schematic.variants field must be a JSON array"))
}

fn variant_exists(root: &Map<String, Value>, name: &str) -> Result<bool, ProjectError> {
    let Some(value) = path(root, &["schematic", "variants"]) else {
        return Ok(false);
    };
    if value.is_null() {
        return Ok(false);
    }
    let values = value
        .as_array()
        .ok_or_else(|| conflict_error("project schematic.variants field must be a JSON array"))?;
    Ok(values.iter().any(|value| {
        value
            .as_object()
            .and_then(|value| value.get("name"))
            .and_then(Value::as_str)
            == Some(name)
    }))
}

fn object_field<'a>(
    root: &'a mut Map<String, Value>,
    field: &str,
    create: bool,
) -> Result<&'a mut Map<String, Value>, ProjectError> {
    if create && !root.contains_key(field) {
        root.insert(field.to_owned(), Value::Object(Map::new()));
    }
    root.get_mut(field)
        .and_then(Value::as_object_mut)
        .ok_or_else(|| conflict_error("project field must be a JSON object"))
}

fn variant_from_value(value: &Value) -> Option<ProjectVariant> {
    let value = value.as_object()?;
    Some(ProjectVariant {
        name: object_string(value, "name"),
        description: match value.get("description") {
            None | Some(Value::Null) => None,
            Some(value) => Some(project_string(value)),
        },
    })
}

fn deserialize_project(source: &str) -> Result<Value, ProjectError> {
    let mut deserializer = serde_json::Deserializer::from_str(source);
    // The iterative preflight has already enforced the caller limit and the
    // library hard cap, so Serde's lower implicit recursion ceiling must not
    // replace the public resource contract.
    deserializer.disable_recursion_limit();
    let value = Value::deserialize(&mut deserializer).map_err(json_error)?;
    deserializer.end().map_err(json_error)?;
    Ok(value)
}

fn json_error(error: serde_json::Error) -> ProjectError {
    ProjectError::new(ProjectErrorKind::InvalidJson, error.to_string())
}

fn serialize_project(root: &Map<String, Value>) -> Result<String, ProjectError> {
    let mut bytes = Vec::new();
    let mut serializer = serde_json::Serializer::with_formatter(
        &mut bytes,
        serde_json::ser::PrettyFormatter::with_indent(b"  "),
    );
    root.serialize(&mut serializer)
        .map_err(|error| ProjectError::new(ProjectErrorKind::InvalidJson, error.to_string()))?;
    bytes.push(b'\n');
    String::from_utf8(bytes).map_err(|_| {
        ProjectError::new(
            ProjectErrorKind::InvalidUtf8,
            "serialized project output is not UTF-8",
        )
    })
}

/// A top-level sheet file as `wxFileName` compares it once made absolute
/// against the project directory: `/`-separated, without `./` segments.
fn normalized_sheet_file(path: &str) -> String {
    path.replace('\\', "/")
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect::<Vec<_>>()
        .join("/")
}

fn path<'a>(root: &'a Map<String, Value>, parts: &[&str]) -> Option<&'a Value> {
    let mut value = root.get(*parts.first()?)?;
    for part in &parts[1..] {
        value = value.as_object()?.get(*part)?;
    }
    Some(value)
}

fn array_field<'a>(settings: Option<&'a Map<String, Value>>, field: &str) -> &'a [Value] {
    settings
        .and_then(|value| value.get(field))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn optional_number(value: &Map<String, Value>, field: &str) -> Option<f64> {
    value.get(field).and_then(Value::as_f64)
}

fn optional_integer(value: &Map<String, Value>, field: &str) -> Option<i64> {
    value.get(field).and_then(Value::as_i64)
}

fn object_string(value: &Map<String, Value>, field: &str) -> String {
    value.get(field).map_or_else(String::new, project_string)
}

fn project_string(value: &Value) -> String {
    match value {
        Value::Null | Value::Bool(false) => String::new(),
        Value::String(value) => value.clone(),
        Value::Number(value) if value.as_f64() == Some(0.0) => String::new(),
        _ => value.to_string(),
    }
}

fn valid_path_parts(dotted_path: &str) -> Result<Vec<&str>, ProjectError> {
    let parts = dotted_path.split('.').collect::<Vec<_>>();
    if parts.is_empty() || parts.iter().any(|part| part.is_empty()) {
        return Err(ProjectError::new(
            ProjectErrorKind::InvalidPath,
            "project dotted path must contain only nonempty components",
        ));
    }
    Ok(parts)
}

fn limit_error(message: impl Into<String>) -> ProjectError {
    ProjectError::new(ProjectErrorKind::ResourceLimit, message)
}

fn conflict_error(message: impl Into<String>) -> ProjectError {
    ProjectError::new(ProjectErrorKind::Conflict, message)
}

fn io_error(error: std::io::Error) -> ProjectError {
    ProjectError::new(ProjectErrorKind::Io, format!("project I/O failed: {error}"))
}

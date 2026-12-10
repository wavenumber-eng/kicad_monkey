use super::*;

impl Validation {
    pub(super) fn footprint(
        &mut self,
        footprint: &AuthoredFootprint,
        board_nets: Option<&BTreeMap<i64, String>>,
        board_layers: Option<&BTreeMap<String, String>>,
        occurrence: Option<&AuthoredFootprintOccurrence>,
    ) -> Result<(), Error> {
        self.footprint_header(footprint, occurrence.is_some())?;
        let mut property_names = BTreeSet::new();
        let variables = BoardTextVariables::from_entries(
            footprint
                .scalar_properties
                .iter()
                .map(|property| (&property.name, &property.value))
                .chain(
                    footprint
                        .properties
                        .iter()
                        .map(|property| (&property.name, &property.value)),
                ),
        );
        for property in &footprint.scalar_properties {
            self.text(&property.name)?;
            self.text(&property.value)?;
            if property.name.is_empty() {
                return Err(invalid("footprint scalar property name must be nonempty"));
            }
            if !property_names.insert(property.name.as_str()) {
                return Err(invalid(format!(
                    "duplicate footprint property name {:?} in one owner",
                    property.name
                )));
            }
        }
        for property in &footprint.properties {
            if !property_names.insert(property.name.as_str()) {
                return Err(invalid(format!(
                    "duplicate footprint property name {:?} in one owner",
                    property.name
                )));
            }
            self.footprint_property(property, board_layers, &variables)?;
        }
        for text in &footprint.texts {
            self.footprint_text(text, board_layers, &variables)?;
        }
        for text_box in &footprint.text_boxes {
            if board_layers.is_none() && text_box.locked {
                return Err(invalid(
                    "standalone footprint text-box locking is discarded by KiCad 10",
                ));
            }
            self.text_box(text_box, board_layers, Some(&variables), occurrence)?;
        }
        for barcode in &footprint.barcodes {
            self.barcode(barcode, board_layers, true)?;
        }
        for graphic in &footprint.graphics {
            self.graphic(graphic, board_nets, board_layers, true)?;
        }
        for pad in &footprint.pads {
            self.pad(pad, board_nets, board_layers)?;
        }
        for area in &footprint.rule_areas {
            self.rule_area(area, board_layers)?;
        }
        for class in &footprint.component_classes {
            self.text(class)?;
            if class.is_empty() {
                return Err(invalid("footprint component class names must be nonempty"));
            }
        }
        require_unique_strings(&footprint.component_classes, "footprint component classes")?;
        if footprint.extruded_models.len() > 1 {
            return Err(invalid(
                "KiCad 11 loads at most one procedural extruded 3D body per footprint",
            ));
        }
        for model in &footprint.extruded_models {
            self.extruded_model(model, board_layers)?;
        }
        for model in &footprint.models {
            self.model(model)?;
        }
        for constraint in &footprint.constraints {
            self.constraint(constraint)?;
        }
        self.custom_properties(&footprint.custom_properties)?;
        self.resources(&footprint.embedded_files)
    }

    pub(super) fn occurrence(
        &mut self,
        occurrence: &AuthoredFootprintOccurrence,
        board_nets: Option<&BTreeMap<i64, String>>,
        board_layers: Option<&BTreeMap<String, String>>,
    ) -> Result<(), Error> {
        self.object()?;
        self.text(&occurrence.layer)?;
        require_footprint_root_layer(&occurrence.layer, board_layers)?;
        self.point(occurrence.at)?;
        finite(occurrence.angle_degrees, "footprint occurrence angle")?;
        self.occurrence_scale(occurrence)?;
        for (label, value) in [
            ("path", &occurrence.placement_path),
            ("sheetname", &occurrence.placement_sheet_name),
            ("sheetfile", &occurrence.placement_sheet_file),
        ] {
            if let Some(value) = value {
                self.text(value)?;
                if value.is_empty() {
                    return Err(invalid(format!(
                        "empty footprint {label} is discarded by KiCad"
                    )));
                }
            }
        }
        if let Some(path) = &occurrence.placement_path {
            let valid = path
                .strip_prefix('/')
                .is_some_and(|tail| !tail.is_empty() && tail.split('/').all(is_uuid));
            if !valid {
                return Err(invalid(
                    "footprint path requires slash-separated UUIDs with a leading slash",
                ));
            }
        }
        if self.version < KICAD_SOURCE_VERSION_2026_10_31
            && occurrence.angle_degrees.rem_euclid(360.0) != 0.0
            && !occurrence.footprint.text_boxes.is_empty()
        {
            return Err(invalid(
                "rotated embedded-footprint text boxes are rejected because KiCad 10 corrupts both polygon and start/end geometry across saves",
            ));
        }
        self.identity(&occurrence.uuid, "footprint")?;
        self.footprint(
            &occurrence.footprint,
            board_nets,
            board_layers,
            Some(occurrence),
        )?;
        validate_occurrence_derived_coordinates(occurrence)
    }

    /// A board's footprint may have no name (pcbnew saves `(footprint ""`
    /// for one placed without a library link, JumperlessV5r7's seven); a
    /// standalone footprint file is named.
    fn footprint_header(
        &mut self,
        footprint: &AuthoredFootprint,
        placed: bool,
    ) -> Result<(), Error> {
        self.object()?;
        self.text(&footprint.name)?;
        if footprint.name.is_empty() && !placed {
            return Err(invalid("footprint name must be nonempty"));
        }
        for value in [&footprint.description, &footprint.tags]
            .into_iter()
            .flatten()
        {
            self.text(value)?;
        }
        if let Some(height) = footprint.height_mm {
            self.require_min_version(KICAD_SOURCE_VERSION_2026_10_31, "footprint height")?;
            positive(height, "footprint height")?;
        }
        for attribute in &footprint.attributes {
            self.object()?;
            self.text(attribute)?;
            let allowed: &[&str] = if self.version >= KICAD_SOURCE_VERSION_2026_10_31 {
                &[
                    "through_hole",
                    "smd",
                    "board_only",
                    "exclude_from_pos_files",
                    "exclude_from_bom",
                    "exclude_from_sim",
                    "dnp",
                    "allow_missing_courtyard",
                    "allow_soldermask_bridges",
                ]
            } else if self.version >= KICAD_SOURCE_VERSION_2026_02_06 {
                &[
                    "through_hole",
                    "smd",
                    "board_only",
                    "exclude_from_pos_files",
                    "exclude_from_bom",
                    "dnp",
                    "allow_missing_courtyard",
                    "allow_soldermask_bridges",
                ]
            } else {
                &[
                    "through_hole",
                    "smd",
                    "board_only",
                    "exclude_from_pos_files",
                    "exclude_from_bom",
                    "dnp",
                ]
            };
            supported_token(attribute, "footprint attribute", allowed)?;
        }
        optional_finite(
            footprint.solder_mask_margin_mm,
            "footprint solder-mask margin",
        )?;
        optional_finite(
            footprint.solder_paste_margin_mm,
            "footprint solder-paste margin",
        )?;
        optional_finite(
            footprint.solder_paste_margin_ratio,
            "footprint solder-paste margin ratio",
        )?;
        optional_nonnegative(footprint.clearance_mm, "footprint clearance")?;
        self.pad_groups(&footprint.net_tie_pad_groups, "net-tie", true)?;
        self.pad_groups(&footprint.jumper_pad_groups, "jumper", false)
    }

    /// A pad group reads back as written: it names at least one pad, and no
    /// name is empty. A net-tie group is one comma-separated string that the
    /// reader splits and trims, so its names hold no comma and no outer
    /// whitespace.
    fn pad_groups(
        &mut self,
        groups: &[Vec<String>],
        kind: &str,
        comma_separated: bool,
    ) -> Result<(), Error> {
        for group in groups {
            self.object()?;
            if group.is_empty() {
                return Err(invalid(format!("{kind} pad group names no pad")));
            }
            for name in group {
                self.text(name)?;
                if name.is_empty() {
                    return Err(invalid(format!(
                        "{kind} pad group names an empty pad number"
                    )));
                }
                if comma_separated && (name.contains(',') || name.trim() != name) {
                    return Err(invalid(format!(
                        "{kind} pad group pad number {name:?} does not survive KiCad's comma-separated group string"
                    )));
                }
            }
        }
        Ok(())
    }
}

//! Source-backed board setup and physical stackup records.

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct PcbSetup {
    /// Direct declaration presence, independent of the effective origin value.
    pub has_aux_axis_origin: bool,
    pub aux_axis_origin: PcbPoint,
    /// Distinguishes an authored zero origin from the absent-origin default.
    pub has_grid_origin: bool,
    pub grid_origin: PcbPoint,
    pub allow_soldermask_bridges_in_footprints: bool,
    pub tenting_front: bool,
    pub tenting_back: bool,
    pub covering_front: bool,
    pub covering_back: bool,
    pub plugging_front: bool,
    pub plugging_back: bool,
    pub capping: bool,
    pub filling: bool,
    pub stackup: Option<PcbStackup>,
    pub drill_symbol_profile: Option<PcbDrillSymbolProfile>,
    pub source_range: Range<usize>,
}

/// One `(assignment (key "...") (mark shape <idx>|letter "<c>"|none) [(descr "...")])`
/// inside `(setup (drill_symbol_profile ...))` (KiCad v11 `20260901`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PcbDrillSymbolAssignment {
    pub key: String,
    pub mark_mode: String,
    pub shape_index: Option<i64>,
    pub letter: Option<String>,
    pub descr: Option<String>,
}

/// Board setup `(drill_symbol_profile ...)` configuration (KiCad v11 `20260901`).
#[derive(Clone, Debug, PartialEq)]
pub struct PcbDrillSymbolProfile {
    pub name: String,
    pub group_by: Vec<String>,
    pub default_marks: String,
    pub size: f64,
    pub width: f64,
    pub freeze_assignments: bool,
    pub assignments: Vec<PcbDrillSymbolAssignment>,
    pub source_range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcbStackup {
    pub layers: Vec<PcbStackupLayer>,
    pub copper_finish: String,
    pub dielectric_constraints: bool,
    pub edge_connector: String,
    pub edge_plating: bool,
    pub source_range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcbStackupLayer {
    pub name: String,
    pub type_name: String,
    /// Direct declaration presence, independent of the effective thickness.
    pub has_thickness: bool,
    pub thickness: f64,
    pub thickness_locked: bool,
    pub material: String,
    pub epsilon_r: Option<f64>,
    pub loss_tangent: Option<f64>,
    pub color: String,
    /// Additional ordered parameter groups introduced by bare `addsublayer`.
    pub sublayers: Vec<PcbStackupSubLayer>,
    pub source_range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcbStackupSubLayer {
    pub has_thickness: bool,
    pub thickness: f64,
    pub thickness_locked: bool,
    pub material: String,
    pub epsilon_r: Option<f64>,
    pub loss_tangent: Option<f64>,
    pub color: String,
    /// Parameter group bytes, including its bare separator when present.
    pub source_range: Range<usize>,
}

impl<'a> PcbView<'a> {
    /// Authored setup tenting flags; absence differs from an explicit `no`.
    /// Existing effective setup defaults remain available through `setup`.
    pub fn setup_tenting(&self) -> Result<Option<PcbFrontBackOptionalBool>, Error> {
        if !self.selection.contains(PcbFamily::Setup) {
            return Err(Error::build(
                ErrorKind::UnexpectedToken,
                "setup tenting requires setup source family",
            ));
        }
        let Some(span) = self.first_top_level("setup") else {
            return Ok(None);
        };
        let children = direct_children(
            self.source,
            span,
            self.limits.max_setup_children,
            self.limits,
        )?;
        let declarations = children
            .iter()
            .filter(|row| row.head.as_deref() == Some("tenting"))
            .collect::<Vec<_>>();
        let mut names = Vec::new();
        // Malformed declared policy is fatal before duplicate capability refusal.
        for tenting in &declarations {
            let flags =
                bounded_scalar_values(self.source, tenting, self.limits.max_via_policy_children)?;
            for token in flags {
                if token.kind != TokenKind::Atom || !matches!(token.lexeme, "front" | "back") {
                    return Err(Error::at(
                        ErrorPhase::Tree,
                        ErrorKind::InvalidBuildValue,
                        "setup tenting requires exact front/back side flags",
                        tenting.start,
                    ));
                }
                names.push(token.lexeme.to_owned());
            }
            for leaf in direct_children(
                self.source,
                tenting,
                self.limits.max_via_policy_children,
                self.limits,
            )? {
                let values =
                    bounded_scalar_values(self.source, &leaf, self.limits.max_via_policy_children)?;
                if !matches!(leaf.head.as_deref(), Some("front" | "back"))
                    || values.len() != 1
                    || values[0].kind != TokenKind::Atom
                    || !matches!(values[0].lexeme, "yes" | "no" | "none")
                    || !direct_children(
                        self.source,
                        &leaf,
                        self.limits.max_via_policy_children,
                        self.limits,
                    )?
                    .is_empty()
                {
                    return Err(Error::at(
                        ErrorPhase::Tree,
                        ErrorKind::InvalidBuildValue,
                        "setup tenting requires exact front/back yes/no/none leaves",
                        leaf.start,
                    ));
                }
                names.push(leaf.head.clone().unwrap());
            }
        }
        let unique = names.iter().collect::<std::collections::HashSet<_>>();
        if declarations.len() > 1 || unique.len() != names.len() {
            return Err(Error::build(
                ErrorKind::UnexpectedToken,
                "duplicate or mixed setup tenting declarations are not qualified",
            ));
        }
        let pair = vias::front_back_optional_bool(self.source, &children, "tenting", self.limits)?;
        let Some(tenting) = declarations.first() else {
            return Ok(None);
        };
        let flags =
            bounded_scalar_values(self.source, tenting, self.limits.max_via_policy_children)?;
        let front = if has_flag(&flags, "front") {
            Some(true)
        } else {
            pair.as_ref().and_then(|row| row.front)
        };
        let back = if has_flag(&flags, "back") {
            Some(true)
        } else {
            pair.as_ref().and_then(|row| row.back)
        };
        Ok(
            (front.is_some() || back.is_some()).then(|| PcbFrontBackOptionalBool {
                front,
                back,
                source_range: tenting.range.clone(),
            }),
        )
    }

    /// Effective KiCad auxiliary datum in CAD coordinates, including the zero default.
    /// An absent declaration/setup does not become authored evidence.
    pub fn effective_auxiliary_origin(&self) -> Result<PcbPoint, Error> {
        if !self.selection.contains(PcbFamily::Setup) {
            return Err(Error::build(
                ErrorKind::InvalidBuildValue,
                "Effective auxiliary origin requires the selected setup family",
            ));
        }
        let Some(setup) = self.first_top_level("setup") else {
            return Ok(PcbPoint { x: 0.0, y: 0.0 });
        };
        let children = direct_children(
            self.source,
            setup,
            self.limits.max_setup_children,
            self.limits,
        )?;
        let Some(declaration) = child(&children, "aux_axis_origin") else {
            return Ok(PcbPoint { x: 0.0, y: 0.0 });
        };
        let [x, y] = exact_finite_values(
            self.source,
            declaration,
            self.limits,
            "aux_axis_origin requires exactly two finite numeric coordinates",
        )?;
        Ok(PcbPoint { x, y })
    }

    pub fn setup(&self) -> Result<Option<PcbSetup>, Error> {
        if !self.selection.contains(PcbFamily::Setup) {
            return Ok(None);
        }
        self.first_top_level("setup")
            .map(|span| setup_from_span(self.source, span, self.limits))
            .transpose()
    }

    /// The authored setup, or KiCad's defaults when the board has no `(setup)`
    /// form: pcbnew loads such a board with its default design settings.
    pub fn effective_setup(&self) -> Result<PcbSetup, Error> {
        if !self.selection.contains(PcbFamily::Setup) {
            return Err(Error::build(
                ErrorKind::InvalidBuildValue,
                "effective setup requires the selected setup family",
            ));
        }
        Ok(self.setup()?.unwrap_or_else(PcbSetup::kicad_default))
    }

    /// The declared board layers, or KiCad's default board layers when the
    /// file has no `(layers)` form, as pcbnew loads and saves such a board.
    /// Default rows have an empty source range.
    pub fn effective_layers(&self) -> Result<Vec<PcbLayer>, Error> {
        if !self.selection.contains(PcbFamily::Layers) || self.first_top_level("layers").is_some() {
            return self.layers().collect();
        }
        Ok(KICAD_DEFAULT_BOARD_LAYERS
            .iter()
            .map(|&(ordinal, name, kind, user_name)| PcbLayer {
                ordinal,
                name: name.into(),
                kind: kind.into(),
                user_name: user_name.map(Into::into),
                source_range: 0..0,
            })
            .collect())
    }
}

/// KiCad's board layers for a file that declares none: what kicad-cli 10.0.5
/// `pcb upgrade` writes for a board with no `(layers)` form, as
/// (ordinal, name, type, user name).
const KICAD_DEFAULT_BOARD_LAYERS: &[(i64, &str, &str, Option<&str>)] = &[
    (0, "F.Cu", "signal", None),
    (2, "B.Cu", "signal", None),
    (9, "F.Adhes", "user", Some("F.Adhesive")),
    (11, "B.Adhes", "user", Some("B.Adhesive")),
    (13, "F.Paste", "user", None),
    (15, "B.Paste", "user", None),
    (5, "F.SilkS", "user", Some("F.Silkscreen")),
    (7, "B.SilkS", "user", Some("B.Silkscreen")),
    (1, "F.Mask", "user", None),
    (3, "B.Mask", "user", None),
    (17, "Dwgs.User", "user", Some("User.Drawings")),
    (19, "Cmts.User", "user", Some("User.Comments")),
    (21, "Eco1.User", "user", Some("User.Eco1")),
    (23, "Eco2.User", "user", Some("User.Eco2")),
    (25, "Edge.Cuts", "user", None),
    (27, "Margin", "user", None),
    (31, "F.CrtYd", "user", Some("F.Courtyard")),
    (29, "B.CrtYd", "user", Some("B.Courtyard")),
    (35, "F.Fab", "user", None),
    (33, "B.Fab", "user", None),
    (39, "User.1", "user", None),
    (41, "User.2", "user", None),
    (43, "User.3", "user", None),
    (45, "User.4", "user", None),
];

impl PcbSetup {
    /// KiCad's design settings for a board with no `(setup)` form, as
    /// kicad-cli 10.0.5 `pcb upgrade` writes them: vias tented on both sides,
    /// no covering, plugging, capping or filling, no origins and no stackup.
    pub fn kicad_default() -> Self {
        Self {
            has_aux_axis_origin: false,
            aux_axis_origin: PcbPoint { x: 0.0, y: 0.0 },
            has_grid_origin: false,
            grid_origin: PcbPoint { x: 0.0, y: 0.0 },
            allow_soldermask_bridges_in_footprints: false,
            tenting_front: true,
            tenting_back: true,
            covering_front: false,
            covering_back: false,
            plugging_front: false,
            plugging_back: false,
            capping: false,
            filling: false,
            stackup: None,
            drill_symbol_profile: None,
            source_range: 0..0,
        }
    }
}

fn setup_from_span(source: &str, span: &FormSpan, limits: PcbLimits) -> Result<PcbSetup, Error> {
    let children = direct_children(source, span, limits.max_setup_children, limits)?;
    let aux = optional_pair(source, &children, "aux_axis_origin", [0.0, 0.0])?;
    let grid = grid_origin_from_declarations(source, &children, limits)?;
    Ok(PcbSetup {
        has_aux_axis_origin: child(&children, "aux_axis_origin").is_some(),
        aux_axis_origin: PcbPoint {
            x: aux[0],
            y: aux[1],
        },
        has_grid_origin: child(&children, "grid_origin").is_some(),
        grid_origin: PcbPoint {
            x: grid[0],
            y: grid[1],
        },
        allow_soldermask_bridges_in_footprints: child_bool(
            source,
            &children,
            "allow_soldermask_bridges_in_footprints",
        )?,
        tenting_front: tenting_side(source, &children, "front", limits)?,
        tenting_back: tenting_side(source, &children, "back", limits)?,
        covering_front: side_enabled(source, &children, "covering", "front", limits)?,
        covering_back: side_enabled(source, &children, "covering", "back", limits)?,
        plugging_front: side_enabled(source, &children, "plugging", "front", limits)?,
        plugging_back: side_enabled(source, &children, "plugging", "back", limits)?,
        capping: child_bool(source, &children, "capping")?,
        filling: child_bool(source, &children, "filling")?,
        stackup: child(&children, "stackup")
            .map(|stackup| stackup_from_span(source, stackup, limits))
            .transpose()?,
        drill_symbol_profile: child(&children, "drill_symbol_profile")
            .map(|profile| drill_symbol_profile_from_span(source, profile, limits))
            .transpose()?,
        source_range: span.range.clone(),
    })
}

fn drill_symbol_profile_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbDrillSymbolProfile, Error> {
    let children = direct_children(source, span, limits.max_setup_children, limits)?;
    let name = optional_child_string(source, &children, "name")?.unwrap_or_default();
    let group_by = child(&children, "group_by")
        .map(|g| {
            Ok::<_, Error>(
                scalar_values(source, g)?
                    .iter()
                    .map(token_string)
                    .collect::<Vec<_>>(),
            )
        })
        .transpose()?
        .unwrap_or_default();
    let default_marks = optional_child_string(source, &children, "default_marks")?
        .unwrap_or_else(|| "shapes_then_letters".to_owned());
    let size = optional_child_f64(source, &children, "size")?.unwrap_or(1.5);
    let width = optional_child_f64(source, &children, "width")?.unwrap_or(0.15);
    let freeze_assignments = child(&children, "freeze_assignments")
        .map(|f| {
            Ok::<_, Error>(
                scalar_values(source, f)?
                    .first()
                    .map(token_string)
                    .is_none_or(|v| v != "no" && v != "false"),
            )
        })
        .transpose()?
        .unwrap_or(true);
    let mut assignments = Vec::new();
    for a_span in children
        .iter()
        .filter(|c| c.head.as_deref() == Some("assignment"))
    {
        let a_children = direct_children(source, a_span, limits.max_object_children, limits)?;
        let key = optional_child_string(source, &a_children, "key")?.unwrap_or_default();
        let mut mark_mode = "shape".to_owned();
        let mut shape_index = None;
        let mut letter = None;
        if let Some(m_span) = child(&a_children, "mark") {
            let vals = scalar_values(source, m_span)?;
            if let Some(first) = vals.first() {
                mark_mode = token_string(first);
            }
            if let Some(second) = vals.get(1) {
                let s = token_string(second);
                if mark_mode == "shape" {
                    shape_index = s.parse::<i64>().ok();
                } else if mark_mode == "letter" {
                    letter = Some(s);
                }
            }
        }
        let descr = optional_child_string(source, &a_children, "descr")?;
        assignments.push(PcbDrillSymbolAssignment {
            key,
            mark_mode,
            shape_index,
            letter,
            descr,
        });
    }
    Ok(PcbDrillSymbolProfile {
        name,
        group_by,
        default_marks,
        size,
        width,
        freeze_assignments,
        assignments,
        source_range: span.range.clone(),
    })
}

// Pinned parsePCB_SETUP T_grid_origin reads two numbers, NeedRIGHT, then
// SetGridOrigin. Preserve declaration order without altering generic pairs.
fn grid_origin_from_declarations(
    source: &str,
    children: &[FormSpan],
    limits: PcbLimits,
) -> Result<[f64; 2], Error> {
    let mut origin = [0.0, 0.0];
    for declaration in children
        .iter()
        .filter(|row| row.head.as_deref() == Some("grid_origin"))
    {
        let values = bounded_scalar_values(source, declaration, limits.max_setup_children)?;
        if values.len() != 2
            || values
                .iter()
                .any(|value| !matches!(value.kind, TokenKind::Integer | TokenKind::Float))
            || !direct_children(source, declaration, limits.max_setup_children, limits)?.is_empty()
        {
            return Err(source_error(
                "grid_origin requires exactly two finite numeric coordinates",
                declaration.start,
            ));
        }
        for (index, token) in values.iter().enumerate() {
            let value = required_f64(
                Some(token),
                "grid_origin requires a finite numeric coordinate",
                declaration,
            )?;
            if !value.is_finite() {
                return Err(source_error(
                    "grid_origin requires a finite numeric coordinate",
                    declaration.start,
                ));
            }
            origin[index] = value;
        }
    }
    Ok(origin)
}

/// A setup's via tenting on one side. A setup with no `(tenting)` (KiCad 8
/// and older) tents both sides, as pcbnew loads it, unless its plot settings
/// put vias on the mask (`(pcbplotparams (viasonmask yes))`, the legacy
/// untented setting). Measured with kicad-cli 10.0.5 on nRF9151_Feather:
/// `viasonmask no` or no such row opens no via; `viasonmask yes` opens all.
fn tenting_side(
    source: &str,
    setup_children: &[FormSpan],
    side: &str,
    limits: PcbLimits,
) -> Result<bool, Error> {
    if child(setup_children, "tenting").is_some() {
        return side_enabled(source, setup_children, "tenting", side, limits);
    }
    let Some(plot) = child(setup_children, "pcbplotparams") else {
        return Ok(true);
    };
    let plot_children = direct_children(source, plot, limits.max_setup_children, limits)?;
    Ok(!child_bool(source, &plot_children, "viasonmask")?)
}

fn side_enabled(
    source: &str,
    setup_children: &[FormSpan],
    head: &str,
    side: &str,
    limits: PcbLimits,
) -> Result<bool, Error> {
    let Some(span) = child(setup_children, head) else {
        return Ok(false);
    };
    let flags = bounded_scalar_values(source, span, 8)?;
    if has_flag(&flags, side) {
        return Ok(true);
    }
    let fields = direct_children(source, span, 8, limits)?;
    child_bool(source, &fields, side)
}

fn stackup_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbStackup, Error> {
    let children = direct_children(source, span, limits.max_setup_children, limits)?;
    let mut layers = Vec::new();
    for layer in children
        .iter()
        .filter(|child| child.head.as_deref() == Some("layer"))
    {
        if layers.len() == limits.max_stackup_layers {
            return Err(limit_error());
        }
        layers.push(stackup_layer_from_span(source, layer, limits)?);
    }
    Ok(PcbStackup {
        layers,
        copper_finish: optional_child_string(source, &children, "copper_finish")?
            .unwrap_or_default(),
        dielectric_constraints: child_bool(source, &children, "dielectric_constraints")?,
        edge_connector: optional_child_string(source, &children, "edge_connector")?
            .unwrap_or_else(|| "none".to_owned()),
        edge_plating: child_bool(source, &children, "edge_plating")?,
        source_range: span.range.clone(),
    })
}

fn stackup_layer_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbStackupLayer, Error> {
    let name = first_string(source, span)?.unwrap_or_default();
    let children = direct_children(source, span, 32, limits)?;
    if children
        .iter()
        .any(|field| field.head.as_deref() == Some("addsublayer"))
    {
        return Err(source_error(
            "Expected bare stackup addsublayer separator",
            span.start,
        ));
    }
    // Both scalars and child forms are bounded before allocating parameter groups.
    let scalars = bounded_scalar_values(source, span, 32)?;
    let mut boundaries = vec![span.range.start];
    boundaries.extend(
        scalars
            .iter()
            .skip(1)
            .filter(|token| token.kind == TokenKind::Atom && token.lexeme == "addsublayer")
            .map(|token| span.range.start + token.position.offset),
    );
    boundaries.push(span.range.end - 1);
    let mut groups = boundaries.windows(2).map(|range| {
        let fields = children
            .iter()
            .filter(|field| field.range.start >= range[0] && field.range.end <= range[1])
            .cloned()
            .collect::<Vec<_>>();
        stackup_parameters(source, &fields, range[0]..range[1])
    });
    let main = groups.next().expect("main stackup parameter group")?;
    let sublayers = groups.collect::<Result<Vec<_>, _>>()?;
    Ok(PcbStackupLayer {
        name,
        type_name: optional_child_string(source, &children, "type")?.unwrap_or_default(),
        has_thickness: main.has_thickness,
        thickness: main.thickness,
        thickness_locked: main.thickness_locked,
        material: main.material,
        epsilon_r: main.epsilon_r,
        loss_tangent: main.loss_tangent,
        color: main.color,
        sublayers,
        source_range: span.range.clone(),
    })
}

fn stackup_parameters(
    source: &str,
    children: &[FormSpan],
    source_range: Range<usize>,
) -> Result<PcbStackupSubLayer, Error> {
    let thickness = child(children, "thickness");
    let thickness_flags = thickness
        .map(|value| bounded_scalar_values(source, value, 8))
        .transpose()?
        .unwrap_or_default();
    Ok(PcbStackupSubLayer {
        has_thickness: thickness.is_some(),
        thickness: match thickness {
            Some(declaration) => required_f64(
                thickness_flags.first(),
                "Expected stackup thickness value",
                declaration,
            )?,
            None => 0.0,
        },
        thickness_locked: has_flag(&thickness_flags, "locked"),
        material: optional_child_string(source, children, "material")?.unwrap_or_default(),
        epsilon_r: optional_child_f64(source, children, "epsilon_r")?,
        loss_tangent: optional_child_f64(source, children, "loss_tangent")?,
        color: optional_child_string(source, children, "color")?.unwrap_or_default(),
        source_range,
    })
}

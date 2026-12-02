//! Pure-Rust fabrication output engine for KiCad >= 7 PCBs.
//!
//! `kicad-monkey-fab` lowers a [`kicad_monkey_core::PcbView`] directly into a
//! canonical whole-nanometre, `+Y`-up [`FabViewData`] model and writes
//! manufacturing deliverables directly from that single semantic model:
//!
//! - Gerber X2 / X1 (`.GTL`, `.GBL`, `.G1`.., `.GTS`, `.GBS`, `.GTP`, `.GBP`, `.GTO`, `.GBO`, `.GM1`)
//! - Excellon NC Drill (multi-span PTH/NPTH + `G85` routed oval slots)
//! - Analytic composite and per-layer SVGs
//! - IPC-2581 Rev B (`.cvg`)
//! - Pick-and-Place (centroid) CSV and grouped BOM CSV
//! - Pure-Rust ISO 10303-21 Micro-STEP board substrate
//! - All 17 canonical virtual fabrication layers

#![forbid(unsafe_code)]

pub mod bake;
pub mod bake_footprint;
pub mod designator_fit;
pub mod diodes;
pub mod drill;
pub mod geom;
pub mod gerber;
pub mod ipc2581;
pub mod layer_map;
pub mod micro_step;
pub mod passives;
pub mod pin1;
pub mod pose;
pub mod svg;
pub mod tabular;
pub mod view;
pub mod virtual_layers;

pub use bake::{
    BakeLayerReport, BakeVirtualLayersOptions, BakeVirtualLayersReport, DEFAULT_VDOC_PCB_LAYERS,
    PcbCleanOptions, PcbCleanReport, UserLayerCollision, VIRTUAL_GROUP_PREFIX, VdocLayerPreset,
    bake_virtual_layers_source, bake_virtual_layers_with_view, clean_pcb_doc_layers_source,
    clear_baked_virtual_layers, default_kicad_layer_for_virtual,
    default_kicad_layer_for_virtual_preset, detect_user_layer_collisions,
};
pub use bake_footprint::{
    BakeFootprintVirtualLayersOptions, BakeFootprintVirtualLayersReport,
    DEFAULT_FOOTPRINT_VIRTUAL_LAYERS, FOOTPRINT_SUPPORTED_VIRTUAL_LAYERS,
    bake_virtual_layers_to_footprint_source, build_footprint_fab_view, build_footprint_pad_outline,
    clean_footprint_doc_layers_source, detect_footprint_layer_collisions, footprint_glob_match,
    infer_synthetic_designator, resolve_footprint_virtual_layer_key,
};
pub use designator_fit::{
    DEFAULT_OBLIQUE_MIN_ASPECT_RATIO, DesignatorFit, DesignatorFitSession,
    normalize_designator_axis, pad_envelope, region_from_evenodd_layers, ring_polygon,
    subtract_cutouts,
};
pub use diodes::{
    DiodeColorMode, DiodeGlyph, DiodeGlyphStroke, DiodeOptions, DiodeOverride, DiodeStrokeKind,
    DiodeType, DiodeVisibilityMode, ResolvedDiode, build_diode_glyphs, build_diodes_layer,
    resolve_diodes,
};
pub use drill::{DrillOptions, write_nc_drill};
pub use geom::{
    AreaKind, AreaShape, ChamferCorners, CoordNm, DOT_NM, FabArea, FabComponent, FabDrillPair,
    FabHole, FabLand, FabLayer, FabLayerItems, FabProfile, FabStackRow, FabStroke, LandKind,
    LandRole, LayerRole, LayerSide, Placement2D, Ring2D, RingSeg, StrokeKind, StrokePath,
};
pub use gerber::{GerberOptions, render_virtual_gerber, write_gerbers};
pub use ipc2581::write_ipc2581;
pub use micro_step::{LayerStepOptions, LayerStepResult, write_layer_step, write_micro_step};
pub use passives::{
    CapacitorOptions, InductorOptions, ResolvedCapacitor, ResolvedInductor, build_capacitors_layer,
    build_capacitors_layer_with_options, build_inductors_layer, build_inductors_layer_with_options,
    build_resistors_layer, resolve_capacitor, resolve_inductor,
};
pub use pin1::{
    PadLabelOrientation, Pin1Marker, Pin1Options, Pin1Override, Pin1Role, build_pin1_layer,
    build_pin1_markers, is_grid_pad_designator,
};
pub use pose::{
    BOARD_MODEL_Z_OFFSET_MM, FabBody3D, FabExtrudedBody, Matrix4, flatten_row_major,
    local_hlr_mm_to_board_nm, local_pose_matrix, normalize_scale, turned_pose_matrix,
};
pub use svg::{SvgOptions, write_composite_svg, write_layer_svgs};
pub use tabular::{write_bom_csv, write_pnp_csv};
pub use view::FabViewData;
pub use virtual_layers::{ALL_VIRTUAL_LAYERS, build_virtual_layer, resolve_virtual_layer_key};

use kicad_monkey_core::pcb::PcbView;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};

/// Minimum supported KiCad PCB major version.
pub const MIN_SUPPORTED_PCB_KICAD_MAJOR: u32 = 7;

/// Fabrication crate error.
#[derive(Debug)]
pub enum FabError {
    Io(std::io::Error),
    Parse(String),
    UnknownVirtualLayer(String),
}

impl fmt::Display for FabError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::Parse(msg) => write!(f, "PCB parse error: {msg}"),
            Self::UnknownVirtualLayer(name) => write!(f, "unknown virtual layer: {name}"),
        }
    }
}

impl std::error::Error for FabError {}

impl From<std::io::Error> for FabError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

/// One generated manufacturing file held in memory before writing to disk.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FabFile {
    pub name: String,
    pub data: Vec<u8>,
    pub key: Option<String>,
    pub role: String,
    pub plated: Option<bool>,
    pub span: Option<(String, String)>,
}

/// Result of a complete `write_all` fabrication run.
#[derive(Clone, Debug, Default)]
pub struct FabOutput {
    pub files: Vec<PathBuf>,
}

/// Options controlling [`KiCadFab::write_all`].
#[derive(Clone, Debug)]
pub struct FabAllOptions {
    pub stem: Option<String>,
    pub gerbers: bool,
    pub drill: bool,
    pub ipc2581: bool,
    pub svg: bool,
    pub layer_svgs: bool,
    pub pnp: bool,
    pub bom: bool,
    pub micro_step: bool,
    pub virtual_layers: Vec<String>,
    pub x2: bool,
    pub use_aux_origin: bool,
    pub include_silk: bool,
}

impl Default for FabAllOptions {
    fn default() -> Self {
        Self {
            stem: None,
            gerbers: true,
            drill: true,
            ipc2581: false,
            svg: false,
            layer_svgs: false,
            pnp: false,
            bom: false,
            micro_step: false,
            virtual_layers: Vec::new(),
            x2: true,
            use_aux_origin: false,
            include_silk: true,
        }
    }
}

/// High-level facade for pure-Rust KiCad fabrication output generation.
#[derive(Clone, Debug)]
pub struct KiCadFab {
    view: FabViewData,
}

impl KiCadFab {
    /// Parse a `.kicad_pcb` file on disk into a `KiCadFab` engine.
    pub fn from_pcb_file(path: impl AsRef<Path>) -> Result<Self, FabError> {
        let path = path.as_ref();
        let source = std::fs::read_to_string(path)?;
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("board");
        Self::from_pcb_source(&source, stem)
    }

    /// Parse `.kicad_pcb` source text into a `KiCadFab` engine.
    pub fn from_pcb_source(source: &str, name: impl Into<String>) -> Result<Self, FabError> {
        let view = FabViewData::from_pcb_source(source, name)?;
        Ok(Self { view })
    }

    /// Build a `KiCadFab` engine from an already-parsed [`PcbView`].
    pub fn from_pcb_view(view: &PcbView<'_>, name: impl Into<String>) -> Result<Self, FabError> {
        let data = FabViewData::from_pcb_view(view, name)?;
        Ok(Self { view: data })
    }

    /// Borrow the underlying canonical [`FabViewData`].
    #[must_use]
    pub fn view(&self) -> &FabViewData {
        &self.view
    }

    /// Generate Gerber X2/X1 files in memory.
    #[must_use]
    pub fn to_gerbers(&self, opts: &GerberOptions) -> Vec<FabFile> {
        write_gerbers(&self.view, opts)
    }

    /// Generate Excellon NC Drill files in memory.
    #[must_use]
    pub fn to_nc_drill(&self, opts: &DrillOptions) -> Vec<FabFile> {
        write_nc_drill(&self.view, opts)
    }

    /// Generate an analytic composite board SVG.
    #[must_use]
    pub fn to_svg(&self, opts: &SvgOptions) -> String {
        write_composite_svg(&self.view, opts)
    }

    /// Generate per-layer SVG files in memory.
    #[must_use]
    pub fn to_layer_svgs(&self, opts: &SvgOptions) -> Vec<FabFile> {
        write_layer_svgs(&self.view, opts)
    }

    /// Generate an IPC-2581 Rev B `.cvg` XML document.
    #[must_use]
    pub fn to_ipc2581(&self) -> String {
        write_ipc2581(&self.view)
    }

    /// Generate Pick-and-Place centroid CSV.
    #[must_use]
    pub fn to_pnp(&self, use_aux_origin: bool) -> String {
        write_pnp_csv(&self.view, use_aux_origin)
    }

    /// Generate grouped BOM CSV.
    #[must_use]
    pub fn to_bom(&self) -> String {
        write_bom_csv(&self.view)
    }

    /// Generate a pure-Rust ISO 10303-21 Micro-STEP substrate model.
    #[must_use]
    pub fn to_micro_step(&self) -> String {
        write_micro_step(&self.view)
    }

    /// Synthesize one virtual fabrication layer by canonical name or alias.
    pub fn virtual_layer(&self, name: &str) -> Result<FabLayerItems, FabError> {
        let key = resolve_virtual_layer_key(name)
            .ok_or_else(|| FabError::UnknownVirtualLayer(name.to_owned()))?;
        Ok(build_virtual_layer(&self.view, key))
    }

    /// Generate all requested fabrication outputs and write them into `output_dir`.
    pub fn write_all(
        &self,
        output_dir: impl AsRef<Path>,
        opts: &FabAllOptions,
    ) -> Result<FabOutput, FabError> {
        let out_dir = output_dir.as_ref();
        std::fs::create_dir_all(out_dir)?;
        let stem = opts.stem.as_deref().unwrap_or(&self.view.name).to_owned();
        let mut written = Vec::new();

        if opts.gerbers {
            let g_opts = GerberOptions {
                stem: stem.clone(),
                x2: opts.x2,
                use_aux_origin: opts.use_aux_origin,
                include_profile: true,
                include_silk: opts.include_silk,
            };
            for file in self.to_gerbers(&g_opts) {
                written.push(write_fab_file(out_dir, &file)?);
            }
        }
        if opts.drill {
            let d_opts = DrillOptions {
                stem: stem.clone(),
                use_aux_origin: opts.use_aux_origin,
            };
            for file in self.to_nc_drill(&d_opts) {
                written.push(write_fab_file(out_dir, &file)?);
            }
        }
        if opts.ipc2581 {
            let p = out_dir.join(format!("{stem}.cvg"));
            std::fs::write(&p, self.to_ipc2581())?;
            written.push(p);
        }
        if opts.svg {
            let s_opts = SvgOptions {
                stem: stem.clone(),
                bottom: false,
                padding_mm: 2.0,
                include_silk: opts.include_silk,
            };
            let p_top = out_dir.join(format!("{stem}-top.svg"));
            std::fs::write(&p_top, self.to_svg(&s_opts))?;
            written.push(p_top);
            let p_bot = out_dir.join(format!("{stem}-bottom.svg"));
            std::fs::write(
                &p_bot,
                self.to_svg(&SvgOptions {
                    bottom: true,
                    ..s_opts
                }),
            )?;
            written.push(p_bot);
        }
        if opts.layer_svgs {
            let s_opts = SvgOptions {
                stem: stem.clone(),
                bottom: false,
                padding_mm: 2.0,
                include_silk: opts.include_silk,
            };
            for file in self.to_layer_svgs(&s_opts) {
                written.push(write_fab_file(out_dir, &file)?);
            }
        }
        if opts.pnp {
            let p = out_dir.join(format!("{stem}-pnp.csv"));
            std::fs::write(&p, self.to_pnp(opts.use_aux_origin))?;
            written.push(p);
        }
        if opts.bom {
            let p = out_dir.join(format!("{stem}-bom.csv"));
            std::fs::write(&p, self.to_bom())?;
            written.push(p);
        }
        if opts.micro_step {
            let p = out_dir.join(format!("{stem}.step"));
            std::fs::write(&p, self.to_micro_step())?;
            written.push(p);
        }
        let shift = if opts.use_aux_origin {
            CoordNm::new(-self.view.aux_origin.x, -self.view.aux_origin.y)
        } else {
            CoordNm::new(0, 0)
        };
        for vname in &opts.virtual_layers {
            let key = resolve_virtual_layer_key(vname)
                .ok_or_else(|| FabError::UnknownVirtualLayer(vname.clone()))?;
            let items = build_virtual_layer(&self.view, key);
            let gbr = render_virtual_gerber(key, &items, shift, opts.x2);
            let p = out_dir.join(format!("{stem}-{key}.gbr"));
            std::fs::write(&p, gbr)?;
            written.push(p);
        }

        Ok(FabOutput { files: written })
    }
}

fn write_fab_file(out_dir: &Path, file: &FabFile) -> Result<PathBuf, FabError> {
    let path = out_dir.join(&file.name);
    std::fs::write(&path, &file.data)?;
    Ok(path)
}

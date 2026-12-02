//! Canonical KiCad 3D model pose math and HLR-to-board coordinate mapping.
//!
//! Matches KiCad's STEP exporter, Python `KiCadFabView` / `fab/virtual/_assembly.py`,
//! `kicad_cruncher_pcb_model_pose.py`, and `pcbe` `typed_model_resources.rs`.

use crate::geom::{CoordNm, LayerSide, Ring2D, mm_to_nm};
use serde::{Deserialize, Serialize};

/// Models sit this far above the board surface, as KiCad draws them.
pub const BOARD_MODEL_Z_OFFSET_MM: f64 = 0.05;

/// Row-major 4x4 homogeneous transform matrix in millimetres.
pub type Matrix4 = [[f64; 4]; 4];

/// One 3D model attachment extracted onto [`crate::FabViewData`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FabBody3D {
    pub component_id: String,
    pub path: String,
    pub side: LayerSide,
    pub offset_mm: [f64; 3],
    pub rotate_deg: [f64; 3],
    pub scale: [f64; 3],
    pub hidden: bool,
}

/// One KiCad v11 procedural extruded 3D body island extracted onto [`crate::FabViewData`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FabExtrudedBody {
    pub component_id: String,
    pub side: LayerSide,
    pub outer: Ring2D,
    #[serde(default)]
    pub holes: Vec<Ring2D>,
    pub standoff_nm: i64,
    pub height_nm: i64,
    pub color_rgba: [f64; 4],
    pub hidden: bool,
}

/// Normalize zero or non-finite scales to `1.0` (matching KiCad STEP export and `pcbe`).
#[must_use]
pub fn normalize_scale(raw: [f64; 3]) -> [f64; 3] {
    [
        if !raw[0].is_finite() || raw[0] == 0.0 {
            1.0
        } else {
            raw[0]
        },
        if !raw[1].is_finite() || raw[1] == 0.0 {
            1.0
        } else {
            raw[1]
        },
        if !raw[2].is_finite() || raw[2] == 0.0 {
            1.0
        } else {
            raw[2]
        },
    ]
}

/// Compute a 3D model's footprint-local 4x4 matrix on a board centred on `z = 0`.
///
/// Order: `[Rx(pi) if bottom] * T(offset_x, offset_y, offset_z + 0.05 + t/2)
/// * Rz(-rz) * Ry(-ry) * Rx(-rx) * S(scale)`.
#[must_use]
pub fn local_pose_matrix(
    offset_mm: [f64; 3],
    rotate_deg: [f64; 3],
    scale_xyz: [f64; 3],
    board_thickness_mm: f64,
    is_bottom: bool,
) -> Matrix4 {
    let mut matrix = identity();
    if is_bottom {
        matrix = multiply(matrix, rotation_x(std::f64::consts::PI));
    }
    matrix = multiply(
        matrix,
        translation(
            offset_mm[0],
            offset_mm[1],
            offset_mm[2] + BOARD_MODEL_Z_OFFSET_MM + board_thickness_mm / 2.0,
        ),
    );
    matrix = multiply(matrix, rotation_z(-rotate_deg[2].to_radians()));
    matrix = multiply(matrix, rotation_y(-rotate_deg[1].to_radians()));
    matrix = multiply(matrix, rotation_x(-rotate_deg[0].to_radians()));
    multiply(matrix, scale(normalize_scale(scale_xyz)))
}

/// Compute `Rz(fp_angle_deg) * local_pose_matrix(...)`: the turned pose before XY placement.
#[must_use]
pub fn turned_pose_matrix(
    offset_mm: [f64; 3],
    rotate_deg: [f64; 3],
    scale_xyz: [f64; 3],
    board_thickness_mm: f64,
    is_bottom: bool,
    fp_angle_deg: f64,
) -> Matrix4 {
    let local = local_pose_matrix(
        offset_mm,
        rotate_deg,
        scale_xyz,
        board_thickness_mm,
        is_bottom,
    );
    multiply(rotation_z(fp_angle_deg.to_radians()), local)
}

/// Map a Geometer local HLR point in millimetres (`+Y` up camera) into `+Y`-up board nanometres.
///
/// For top views (`dir = +Z, up = +Y`), camera right is `+X`.
/// For bottom views (`dir = -Z, up = +Y`), camera right is `-X`, so `lx_mm` is negated
/// before applying the footprint's board rotation and origin translation.
#[must_use]
pub fn local_hlr_mm_to_board_nm(
    lx_mm: f64,
    ly_mm: f64,
    origin_nm: CoordNm,
    comp_rot_deg: f64,
    is_bottom: bool,
) -> CoordNm {
    let ux = if is_bottom { -lx_mm } else { lx_mm };
    let uy = ly_mm;
    let (sin_t, cos_t) = comp_rot_deg.to_radians().sin_cos();
    let dx_mm = ux * cos_t - uy * sin_t;
    let dy_mm = ux * sin_t + uy * cos_t;
    CoordNm::new(
        origin_nm.x.saturating_add(mm_to_nm(dx_mm)),
        origin_nm.y.saturating_add(mm_to_nm(dy_mm)),
    )
}

/// Flatten a row-major 4x4 matrix into 16 scalars.
#[must_use]
pub fn flatten_row_major(matrix: &Matrix4) -> [f64; 16] {
    [
        matrix[0][0],
        matrix[0][1],
        matrix[0][2],
        matrix[0][3],
        matrix[1][0],
        matrix[1][1],
        matrix[1][2],
        matrix[1][3],
        matrix[2][0],
        matrix[2][1],
        matrix[2][2],
        matrix[2][3],
        matrix[3][0],
        matrix[3][1],
        matrix[3][2],
        matrix[3][3],
    ]
}

#[must_use]
pub const fn identity() -> Matrix4 {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

#[must_use]
pub const fn translation(x: f64, y: f64, z: f64) -> Matrix4 {
    let mut result = identity();
    result[0][3] = x;
    result[1][3] = y;
    result[2][3] = z;
    result
}

#[must_use]
pub const fn scale(value: [f64; 3]) -> Matrix4 {
    [
        [value[0], 0.0, 0.0, 0.0],
        [0.0, value[1], 0.0, 0.0],
        [0.0, 0.0, value[2], 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

#[must_use]
pub fn rotation_x(angle_rad: f64) -> Matrix4 {
    let (sin, cos) = angle_rad.sin_cos();
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, cos, -sin, 0.0],
        [0.0, sin, cos, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

#[must_use]
pub fn rotation_y(angle_rad: f64) -> Matrix4 {
    let (sin, cos) = angle_rad.sin_cos();
    [
        [cos, 0.0, sin, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [-sin, 0.0, cos, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

#[must_use]
pub fn rotation_z(angle_rad: f64) -> Matrix4 {
    let (sin, cos) = angle_rad.sin_cos();
    [
        [cos, -sin, 0.0, 0.0],
        [sin, cos, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

#[must_use]
pub fn multiply(left: Matrix4, right: Matrix4) -> Matrix4 {
    let mut out = [[0.0; 4]; 4];
    for (r, out_row) in out.iter_mut().enumerate() {
        for (c, cell) in out_row.iter_mut().enumerate() {
            *cell = left[r][0] * right[0][c]
                + left[r][1] * right[1][c]
                + left[r][2] * right[2][c]
                + left[r][3] * right[3][c];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_on_rotated_inductor_maps_onto_board_without_shift() {
        // Mirrors L11 on speedy_processing_module_C: offset=(0, -1.35, 1.2), fp_rot=90 deg.
        let m = local_pose_matrix(
            [0.0, -1.35, 1.2],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
            1.6,
            false,
        );
        // Point (0, 1.35, 0) in model space sits at local (0, 0) after offset (0, -1.35).
        let lx = m[0][0] * 0.0 + m[0][1] * 1.35 + m[0][3];
        let ly = m[1][0] * 0.0 + m[1][1] * 1.35 + m[1][3];
        assert!(lx.abs() < 1e-12);
        assert!(ly.abs() < 1e-12);
        let origin = CoordNm::new(90_770_000, -104_470_000);
        let pt = local_hlr_mm_to_board_nm(lx, ly, origin, 90.0, false);
        assert_eq!(pt, origin);
    }

    #[test]
    fn bottom_pose_flips_y_offset_and_hlr_x_consistently() {
        let m = local_pose_matrix(
            [0.5, -1.35, 1.2],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
            1.6,
            true,
        );
        // Model point (1, 2, 0) -> T(0.5, -1.35) -> (1.5, 0.65) -> Rx(pi) -> (1.5, -0.65).
        let wx = m[0][0] * 1.0 + m[0][1] * 2.0 + m[0][3];
        let wy = m[1][0] * 1.0 + m[1][1] * 2.0 + m[1][3];
        assert!((wx - 1.5).abs() < 1e-12);
        assert!((wy + 0.65).abs() < 1e-12);
        // Bottom Geometer camera (dir=-Z, up=+Y) sees lx = -wx, ly = wy.
        let origin = CoordNm::new(10_000_000, -20_000_000);
        let board = local_hlr_mm_to_board_nm(-wx, wy, origin, 90.0, true);
        // Rz(90) * (1.5, -0.65) = (0.65, 1.5) -> (10.65, -18.5) mm.
        assert_eq!(board, CoordNm::new(10_650_000, -18_500_000));
    }
}

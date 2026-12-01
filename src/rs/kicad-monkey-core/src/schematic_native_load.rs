//! Pinned KiCad10.0.5 source-loading geometry beside the unchanged exact reader.
//! No model IDs, electrical permission, snapping or saved-source mutation.
use crate::schematic_connection_source::{scalars, selected, selected_range, wire_point_sources};
use crate::schematic_segment_index::{SchematicSegment, SchematicSegmentIndex};
use crate::sexpr::{Sexp, Token, TokenKind};
use crate::{
    SchematicConnectionSourceView, SchematicJunctionRecord, SchematicPoint,
    SchematicSymbolSourceView, SchematicWireGeometryOmission, SchematicWireGeometryOmissionReason,
    SchematicWireRecord, SourceBundleError, SourceBundleErrorKind,
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SchematicNativeLoadedNumber {
    pub iu: i64,
    pub normalized: bool,
    pub clamped: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SchematicNativeLoadedPoint {
    pub at: SchematicPoint,
    pub normalized: bool,
    pub clamped: bool,
}
#[derive(Clone, Debug)]
pub struct SchematicNativeLoadedWireRecord<'a> {
    pub source: SchematicWireRecord<'a>,
    pub points: Result<[SchematicNativeLoadedPoint; 2], SourceBundleError>,
    pub width_iu: Result<Option<SchematicNativeLoadedNumber>, SourceBundleError>,
}
#[derive(Clone, Debug)]
pub struct SchematicNativeLoadedJunctionRecord<'a> {
    pub source: SchematicJunctionRecord<'a>,
    pub at: Result<SchematicNativeLoadedPoint, SourceBundleError>,
    pub diameter_iu: Result<Option<SchematicNativeLoadedNumber>, SourceBundleError>,
}

fn error(path: &str, message: impl ToString) -> SourceBundleError {
    SourceBundleError::new(
        SourceBundleErrorKind::Schematic,
        Some(path),
        message.to_string(),
    )
}
pub(crate) fn loaded_number(
    mm: f64,
    path: &str,
) -> Result<SchematicNativeLoadedNumber, SourceBundleError> {
    if !mm.is_finite() {
        return Err(error(
            path,
            "native coordinate requires finite parseDouble input",
        ));
    }
    // Native parseInternalUnits: binary double scaling, screen bound clamp,
    // then KiROUND/std::llround. Do not substitute exact-decimal tie handling.
    let scaled = mm * 10_000.;
    #[allow(
        clippy::approx_constant,
        reason = "KiCad C++ uses literal 0.7071 for schematic coordinate clamping"
    )]
    let limit = f64::from(i32::MAX) * 0.7071;
    let bounded = scaled.clamp(-limit, limit);
    let rounded = bounded.round();
    Ok(SchematicNativeLoadedNumber {
        iu: rounded as i64,
        normalized: mm != rounded / 10_000.,
        clamped: scaled != bounded,
    })
}
fn token_number(
    token: &Token<'_>,
    path: &str,
) -> Result<SchematicNativeLoadedNumber, SourceBundleError> {
    if !matches!(token.kind, TokenKind::Integer | TokenKind::Float) {
        return Err(error(path, "native coordinate requires numeric scalar"));
    }
    loaded_number(
        token.lexeme.parse::<f64>().map_err(|e| error(path, e))?,
        path,
    )
}
fn combine(
    x: SchematicNativeLoadedNumber,
    y: SchematicNativeLoadedNumber,
) -> SchematicNativeLoadedPoint {
    SchematicNativeLoadedPoint {
        at: SchematicPoint {
            x_iu: x.iu,
            y_iu: y.iu,
        },
        normalized: x.normalized || y.normalized,
        clamped: x.clamped || y.clamped,
    }
}
fn point(source: &str, path: &str) -> Result<SchematicNativeLoadedPoint, SourceBundleError> {
    let values = scalars(source, 2, path)?;
    Ok(combine(
        token_number(&values[0], path)?,
        token_number(&values[1], path)?,
    ))
}

impl<'a> SchematicConnectionSourceView<'a> {
    pub fn native_loaded_wire(
        &self,
        ordinal: usize,
    ) -> Option<SchematicNativeLoadedWireRecord<'a>> {
        let source = self.wire(ordinal)?;
        let path = self.source_path();
        let points = (|| {
            let forms = wire_point_sources(source.form.source, path)?;
            Ok([point(forms[0], path)?, point(forms[1], path)?])
        })();
        let width_iu = (|| {
            let Some(stroke) = selected(source.form.source, "stroke", path)? else {
                return Ok(None);
            };
            let Some(width) = selected(stroke, "width", path)? else {
                return Ok(None);
            };
            let values = scalars(width, 1, path)?;
            if !matches!(values[0].kind, TokenKind::Integer | TokenKind::Float) {
                return Err(error(path, "native stroke width requires numeric scalar"));
            }
            let mm = values[0]
                .lexeme
                .parse::<f64>()
                .map_err(|e| error(path, e))?;
            let scaled = mm * 10_000.;
            // STROKE_PARAMS_PARSER uses KiROUND directly, without the smaller
            // schematic screen clamp. Refuse undefined llround overflow.
            if !mm.is_finite()
                || !scaled.is_finite()
                || scaled.round() < i64::MIN as f64
                || scaled.round() >= -(i64::MIN as f64)
            {
                return Err(error(
                    path,
                    "native stroke width exceeds defined llround input range",
                ));
            }
            let rounded = scaled.round();
            let bounded = rounded.clamp(f64::from(i32::MIN), f64::from(i32::MAX));
            Ok(Some(SchematicNativeLoadedNumber {
                iu: bounded as i64,
                normalized: mm != bounded / 10_000.,
                clamped: rounded != bounded,
            }))
        })();
        Some(SchematicNativeLoadedWireRecord {
            source,
            points,
            width_iu,
        })
    }
    pub fn native_loaded_junction(
        &self,
        ordinal: usize,
    ) -> Option<SchematicNativeLoadedJunctionRecord<'a>> {
        let source = self.junction(ordinal)?;
        let path = self.source_path();
        let at = selected(source.form.source, "at", path).and_then(|form| {
            point(
                form.ok_or_else(|| error(path, "junction is missing at"))?,
                path,
            )
        });
        let diameter_iu = selected(source.form.source, "diameter", path).and_then(|form| {
            form.map(|form| token_number(&scalars(form, 1, path)?[0], path))
                .transpose()
        });
        Some(SchematicNativeLoadedJunctionRecord {
            source,
            at,
            diameter_iu,
        })
    }
    pub fn native_loaded_wire_geometry_index(
        &self,
        ordinals: &[usize],
    ) -> Result<SchematicNativeWireGeometryIndex, SourceBundleError> {
        let mut selected = BTreeSet::new();
        for &ordinal in ordinals {
            if ordinal >= self.wire_count() || !selected.insert(ordinal) {
                return Err(SourceBundleError::new(
                    SourceBundleErrorKind::Contract,
                    Some(self.source_path()),
                    format!("native wire selector {ordinal} is foreign or repeated"),
                ));
            }
        }
        let mut segments = Vec::new();
        let mut omissions = Vec::new();
        for ordinal in selected {
            match self
                .native_loaded_wire(ordinal)
                .expect("validated native wire ordinal")
                .points
            {
                Ok([a, b]) => match SchematicSegment::new(a.at, b.at, ordinal) {
                    Some(segment) => segments.push(segment),
                    None => omissions.push(SchematicWireGeometryOmission {
                        ordinal,
                        reason: SchematicWireGeometryOmissionReason::ZeroLength,
                    }),
                },
                Err(e) => omissions.push(SchematicWireGeometryOmission {
                    ordinal,
                    reason: SchematicWireGeometryOmissionReason::Malformed(e),
                }),
            }
        }
        Ok(SchematicNativeWireGeometryIndex {
            index: SchematicSegmentIndex::build(segments, self.source_path())?,
            omissions,
        })
    }
}
#[derive(Debug)]
pub struct SchematicNativeWireGeometryIndex {
    index: SchematicSegmentIndex,
    omissions: Vec<SchematicWireGeometryOmission>,
}
impl SchematicNativeWireGeometryIndex {
    pub fn omissions(&self) -> &[SchematicWireGeometryOmission] {
        &self.omissions
    }
    /// Query a point already projected through this native loading policy.
    /// Exact containment remains separate from electrical contact authority.
    pub fn containing(&self, point: SchematicPoint) -> Result<Vec<usize>, SourceBundleError> {
        let mut ordinals = Vec::new();
        self.index.for_each_containing(point, |segment| {
            ordinals.push(segment.ordinal);
            true
        })?;
        ordinals.sort_unstable();
        Ok(ordinals)
    }
}

#[derive(Clone, Debug)]
pub struct SchematicNativeLoadedPose {
    pub position: SchematicNativeLoadedPoint,
    angle_degrees: f64,
    frame_normalized: bool,
    mirror: Option<String>,
    path: String,
}
impl SchematicSymbolSourceView<'_> {
    pub fn native_loaded_pose(
        &self,
        ordinal: usize,
    ) -> Result<Option<SchematicNativeLoadedPose>, SourceBundleError> {
        let Some(source) = self.placed_symbol_source(ordinal) else {
            return Ok(None);
        };
        let path = self.source_path();
        let at_range = selected_range(source.source, "at", path)?
            .ok_or_else(|| error(path, "placement is missing at"))?;
        let form = &source.source[at_range.clone()];
        let values = scalars(form, 3, path)?;
        let angle = values[2]
            .lexeme
            .parse::<f64>()
            .map_err(|e| error(path, e))?;
        if !matches!(values[2].kind, TokenKind::Integer | TokenKind::Float)
            || !angle.is_finite()
            || angle < f64::from(i32::MIN)
            || angle > f64::from(i32::MAX)
            || !matches!(angle as i32, 0 | 90 | 180 | 270)
        {
            return Err(error(
                path,
                "native-loaded contact pose requires a checked quarter turn",
            ));
        }
        let mirror_range = selected_range(source.source, "mirror", path)?;
        let mut mirror = mirror_range
            .as_ref()
            .map(|range| &source.source[range.clone()])
            .map(|form| {
                let tokens = scalars(form, 1, path)?;
                if tokens[0].kind != TokenKind::Atom || !matches!(tokens[0].lexeme, "x" | "y") {
                    return Err(error(path, "unsupported native pose mirror"));
                }
                Ok(tokens[0].lexeme.to_owned())
            })
            .transpose()?;
        // Native at assigns a fresh transform; an earlier valid mirror token
        // is parsed, then overwritten. Preserve original source field order.
        let mirror_overwritten = mirror_range.is_some_and(|range| range.start < at_range.start);
        if mirror_overwritten {
            mirror = None;
        }
        Ok(Some(SchematicNativeLoadedPose {
            position: combine(
                token_number(&values[0], path)?,
                token_number(&values[1], path)?,
            ),
            angle_degrees: f64::from(angle as i32),
            frame_normalized: angle != f64::from(angle as i32) || mirror_overwritten,
            mirror,
            path: path.to_owned(),
        }))
    }
}
impl SchematicNativeLoadedPose {
    /// Library and placement positions were normalized independently before
    /// composing this pose. Out-of-int32 native composition is not guessed.
    pub fn place_library_pin(
        &self,
        pin: SchematicNativeLoadedPoint,
    ) -> Result<SchematicNativeLoadedPoint, SourceBundleError> {
        #[allow(
            clippy::approx_constant,
            reason = "KiCad C++ uses literal 0.7071 for schematic coordinate clamping"
        )]
        let limit = (f64::from(i32::MAX) * 0.7071).round() as i64;
        if [
            self.position.at.x_iu,
            self.position.at.y_iu,
            pin.at.x_iu,
            pin.at.y_iu,
        ]
        .iter()
        .any(|v| *v < -limit || *v > limit)
        {
            return Err(SourceBundleError::new(
                SourceBundleErrorKind::Contract,
                Some(&self.path),
                "native loaded constituent is outside its checked range",
            ));
        }
        let at = crate::schematic_terminals::transform_pin_point(
            self.position.at,
            self.angle_degrees,
            self.mirror.as_deref(),
            pin.at,
            &self.path,
        )?;
        if i32::try_from(at.x_iu).is_err() || i32::try_from(at.y_iu).is_err() {
            return Err(error(
                &self.path,
                "native composed pin coordinate exceeds int32; contact cannot be qualified",
            ));
        }
        Ok(SchematicNativeLoadedPoint {
            at,
            normalized: self.position.normalized || pin.normalized || self.frame_normalized,
            clamped: self.position.clamped || pin.clamped,
        })
    }
}

/// The exact same parsed pin AST used by the caller's mapper, before any model
/// geometry exists. This only qualifies native terminal position, not its role.
pub fn native_loaded_library_pin_point(
    form: &Sexp,
) -> Result<SchematicNativeLoadedPoint, SourceBundleError> {
    let Sexp::List(items) = form else {
        return Err(error("", "native library pin requires a list"));
    };
    if !matches!(items.first(),Some(Sexp::Atom(head)) if head=="pin") {
        return Err(error("", "native library point requires a pin form"));
    }
    let forms = items
        .iter()
        .filter_map(|item| match item {
            Sexp::List(v) if matches!(v.first(),Some(Sexp::Atom(head)) if head=="at") => Some(v),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [at] = forms.as_slice() else {
        return Err(error("", "native library pin requires exactly one at"));
    };
    if at.len() != 4 {
        return Err(error("", "native library pin at requires x,y,orientation"));
    }
    if !matches!(&at[3], Sexp::Integer(0 | 90 | 180 | 270)) {
        return Err(error(
            "",
            "native library pin requires an integer quarter-turn orientation",
        ));
    }
    let number = |v: &Sexp| match v {
        Sexp::Integer(v) => loaded_number(*v as f64, ""),
        Sexp::Float(v) => loaded_number(*v, ""),
        _ => Err(error(
            "",
            "native library pin coordinate requires numeric scalar",
        )),
    };
    Ok(combine(number(&at[1])?, number(&at[2])?))
}

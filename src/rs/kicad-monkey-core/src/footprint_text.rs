//! Standalone-footprint property and text carrier decoding.

use crate::KiCadTextEffects;
use crate::footprint::FootprintView;
use crate::pcb::{
    standalone_property_from_span, standalone_text_box_from_span, standalone_text_from_span,
};
use crate::sexpr::Error;
use std::ops::Range;

/// Fold locked footprint text's drawing angle into (-90, 90].
///
/// This is KiCad's keep-upright presentation rule, not an authored rotation
/// normalization. Unlocked text must retain its original angle instead.
pub fn keep_upright_draw_angle(angle: f64) -> f64 {
    let mut angle = angle.rem_euclid(360.0);
    while angle > 90.0 {
        angle -= 180.0;
    }
    while angle <= -90.0 {
        angle += 180.0;
    }
    angle
}

#[cfg(test)]
mod angle_tests {
    #[test]
    fn locked_draw_angle_retains_the_positive_quarter_turn_boundary() {
        for (source, expected) in [(150., -30.), (90., 90.), (-90., 90.), (450., 90.)] {
            assert_eq!(super::keep_upright_draw_angle(source), expected);
        }
    }

    #[test]
    fn optional_cache_failures_preserve_text_and_property_acquisition() {
        for cache in [
            "(render_cache)",
            "(render_cache \"X\")",
            "(render_cache \"X\" bad)",
            "(render_cache \"X\" nan)",
            "(render_cache \"X\" 0 (polygon (pts (xy 0 bad))))",
            "(render_cache \"X\" 0 (polygon (pts (xy 0 0) (xy 1 0) (xy 0 1) (xy 3))))",
            "(render_cache \"X\" 0 (polygon (pts (xy 0 inf))))",
        ] {
            for header in ["fp_text user \"X\"", "property \"Reference\" \"X\""] {
                let source = format!(
                    "(footprint \"cache\" (layer \"F.Cu\") ({header} (at 1 2) (layer \"F.SilkS\" knockout) (effects (font (size 1 1))) {cache}))"
                );
                let view = crate::FootprintView::parse(&source, crate::FootprintLimits::default())
                    .unwrap();
                if header.starts_with("fp_text") {
                    let owner = view.texts().next().unwrap().unwrap();
                    assert!(owner.knockout && owner.render_cache_range.is_some());
                    assert_eq!((owner.text.as_str(), owner.at_x, owner.at_y), ("X", 1., 2.));
                    assert!(owner.read_render_cache(&source).is_err());
                } else {
                    let owner = view.graphical_properties().next().unwrap().unwrap();
                    assert!(owner.knockout && owner.render_cache_range.is_some());
                    assert_eq!(
                        (owner.value.as_str(), owner.at_x, owner.at_y),
                        ("X", 1., 2.)
                    );
                    assert!(owner.read_render_cache(&source).is_err());
                }
            }
        }
        let source = "(footprint \"cache\" (layer \"F.Cu\") (fp_text user \"X\" (at 0 0) (layer \"F.SilkS\")) (fp_text user \"X\" (at 0 0) (layer \"F.SilkS\") (render_cache \"X\" 0)))";
        let view = crate::FootprintView::parse(source, crate::FootprintLimits::default()).unwrap();
        let owners = view.texts().collect::<Result<Vec<_>, _>>().unwrap();
        assert!(owners[0].read_render_cache(source).unwrap().is_none());
        assert!(
            owners[1]
                .read_render_cache(source)
                .unwrap()
                .unwrap()
                .polygons
                .is_empty()
        );
        assert!(owners[1].read_render_cache("").is_err());
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FootprintGraphicalProperty {
    pub name: String,
    pub value: String,
    pub at_x: f64,
    pub at_y: f64,
    pub angle: f64,
    pub layer: String,
    pub knockout: bool,
    pub hidden: bool,
    pub unlocked: bool,
    pub graphical: bool,
    pub effects: KiCadTextEffects,
    pub render_cache_range: Option<Range<usize>>,
    pub uuid: Option<String>,
    pub source_range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FootprintText {
    pub kind: String,
    pub text: String,
    pub at_x: f64,
    pub at_y: f64,
    pub angle: f64,
    pub layer: String,
    pub knockout: bool,
    pub hidden: bool,
    pub unlocked: bool,
    pub effects: KiCadTextEffects,
    pub render_cache_range: Option<Range<usize>>,
    pub uuid: Option<String>,
    pub source_range: Range<usize>,
}

impl FootprintText {
    /// Read only this owner's optional source realization. Absence is `None`;
    /// present malformed data is an error, while the authored owner survives.
    /// Consumers choose recovery policy rather than mistaking failure for absence.
    pub fn read_render_cache(
        &self,
        source: &str,
    ) -> Result<Option<crate::TextRenderCache>, crate::TextRenderCacheError> {
        read_optional_render_cache(self.render_cache_range.as_ref(), source)
    }
}

impl FootprintGraphicalProperty {
    /// Same optional realization read as `FootprintText`, retaining property intent.
    pub fn read_render_cache(
        &self,
        source: &str,
    ) -> Result<Option<crate::TextRenderCache>, crate::TextRenderCacheError> {
        read_optional_render_cache(self.render_cache_range.as_ref(), source)
    }
}

fn read_optional_render_cache(
    range: Option<&Range<usize>>,
    source: &str,
) -> Result<Option<crate::TextRenderCache>, crate::TextRenderCacheError> {
    let Some(range) = range else {
        return Ok(None);
    };
    let bytes =
        source
            .as_bytes()
            .get(range.clone())
            .ok_or_else(|| crate::TextRenderCacheError {
                kind: crate::TextRenderCacheErrorKind::InvalidInput,
                path: "$".into(),
                message: "owner render-cache range is outside its source",
            })?;
    crate::read_text_render_cache_a0(bytes).map(Some)
}

#[derive(Clone, Debug, PartialEq)]
pub struct FootprintTextBox {
    pub text: String,
    pub start_x: f64,
    pub start_y: f64,
    pub end_x: f64,
    pub end_y: f64,
    pub margins: [f64; 4],
    pub angle: f64,
    pub polygon_points: Vec<[f64; 2]>,
    pub layer: String,
    pub locked: bool,
    pub effects: Option<KiCadTextEffects>,
    pub stroke_width: Option<f64>,
    pub stroke_kind: Option<String>,
    pub border: Option<bool>,
    pub knockout: Option<bool>,
    pub render_cache_range: Option<Range<usize>>,
    pub uuid: Option<String>,
    pub source_range: Range<usize>,
}

impl FootprintView<'_> {
    /// Standalone-owned custom values, excluding source-version standard/system fields.
    pub fn custom_parameters(&self) -> Result<std::collections::BTreeMap<String, String>, Error> {
        crate::pcb::standalone_parameter_values(
            self.source,
            &self.root,
            &self.properties,
            self.pcb_limits(),
        )
    }

    /// Classify one exact original property under this source file's version.
    pub fn primary_property_name(&self, name: &str) -> Result<Option<&'static str>, Error> {
        crate::pcb::standalone_primary_property_name(
            self.source,
            &self.root,
            name,
            self.pcb_limits(),
        )
    }

    /// Source-ordered exact primary values; missing and explicitly empty differ.
    pub fn effective_primary_values(
        &self,
    ) -> Result<std::collections::BTreeMap<String, String>, Error> {
        crate::pcb::standalone_primary_values(
            self.source,
            &self.root,
            &self.properties,
            &self.texts,
            self.pcb_limits(),
        )
    }

    /// Resolve authored primary slots into existing property records.
    pub fn effective_primary_fields(&self) -> Result<Vec<FootprintGraphicalProperty>, Error> {
        let mut rows = Vec::new();
        for name in ["Reference", "Value", "Description"] {
            if let Some(row) = self.effective_primary_field(name)? {
                rows.push(row);
            }
        }
        Ok(rows)
    }

    /// A per-slot read allows a caller to localize unsupported source history.
    pub fn effective_primary_field(
        &self,
        name: &str,
    ) -> Result<Option<FootprintGraphicalProperty>, Error> {
        Ok(crate::pcb::standalone_primary_fields(
            self.source,
            &self.root,
            &self.properties,
            &self.texts,
            self.pcb_limits(),
            name,
        )?
        .map(|value| FootprintGraphicalProperty {
            name: value.name,
            value: value.value,
            at_x: value.at.x,
            at_y: value.at.y,
            angle: value.angle,
            layer: value.layer,
            knockout: value.knockout,
            hidden: value.hidden,
            unlocked: value.unlocked,
            graphical: value.graphical,
            effects: value.effects,
            render_cache_range: value.render_cache_range,
            uuid: value.uuid,
            source_range: value.source_range,
        }))
    }

    /// Decode graphical property facts from their selected top-level spans.
    pub fn graphical_properties(
        &self,
    ) -> impl Iterator<Item = Result<FootprintGraphicalProperty, Error>> + '_ {
        self.properties.iter().map(|span| {
            let value = standalone_property_from_span(self.source, span, self.pcb_limits())?;
            Ok(FootprintGraphicalProperty {
                name: value.name,
                value: value.value,
                at_x: value.at.x,
                at_y: value.at.y,
                angle: value.angle,
                layer: value.layer,
                knockout: value.knockout,
                hidden: value.hidden,
                unlocked: value.unlocked,
                graphical: value.graphical,
                effects: value.effects,
                render_cache_range: value.render_cache_range,
                uuid: value.uuid,
                source_range: value.source_range,
            })
        })
    }

    /// Decode footprint-local `fp_text` carriers in source order.
    pub fn texts(&self) -> impl Iterator<Item = Result<FootprintText, Error>> + '_ {
        self.texts.iter().map(|span| {
            let value = standalone_text_from_span(self.source, span, self.pcb_limits())?;
            Ok(FootprintText {
                kind: value.kind,
                text: value.text,
                at_x: value.at.x,
                at_y: value.at.y,
                angle: value.angle,
                layer: value.layer,
                knockout: value.knockout,
                hidden: value.hidden,
                unlocked: value.unlocked,
                effects: value.effects,
                render_cache_range: value.render_cache_range,
                uuid: value.uuid,
                source_range: value.source_range,
            })
        })
    }

    /// Decode standalone `fp_text_box` carriers in source order.
    pub fn text_boxes(&self) -> impl Iterator<Item = Result<FootprintTextBox, Error>> + '_ {
        self.text_boxes.iter().map(|span| {
            let value = standalone_text_box_from_span(self.source, span, self.pcb_limits())?;
            Ok(FootprintTextBox {
                text: value.text,
                start_x: value.start.x,
                start_y: value.start.y,
                end_x: value.end.x,
                end_y: value.end.y,
                margins: value.margins,
                angle: value.angle,
                polygon_points: value
                    .polygon_points
                    .into_iter()
                    .map(|point| [point.x, point.y])
                    .collect(),
                layer: value.layer,
                locked: value.locked,
                effects: value.effects,
                stroke_width: value.stroke_width,
                stroke_kind: value.stroke_kind,
                border: value.border,
                knockout: value.knockout,
                render_cache_range: value.render_cache_range,
                uuid: value.uuid,
                source_range: value.source_range,
            })
        })
    }
}

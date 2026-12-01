//! The engine's public text contract: shaping inputs, shaped glyphs, outline
//! commands and the primitives they carry.
//!
//! Plain Rust + serde. The JSON shape (field names, enum strings, refused
//! unknown fields, optional `script`/`language`) is the one KiCad Monkey's
//! `ShapingRecord`/`OutlineVector` schemas publish, so records written against
//! those schemas decode into these types unchanged.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;

/// Integer exactly representable as an IEEE-754 double (|value| <= 2^53 - 1),
/// so it crosses JSON and JavaScript/WASM boundaries unchanged.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct SafeInteger(i64);

impl SafeInteger {
    /// Largest exactly representable integer.
    pub const MAX: i64 = 9_007_199_254_740_991;
    /// Smallest exactly representable integer.
    pub const MIN: i64 = -Self::MAX;

    pub const fn get(self) -> i64 {
        self.0
    }
}

impl TryFrom<i64> for SafeInteger {
    type Error = SafeIntegerError;

    fn try_from(value: i64) -> Result<Self, Self::Error> {
        if (Self::MIN..=Self::MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(SafeIntegerError { value })
        }
    }
}

impl From<i32> for SafeInteger {
    fn from(value: i32) -> Self {
        Self(i64::from(value))
    }
}

impl From<SafeInteger> for i64 {
    fn from(value: SafeInteger) -> Self {
        value.0
    }
}

impl<'de> Deserialize<'de> for SafeInteger {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = i64::deserialize(deserializer)?;
        Self::try_from(value).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SafeIntegerError {
    value: i64,
}

impl fmt::Display for SafeIntegerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} is outside the safe-integer range",
            self.value
        )
    }
}

impl std::error::Error for SafeIntegerError {}

/// Finite float64 value, including fractional CFF/CFF2 design coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct FiniteFloat(f64);

impl FiniteFloat {
    pub const fn get(self) -> f64 {
        self.0
    }
}

impl TryFrom<f64> for FiniteFloat {
    type Error = FiniteFloatError;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        if value.is_finite() {
            Ok(Self(value))
        } else {
            Err(FiniteFloatError { value })
        }
    }
}

impl<'de> Deserialize<'de> for FiniteFloat {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = f64::deserialize(deserializer)?;
        Self::try_from(value).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FiniteFloatError {
    value: f64,
}

impl fmt::Display for FiniteFloatError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} is not finite", self.value)
    }
}

impl std::error::Error for FiniteFloatError {}

/// Nonempty stable ASCII identifier for fonts and cases
/// (`^[A-Za-z0-9][A-Za-z0-9._:-]*$`).
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct StableTextId(String);

impl StableTextId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for StableTextId {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        self.as_str()
    }
}

impl fmt::Display for StableTextId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::str::FromStr for StableTextId {
    type Err = StableTextIdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let mut bytes = value.bytes();
        let valid = bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
            && bytes.all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-')
            });
        if valid {
            Ok(Self(value.to_owned()))
        } else {
            Err(StableTextIdError)
        }
    }
}

impl<'de> Deserialize<'de> for StableTextId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StableTextIdError;

impl fmt::Display for StableTextIdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("value is not a stable text identifier")
    }
}

impl std::error::Error for StableTextIdError {}

/// A transparent string newtype whose grammar the validators check.
macro_rules! string_newtype {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(
            Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl std::ops::Deref for $name {
            type Target = String;

            fn deref(&self) -> &String {
                &self.0
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }

        impl std::str::FromStr for $name {
            type Err = std::convert::Infallible;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                Ok(Self(value.to_owned()))
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(formatter)
            }
        }
    };
}

string_newtype!(
    /// Four-byte OpenType variation, feature or script tag (`^[ -~]{4}$`).
    OpenTypeTag
);
string_newtype!(
    /// Lowercase SHA-256 digest of one out-of-band font buffer (`^[0-9a-f]{64}$`).
    Sha256Hex
);

/// Shaping direction.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TextDirection {
    LeftToRight,
    RightToLeft,
    TopToBottom,
    BottomToTop,
}

/// HarfBuzz cluster level.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapingClusterLevel {
    MonotoneGraphemes,
    MonotoneCharacters,
    Characters,
}

/// HarfBuzz default-ignorable handling.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DefaultIgnorablePolicy {
    Normal,
    Preserve,
    Remove,
}

/// Explicit HarfBuzz buffer state; no ambient library defaults are implied.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShapingBufferProperties {
    pub beginning_of_text: bool,
    pub cluster_level: ShapingClusterLevel,
    pub default_ignorables: DefaultIgnorablePolicy,
    pub do_not_insert_dotted_circle: bool,
    pub end_of_text: bool,
    pub produce_safe_to_insert_tatweel: bool,
    pub produce_unsafe_to_concat: bool,
}

/// HarfBuzz-compatible feature range over half-open UTF-8 byte offsets.
/// Non-global endpoints are UTF-8 code-point boundaries. A global range is
/// start=0 and end=4294967295. HarfRust receives these values unchanged after
/// `UnicodeBuffer::push_str` assigns `char_indices` clusters.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShapingFeature {
    pub end: u32,
    pub start: u32,
    pub tag: OpenTypeTag,
    pub value: u32,
}

/// One ordered OpenType variation coordinate.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FontVariationCoordinate {
    pub axis: OpenTypeTag,
    pub value: FiniteFloat,
}

/// Complete deterministic shaping input for one run of text in one font.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShapingInput {
    pub buffer_properties: ShapingBufferProperties,
    pub direction: TextDirection,
    pub face_index: u32,
    pub features: Vec<ShapingFeature>,
    pub font_id: StableTextId,
    pub font_sha256: Sha256Hex,
    /// Nonempty BCP 47 language when supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// HarfBuzz `hb_font_set_scale` x value.
    pub scale_x: i32,
    /// HarfBuzz `hb_font_set_scale` y value.
    pub scale_y: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<OpenTypeTag>,
    pub text: String,
    /// Always `utf8_byte_offset`: clusters and feature ranges index UTF-8 bytes.
    pub text_index_unit: String,
    pub variations: Vec<FontVariationCoordinate>,
}

/// One shaped glyph in logical buffer order.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShapedGlyph {
    /// UTF-8 scalar-start byte offset into `ShapingInput.text`, as assigned by `push_str`.
    pub cluster: u32,
    pub glyph_id: u32,
    pub safe_to_insert_tatweel: bool,
    pub unsafe_to_break: bool,
    pub unsafe_to_concat: bool,
    pub x_advance: SafeInteger,
    pub x_offset: SafeInteger,
    pub y_advance: SafeInteger,
    pub y_offset: SafeInteger,
}

/// One glyph outline command in font design units.
///
/// `move_to` and `line_to` share one JSON shape, so either decodes into
/// [`OutlineCommand::MoveTo`]. The `kind` literal stays authoritative;
/// validators read it rather than the variant.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum OutlineCommand {
    MoveTo(OutlineMoveTo),
    LineTo(OutlineLineTo),
    QuadTo(OutlineQuadTo),
    CurveTo(OutlineCurveTo),
    Close(OutlineClose),
}

impl<'de> Deserialize<'de> for OutlineCommand {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct RawOutlineCommand {
            kind: String,
            x: Option<FiniteFloat>,
            y: Option<FiniteFloat>,
            control_x: Option<FiniteFloat>,
            control_y: Option<FiniteFloat>,
            control1_x: Option<FiniteFloat>,
            control1_y: Option<FiniteFloat>,
            control2_x: Option<FiniteFloat>,
            control2_y: Option<FiniteFloat>,
        }

        let raw = RawOutlineCommand::deserialize(deserializer)?;
        match (
            raw.x,
            raw.y,
            raw.control_x,
            raw.control_y,
            raw.control1_x,
            raw.control1_y,
            raw.control2_x,
            raw.control2_y,
        ) {
            (None, None, None, None, None, None, None, None) => {
                Ok(Self::Close(OutlineClose { kind: raw.kind }))
            }
            (Some(x), Some(y), None, None, None, None, None, None) => {
                Ok(Self::MoveTo(OutlineMoveTo {
                    kind: raw.kind,
                    x,
                    y,
                }))
            }
            (Some(x), Some(y), Some(control_x), Some(control_y), None, None, None, None) => {
                Ok(Self::QuadTo(OutlineQuadTo {
                    control_x,
                    control_y,
                    kind: raw.kind,
                    x,
                    y,
                }))
            }
            (
                Some(x),
                Some(y),
                None,
                None,
                Some(control1_x),
                Some(control1_y),
                Some(control2_x),
                Some(control2_y),
            ) => Ok(Self::CurveTo(OutlineCurveTo {
                control1_x,
                control1_y,
                control2_x,
                control2_y,
                kind: raw.kind,
                x,
                y,
            })),
            _ => Err(serde::de::Error::custom(
                "data did not match any variant of OutlineCommand",
            )),
        }
    }
}

impl From<OutlineMoveTo> for OutlineCommand {
    fn from(value: OutlineMoveTo) -> Self {
        Self::MoveTo(value)
    }
}

impl From<OutlineLineTo> for OutlineCommand {
    fn from(value: OutlineLineTo) -> Self {
        Self::LineTo(value)
    }
}

impl From<OutlineQuadTo> for OutlineCommand {
    fn from(value: OutlineQuadTo) -> Self {
        Self::QuadTo(value)
    }
}

impl From<OutlineCurveTo> for OutlineCommand {
    fn from(value: OutlineCurveTo) -> Self {
        Self::CurveTo(value)
    }
}

impl From<OutlineClose> for OutlineCommand {
    fn from(value: OutlineClose) -> Self {
        Self::Close(value)
    }
}

/// `{"kind": "move_to", "x", "y"}`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OutlineMoveTo {
    pub kind: String,
    pub x: FiniteFloat,
    pub y: FiniteFloat,
}

/// `{"kind": "line_to", "x", "y"}`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OutlineLineTo {
    pub kind: String,
    pub x: FiniteFloat,
    pub y: FiniteFloat,
}

/// `{"kind": "quad_to", "control_x", "control_y", "x", "y"}`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OutlineQuadTo {
    pub control_x: FiniteFloat,
    pub control_y: FiniteFloat,
    pub kind: String,
    pub x: FiniteFloat,
    pub y: FiniteFloat,
}

/// `{"kind": "curve_to", "control1_x", "control1_y", "control2_x", "control2_y", "x", "y"}`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OutlineCurveTo {
    pub control1_x: FiniteFloat,
    pub control1_y: FiniteFloat,
    pub control2_x: FiniteFloat,
    pub control2_y: FiniteFloat,
    pub kind: String,
    pub x: FiniteFloat,
    pub y: FiniteFloat,
}

/// `{"kind": "close"}`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OutlineClose {
    pub kind: String,
}

/// Stable semantic validation failure: a code, a JSON path and a message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidationError {
    pub code: &'static str,
    pub path: String,
    pub message: &'static str,
}

impl fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} at {}: {}",
            self.code, self.path, self.message
        )
    }
}

impl std::error::Error for ValidationError {}

/// Validate one shaping input before a shaper consumes caller-supplied font
/// bytes: UTF-8 byte-offset indexing, the font digest, variation axes, the
/// script tag, a nonempty language and half-open code-point feature ranges.
/// Paths are relative to the input (`$` is the input itself).
pub fn validate_shaping_input(input: &ShapingInput) -> Result<(), ValidationError> {
    if input.text_index_unit != "utf8_byte_offset" {
        return Err(error(
            "unsupported_contract",
            "$.text_index_unit",
            "shaping indices must use UTF-8 byte offsets",
        ));
    }
    validate_font_sha256(&input.font_sha256, "$.font_sha256")?;
    validate_font_variations(&input.variations, "$.variations")?;
    if input
        .script
        .as_ref()
        .is_some_and(|script| !valid_tag(&script.0))
    {
        return Err(error(
            "invalid_tag",
            "$.script",
            "script must be a printable four-byte OpenType tag",
        ));
    }
    if input.language.as_ref().is_some_and(String::is_empty) {
        return Err(error(
            "invalid_language",
            "$.language",
            "language must be nonempty when supplied",
        ));
    }
    validate_feature_indices(input)
}

/// Validate a font digest: 64 lowercase hexadecimal characters.
pub fn validate_font_sha256(value: &Sha256Hex, path: &str) -> Result<(), ValidationError> {
    if value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        Ok(())
    } else {
        Err(error(
            "invalid_hash",
            path,
            "SHA-256 must be 64 lowercase hexadecimal characters",
        ))
    }
}

/// Validate variation coordinates: printable four-byte axis tags, each once.
pub fn validate_font_variations(
    variations: &[FontVariationCoordinate],
    path: &str,
) -> Result<(), ValidationError> {
    let mut seen = HashSet::new();
    if variations
        .iter()
        .map(|variation| variation.axis.as_str())
        .any(|axis| !valid_tag(axis) || !seen.insert(axis))
    {
        Err(error(
            "invalid_variation",
            path,
            "variation axes must be printable, four-byte, and unique",
        ))
    } else {
        Ok(())
    }
}

fn validate_feature_indices(input: &ShapingInput) -> Result<(), ValidationError> {
    let text_bytes = u32::try_from(input.text.len()).map_err(|_| {
        error(
            "resource_limit",
            "$.text",
            "UTF-8 text length exceeds the shaping index range",
        )
    })?;
    let mut char_starts = HashSet::with_capacity(input.text.chars().count());
    char_starts.extend(input.text.char_indices().map(|(index, _)| index as u32));
    let mut feature_tags = HashSet::with_capacity(input.features.len());
    for (index, feature) in input.features.iter().enumerate() {
        if !valid_tag(&feature.tag.0) {
            return Err(error(
                "invalid_tag",
                format!("$.features[{index}].tag"),
                "feature must use a printable four-byte OpenType tag",
            ));
        }
        if !feature_tags.insert(feature.tag.0.as_str()) {
            return Err(error(
                "duplicate_feature_tag",
                format!("$.features[{index}].tag"),
                "feature tags must be unique at the shaping boundary",
            ));
        }
        let global = feature.start == 0 && feature.end == u32::MAX;
        let bounded = feature.start <= feature.end
            && valid_feature_endpoint(feature.start, text_bytes, &char_starts)
            && valid_feature_endpoint(feature.end, text_bytes, &char_starts);
        if !global && !bounded {
            return Err(error(
                "invalid_text_index",
                format!("$.features[{index}]"),
                "feature range must use half-open UTF-8 code-point boundaries",
            ));
        }
    }
    Ok(())
}

fn valid_feature_endpoint(value: u32, text_bytes: u32, char_starts: &HashSet<u32>) -> bool {
    value == text_bytes || char_starts.contains(&value)
}

fn valid_tag(value: &str) -> bool {
    value.len() == 4 && value.bytes().all(|byte| (b' '..=b'~').contains(&byte))
}

fn error(code: &'static str, path: impl Into<String>, message: &'static str) -> ValidationError {
    ValidationError {
        code,
        path: path.into(),
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The published JSON shape: field names, enum strings, absent optionals.
    #[test]
    fn shaping_input_keeps_the_published_json_shape() {
        let json = r#"{"buffer_properties":{"beginning_of_text":true,"cluster_level":"monotone_graphemes","default_ignorables":"normal","do_not_insert_dotted_circle":false,"end_of_text":true,"produce_safe_to_insert_tatweel":false,"produce_unsafe_to_concat":false},"direction":"left_to_right","face_index":0,"features":[{"end":4294967295,"start":0,"tag":"kern","value":1}],"font_id":"font.a","font_sha256":"0000000000000000000000000000000000000000000000000000000000000000","scale_x":2048,"scale_y":2048,"text":"Ab","text_index_unit":"utf8_byte_offset","variations":[{"axis":"wght","value":400.0}]}"#;
        let input: ShapingInput = serde_json::from_str(json).expect("decodes");
        assert_eq!(serde_json::to_string(&input).expect("encodes"), json);
        assert_eq!(validate_shaping_input(&input), Ok(()));
    }

    #[test]
    fn outline_line_to_decodes_into_the_shared_shape() {
        let command: OutlineCommand =
            serde_json::from_str(r#"{"kind":"line_to","x":1.0,"y":2.0}"#).expect("decodes");
        assert!(matches!(&command, OutlineCommand::MoveTo(value) if value.kind == "line_to"));
    }
}

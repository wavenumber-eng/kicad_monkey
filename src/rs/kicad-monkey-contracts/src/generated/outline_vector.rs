/// Error types.
pub mod error {
    /// Error from a `TryFrom` or `FromStr` implementation.
    pub struct ConversionError(::std::borrow::Cow<'static, str>);
    impl ::std::error::Error for ConversionError {}
    impl ::std::fmt::Display for ConversionError {
        fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> Result<(), ::std::fmt::Error> {
            ::std::fmt::Display::fmt(&self.0, f)
        }
    }
    impl ::std::fmt::Debug for ConversionError {
        fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> Result<(), ::std::fmt::Error> {
            ::std::fmt::Debug::fmt(&self.0, f)
        }
    }
    impl From<&'static str> for ConversionError {
        fn from(value: &'static str) -> Self {
            Self(value.into())
        }
    }
    impl From<String> for ConversionError {
        fn from(value: String) -> Self {
            Self(value.into())
        }
    }
}
///Absolute tolerance in the enclosing record's declared coordinate unit.
///
/// <details><summary>JSON schema</summary>
///
/// ```json
///{
///  "description": "Absolute tolerance in the enclosing record's declared coordinate unit.",
///  "type": "object",
///  "required": [
///    "absolute_tolerance",
///    "mode"
///  ],
///  "properties": {
///    "absolute_tolerance": {
///      "$ref": "#/$defs/NonNegativeFiniteFloat"
///    },
///    "mode": {
///      "type": "string",
///      "const": "absolute_tolerance"
///    }
///  },
///  "additionalProperties": false
///}
/// ```
/// </details>
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct AbsoluteToleranceComparisonPolicy {
    pub absolute_tolerance: crate::NonNegativeFiniteFloat,
    pub mode: ::std::string::String,
}
///`CoordinateComparisonPolicy`
///
/// <details><summary>JSON schema</summary>
///
/// ```json
///{
///  "anyOf": [
///    {
///      "$ref": "#/$defs/ExactComparisonPolicy"
///    },
///    {
///      "$ref": "#/$defs/AbsoluteToleranceComparisonPolicy"
///    }
///  ]
///}
/// ```
/// </details>
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, Debug)]
#[serde(untagged)]
pub enum CoordinateComparisonPolicy {
    ExactComparisonPolicy(ExactComparisonPolicy),
    AbsoluteToleranceComparisonPolicy(AbsoluteToleranceComparisonPolicy),
}
impl ::std::convert::From<ExactComparisonPolicy> for CoordinateComparisonPolicy {
    fn from(value: ExactComparisonPolicy) -> Self {
        Self::ExactComparisonPolicy(value)
    }
}
impl ::std::convert::From<AbsoluteToleranceComparisonPolicy> for CoordinateComparisonPolicy {
    fn from(value: AbsoluteToleranceComparisonPolicy) -> Self {
        Self::AbsoluteToleranceComparisonPolicy(value)
    }
}
///`ExactComparisonPolicy`
///
/// <details><summary>JSON schema</summary>
///
/// ```json
///{
///  "type": "object",
///  "required": [
///    "mode"
///  ],
///  "properties": {
///    "mode": {
///      "type": "string",
///      "const": "exact"
///    }
///  },
///  "additionalProperties": false
///}
/// ```
/// </details>
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ExactComparisonPolicy {
    pub mode: ::std::string::String,
}
///Raw glyph outline oracle in font units, separate from shaping and placement.
///
/// <details><summary>JSON schema</summary>
///
/// ```json
///{
///  "$id": "urn:wavenumber:schema:kicad_monkey.outline_vector:a0",
///  "title": "Outline vector a0",
///  "description": "Raw glyph outline oracle in font units, separate from shaping and placement.",
///  "type": "object",
///  "required": [
///    "case_id",
///    "commands",
///    "coordinate_comparison",
///    "coordinate_format",
///    "face_index",
///    "font_id",
///    "font_sha256",
///    "glyph_id",
///    "schema",
///    "type",
///    "units_per_em",
///    "variations",
///    "version"
///  ],
///  "properties": {
///    "case_id": {
///      "$ref": "#/$defs/StableTextId"
///    },
///    "commands": {
///      "type": "array",
///      "items": {
///        "$ref": "#/$defs/OutlineCommand"
///      }
///    },
///    "coordinate_comparison": {
///      "$ref": "#/$defs/CoordinateComparisonPolicy"
///    },
///    "coordinate_format": {
///      "type": "string",
///      "const": "font_design_units_f64"
///    },
///    "face_index": {
///      "type": "integer",
///      "maximum": 4294967295.0,
///      "minimum": 0.0
///    },
///    "font_id": {
///      "$ref": "#/$defs/StableTextId"
///    },
///    "font_sha256": {
///      "$ref": "#/$defs/Sha256Hex"
///    },
///    "glyph_id": {
///      "type": "integer",
///      "maximum": 4294967295.0,
///      "minimum": 0.0
///    },
///    "schema": {
///      "type": "string",
///      "const": "kicad_monkey.outline_vector.a0"
///    },
///    "type": {
///      "type": "string",
///      "const": "kicad_monkey.outline_vector"
///    },
///    "units_per_em": {
///      "$ref": "#/$defs/PositiveUint32"
///    },
///    "variations": {
///      "type": "array",
///      "items": {
///        "$ref": "#/$defs/FontVariationCoordinate"
///      }
///    },
///    "version": {
///      "type": "string",
///      "const": "a0"
///    }
///  },
///  "additionalProperties": false
///}
/// ```
/// </details>
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct OutlineVectorA0 {
    pub case_id: crate::StableTextId,
    pub commands: ::std::vec::Vec<::cad_text_realization::OutlineCommand>,
    pub coordinate_comparison: CoordinateComparisonPolicy,
    pub coordinate_format: ::std::string::String,
    pub face_index: u32,
    pub font_id: crate::StableTextId,
    pub font_sha256: ::cad_text_realization::Sha256Hex,
    pub glyph_id: u32,
    pub schema: ::std::string::String,
    #[serde(rename = "type")]
    pub type_: ::std::string::String,
    pub units_per_em: crate::PositiveU32,
    pub variations: ::std::vec::Vec<::cad_text_realization::FontVariationCoordinate>,
    pub version: ::std::string::String,
}

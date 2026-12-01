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
///Intermediate shaping oracle, intentionally separate from glyph outlines.
///
/// <details><summary>JSON schema</summary>
///
/// ```json
///{
///  "$id": "urn:wavenumber:schema:kicad_monkey.shaping_record:a0",
///  "title": "Shaping record a0",
///  "description": "Intermediate shaping oracle, intentionally separate from glyph outlines.",
///  "type": "object",
///  "required": [
///    "case_id",
///    "comparison",
///    "glyphs",
///    "input",
///    "schema",
///    "type",
///    "version"
///  ],
///  "properties": {
///    "case_id": {
///      "$ref": "#/$defs/StableTextId"
///    },
///    "comparison": {
///      "$ref": "#/$defs/ExactComparisonPolicy"
///    },
///    "glyphs": {
///      "type": "array",
///      "items": {
///        "$ref": "#/$defs/ShapedGlyph"
///      }
///    },
///    "input": {
///      "$ref": "#/$defs/ShapingInput"
///    },
///    "schema": {
///      "type": "string",
///      "const": "kicad_monkey.shaping_record.a0"
///    },
///    "type": {
///      "type": "string",
///      "const": "kicad_monkey.shaping_record"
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
pub struct ShapingRecordA0 {
    pub case_id: crate::StableTextId,
    pub comparison: ExactComparisonPolicy,
    pub glyphs: ::std::vec::Vec<::cad_text_realization::ShapedGlyph>,
    pub input: ::cad_text_realization::ShapingInput,
    pub schema: ::std::string::String,
    #[serde(rename = "type")]
    pub type_: ::std::string::String,
    pub version: ::std::string::String,
}

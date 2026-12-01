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
///Schematic plot operation. Source bytes are out of band.
///
/// <details><summary>JSON schema</summary>
///
/// ```json
///{
///  "$id": "urn:wavenumber:schema:kicad_monkey.schematic_plot.request:a0",
///  "title": "Schematic plot request a0",
///  "description": "Schematic plot operation. Source bytes are out of band.",
///  "type": "object",
///  "required": [
///    "default_line_width_nm",
///    "sheet_count",
///    "sheet_index",
///    "sheet_name",
///    "sheet_path",
///    "text_offset_ratio",
///    "type",
///    "version",
///    "worksheet_mode"
///  ],
///  "properties": {
///    "default_line_width_nm": {
///      "$ref": "#/$defs/SchematicDefaultLineWidthNm"
///    },
///    "document_id": {
///      "type": "string"
///    },
///    "sheet_count": {
///      "$ref": "#/$defs/SchematicPositiveUint32"
///    },
///    "sheet_index": {
///      "$ref": "#/$defs/SchematicPositiveUint32"
///    },
///    "sheet_name": {
///      "type": "string"
///    },
///    "sheet_path": {
///      "type": "string"
///    },
///    "source_path": {
///      "type": "string"
///    },
///    "text_offset_ratio": {
///      "$ref": "#/$defs/SchematicTextOffsetRatio"
///    },
///    "text_variables": {
///      "type": "array",
///      "items": {
///        "$ref": "#/$defs/SchematicTextVariable"
///      }
///    },
///    "type": {
///      "type": "string",
///      "const": "kicad_monkey.schematic_plot.request"
///    },
///    "version": {
///      "type": "string",
///      "const": "a0"
///    },
///    "worksheet_mode": {
///      "$ref": "#/$defs/SchematicWorksheetMode"
///    }
///  },
///  "additionalProperties": false
///}
/// ```
/// </details>
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct SchematicPlotRequestA0 {
    pub default_line_width_nm: crate::SchematicDefaultLineWidthNm,
    #[serde(
        default,
        deserialize_with = "crate::deserialize_present_nonnull",
        skip_serializing_if = "::std::option::Option::is_none"
    )]
    pub document_id: ::std::option::Option<::std::string::String>,
    pub sheet_count: ::std::num::NonZeroU32,
    pub sheet_index: ::std::num::NonZeroU32,
    pub sheet_name: ::std::string::String,
    pub sheet_path: ::std::string::String,
    #[serde(
        default,
        deserialize_with = "crate::deserialize_present_nonnull",
        skip_serializing_if = "::std::option::Option::is_none"
    )]
    pub source_path: ::std::option::Option<::std::string::String>,
    pub text_offset_ratio: crate::NonNegativeFiniteFloat,
    #[serde(default, skip_serializing_if = "::std::vec::Vec::is_empty")]
    pub text_variables: ::std::vec::Vec<SchematicTextVariable>,
    #[serde(rename = "type")]
    pub type_: ::std::string::String,
    pub version: ::std::string::String,
    pub worksheet_mode: SchematicWorksheetMode,
}
///One exact-case project text variable supplied by the caller.
///
/// <details><summary>JSON schema</summary>
///
/// ```json
///{
///  "description": "One exact-case project text variable supplied by the caller.",
///  "type": "object",
///  "required": [
///    "name",
///    "value"
///  ],
///  "properties": {
///    "name": {
///      "type": "string"
///    },
///    "value": {
///      "type": "string"
///    }
///  },
///  "additionalProperties": false
///}
/// ```
/// </details>
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct SchematicTextVariable {
    pub name: ::std::string::String,
    pub value: ::std::string::String,
}
///Selection of the drawing-sheet byte sidecar supplied out of band.
///
/// <details><summary>JSON schema</summary>
///
/// ```json
///{
///  "description": "Selection of the drawing-sheet byte sidecar supplied out of band.",
///  "type": "string",
///  "enum": [
///    "default",
///    "provided"
///  ]
///}
/// ```
/// </details>
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Copy,
    Debug,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd,
)]
pub enum SchematicWorksheetMode {
    #[serde(rename = "default")]
    Default,
    #[serde(rename = "provided")]
    Provided,
}
impl ::std::fmt::Display for SchematicWorksheetMode {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match *self {
            Self::Default => f.write_str("default"),
            Self::Provided => f.write_str("provided"),
        }
    }
}
impl ::std::str::FromStr for SchematicWorksheetMode {
    type Err = self::error::ConversionError;
    fn from_str(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        match value {
            "default" => Ok(Self::Default),
            "provided" => Ok(Self::Provided),
            _ => Err("invalid value".into()),
        }
    }
}
impl ::std::convert::TryFrom<&str> for SchematicWorksheetMode {
    type Error = self::error::ConversionError;
    fn try_from(value: &str) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<&::std::string::String> for SchematicWorksheetMode {
    type Error = self::error::ConversionError;
    fn try_from(
        value: &::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<::std::string::String> for SchematicWorksheetMode {
    type Error = self::error::ConversionError;
    fn try_from(
        value: ::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}

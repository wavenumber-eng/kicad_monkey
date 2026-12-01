//! Standard JSON grammar plus bounded borrowed values preserves every occurrence.
use super::*;
use serde::{
    Deserialize,
    de::{MapAccess, SeqAccess, Visitor},
};
use serde_json::value::RawValue;
use std::{collections::BTreeSet, fmt, ops::Range};

pub(super) fn observe(
    source: &str,
    limits: ManufacturingObservationLimits,
    result: &mut ManufacturingOutputObservations,
) {
    // The manufacturing reader keeps its own JSON budget; project reading has
    // only a stack-safety bound (#612).
    let shape = crate::project::json_preflight::json_shape(source);
    if shape.nodes > limits.json_nodes || shape.depth > 64 {
        result.diagnose(
            0..source.len(),
            format!(
                "Gerber job JSON budget: {} values nested {} deep exceed the {} value, 64 level budget",
                shape.nodes, shape.depth, limits.json_nodes
            ),
        );
        return;
    }
    let root: RawObject<'_> = match serde_json::from_str(source) {
        Ok(root) => root,
        Err(error) => {
            result.diagnose(
                0..source.len(),
                format!("Invalid Gerber job object: {error}"),
            );
            return;
        }
    };
    let groups: Vec<_> = root
        .0
        .iter()
        .filter(|(key, _)| key == "FilesAttributes")
        .collect();
    if groups.is_empty() {
        result.diagnose(
            0..source.len(),
            "Gerber job has no FilesAttributes declaration".into(),
        );
    }
    for (_, group) in &groups {
        observe_group(source, group, limits, result);
    }
    if groups.len() > 1 {
        result.diagnose(
            0..source.len(),
            "Duplicate FilesAttributes groups retained without an authoritative join".into(),
        );
        for file in &mut result.files {
            file.coherent = false;
        }
    }
    diagnose_duplicate_paths(result);
}

fn observe_group(
    source: &str,
    raw: &RawValue,
    limits: ManufacturingObservationLimits,
    result: &mut ManufacturingOutputObservations,
) {
    let rows: RawArray<'_> = match serde_json::from_str(raw.get()) {
        Ok(rows) => rows,
        Err(error) => {
            result.diagnose(
                range(source, raw),
                format!("Invalid FilesAttributes array: {error}"),
            );
            return;
        }
    };
    for row in rows.0 {
        if result.files.len() >= limits.records {
            result.diagnose(
                range(source, row),
                "Gerber job records exceed their observation budget".into(),
            );
            break;
        }
        observe_row(source, row, limits, result);
    }
}

fn observe_row(
    source: &str,
    raw: &RawValue,
    limits: ManufacturingObservationLimits,
    result: &mut ManufacturingOutputObservations,
) {
    let row: RawObject<'_> = match serde_json::from_str(raw.get()) {
        Ok(row) => row,
        Err(error) => {
            result.diagnose(
                range(source, raw),
                format!("Invalid FilesAttributes object: {error}"),
            );
            return;
        }
    };
    let mut file = ManufacturingFileObservation {
        range: range(source, raw),
        path: None,
        attributes: Vec::new(),
        coherent: true,
    };
    let mut seen = BTreeSet::new();
    for (name, value) in row.0 {
        if !matches!(name.as_str(), "Path" | "FileFunction" | "FilePolarity") {
            continue;
        }
        if !seen.insert(name.clone()) {
            file.coherent = false;
            result.diagnose(
                range(source, value),
                format!("Duplicate Gerber job {name} retained without first/last-wins authority"),
            );
        }
        let text = match bounded_string(value, limits.string_bytes) {
            Ok(text) => text,
            Err(error) => {
                file.coherent = false;
                result.diagnose(range(source, value), format!("Gerber job {name}: {error}"));
                continue;
            }
        };
        if name == "Path" {
            if file.path.is_none() {
                file.path = Some(text);
            }
        } else {
            file.attributes.push(attribute(
                &name,
                text,
                range(source, value),
                ManufacturingObservationOrigin::GerberJob,
                true,
            ));
        }
    }
    if file.path.as_ref().is_none_or(|path| path.is_empty()) {
        file.coherent = false;
        result.diagnose(
            file.range.clone(),
            "Gerber job row requires an explicit nonempty Path".into(),
        );
    }
    result.files.push(file);
}

fn diagnose_duplicate_paths(result: &mut ManufacturingOutputObservations) {
    let mut counts = std::collections::BTreeMap::new();
    for file in &result.files {
        if let Some(path) = &file.path {
            *counts.entry(path.clone()).or_insert(0usize) += 1;
        }
    }
    let mut diagnostics = Vec::new();
    for file in &mut result.files {
        if file.path.as_ref().is_some_and(|path| counts[path] > 1) {
            file.coherent = false;
            diagnostics.push((
                file.range.clone(),
                format!(
                    "Duplicate Gerber job Path {:?} has no unique association",
                    file.path
                ),
            ));
        }
    }
    for (range, message) in diagnostics {
        result.diagnose(range, message);
    }
}

fn bounded_string(raw: &RawValue, limit: usize) -> Result<String, String> {
    // The raw limit precedes allocation; decoded strings cannot exceed it.
    if raw.get().len() > limit {
        return Err("declaration exceeds its raw string budget".into());
    }
    serde_json::from_str::<String>(raw.get())
        .map_err(|error| format!("expected a JSON string: {error}"))
}

fn range(source: &str, raw: &RawValue) -> Range<usize> {
    // Every RawValue is borrowed from the original immutable source (never reserialized).
    let start = raw
        .get()
        .as_ptr()
        .addr()
        .saturating_sub(source.as_ptr().addr());
    start..start.saturating_add(raw.get().len())
}

struct RawObject<'a>(Vec<(String, &'a RawValue)>);
impl<'de> Deserialize<'de> for RawObject<'de> {
    fn deserialize<D: serde::Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        decoder.deserialize_map(ObjectVisitor)
    }
}
struct ObjectVisitor;
impl<'de> Visitor<'de> for ObjectVisitor {
    type Value = RawObject<'de>;
    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a bounded JSON object with retained member occurrences")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut members = Vec::new();
        while let Some(name) = map.next_key::<String>()? {
            if members.len() >= 8192 || name.len() > 4096 {
                return Err(serde::de::Error::custom(
                    "JSON object exceeds its member/key budget",
                ));
            }
            members.push((name, map.next_value::<&'de RawValue>()?));
        }
        Ok(RawObject(members))
    }
}
struct RawArray<'a>(Vec<&'a RawValue>);
impl<'de> Deserialize<'de> for RawArray<'de> {
    fn deserialize<D: serde::Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        decoder.deserialize_seq(ArrayVisitor)
    }
}
struct ArrayVisitor;
impl<'de> Visitor<'de> for ArrayVisitor {
    type Value = RawArray<'de>;
    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a bounded JSON array of raw occurrences")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Self::Value, A::Error> {
        let mut values = Vec::new();
        while let Some(value) = sequence.next_element::<&'de RawValue>()? {
            if values.len() >= 8192 {
                return Err(serde::de::Error::custom(
                    "JSON array exceeds its record budget",
                ));
            }
            values.push(value);
        }
        Ok(RawArray(values))
    }
}

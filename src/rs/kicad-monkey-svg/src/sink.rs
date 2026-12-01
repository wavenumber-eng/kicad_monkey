use crate::{SvgError, SvgErrorKind};
use std::collections::{HashMap, HashSet};

pub(crate) struct SvgSink {
    output: String,
    elements: usize,
    work: usize,
    /// Each nonempty id in document order, with the output offset just after
    /// its value, where a repeat's suffix goes.
    ids: Vec<(usize, String)>,
}

impl SvgSink {
    /// KiCad writes plots of any size, so the sink has no ceilings (#612).
    pub(crate) fn new() -> Self {
        Self {
            output: String::new(),
            elements: 0,
            work: 0,
            ids: Vec::new(),
        }
    }

    pub(crate) fn raw(&mut self, value: &str) -> Result<(), SvgError> {
        self.work += value.len();
        self.output.push_str(value);
        Ok(())
    }

    pub(crate) fn escaped(&mut self, value: &str) -> Result<(), SvgError> {
        reject_xml_controls(value)?;
        let mut span_start = 0_usize;
        for (index, byte) in value.bytes().enumerate() {
            let replacement = match byte {
                b'&' => "&amp;",
                b'<' => "&lt;",
                b'>' => "&gt;",
                b'"' => "&quot;",
                b'\'' => "&apos;",
                _ => continue,
            };
            if span_start < index {
                self.raw(&value[span_start..index])?;
            }
            self.raw(replacement)?;
            span_start = index + 1;
        }
        if span_start < value.len() {
            self.raw(&value[span_start..])?;
        }
        Ok(())
    }

    pub(crate) fn attribute(&mut self, name: &str, value: &str) -> Result<(), SvgError> {
        self.raw(" ")?;
        self.raw(name)?;
        self.raw("=\"")?;
        self.escaped(value)?;
        self.raw("\"")
    }

    /// A nonempty `id`. A repeat (a source that repeats a uuid) is written as
    /// is and renamed by `finish`, never refused.
    pub(crate) fn id_attribute(&mut self, value: &str) -> Result<(), SvgError> {
        if value.is_empty() {
            return Ok(());
        }
        self.raw(" id=\"")?;
        self.escaped(value)?;
        self.ids.push((self.output.len(), value.to_owned()));
        self.raw("\"")
    }

    /// The ids `finish` renames, one entry per later repeat, in document order.
    pub(crate) fn repeated_ids(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        self.ids
            .iter()
            .filter(|(_, id)| !seen.insert(id.as_str()))
            .map(|(_, id)| id.clone())
            .collect()
    }

    /// Rename each later element that repeats an id `<id>-2`, `<id>-3`, ...
    /// in document order, skipping a suffix another id in the document
    /// already uses. Nothing the renderer writes refers to these ids.
    fn suffix_repeated_ids(&mut self) {
        let mut taken = self
            .ids
            .iter()
            .map(|(_, id)| id.clone())
            .collect::<HashSet<_>>();
        if taken.len() == self.ids.len() {
            return;
        }
        let mut seen = HashSet::new();
        let mut last = HashMap::<&str, usize>::new();
        let mut inserts = Vec::new();
        for (at, id) in &self.ids {
            if seen.insert(id.as_str()) {
                continue;
            }
            let mut number = last.get(id.as_str()).copied().unwrap_or(1) + 1;
            while taken.contains(&format!("{id}-{number}")) {
                number += 1;
            }
            last.insert(id, number);
            taken.insert(format!("{id}-{number}"));
            inserts.push((*at, format!("-{number}")));
        }
        // One pass: the ids are in document order, so their offsets ascend.
        let extra = inserts
            .iter()
            .map(|(_, suffix)| suffix.len())
            .sum::<usize>();
        let mut output = String::with_capacity(self.output.len() + extra);
        let mut copied = 0;
        for (at, suffix) in inserts {
            output.push_str(&self.output[copied..at]);
            output.push_str(&suffix);
            copied = at;
        }
        output.push_str(&self.output[copied..]);
        self.output = output;
    }

    pub(crate) fn element(&mut self) -> Result<(), SvgError> {
        self.elements += 1;
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<(String, usize, usize), SvgError> {
        self.suffix_repeated_ids();
        if self.output.is_empty() {
            Err(SvgError::new(
                SvgErrorKind::Serialization,
                "SVG serializer produced no output",
            ))
        } else {
            Ok((self.output, self.elements, self.work))
        }
    }
}

fn reject_xml_controls(value: &str) -> Result<(), SvgError> {
    if value.chars().any(|character| {
        let code = character as u32;
        (code < 0x20 && !matches!(character, '\t' | '\n' | '\r')) || matches!(code, 0xFFFE | 0xFFFF)
    }) {
        Err(SvgError::new(
            SvgErrorKind::Serialization,
            "text contains an XML 1.0 control character",
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::SvgSink;

    #[test]
    fn repeated_ids_take_free_suffixes_and_xml_noncharacters_fail_closed() {
        let mut sink = SvgSink::new();
        for id in ["", "owned", "owned", "owned-2", "owned"] {
            sink.raw("<g").expect("group");
            sink.id_attribute(id).expect("an id is never refused");
            sink.raw("/>").expect("group end");
        }
        assert_eq!(sink.repeated_ids(), ["owned", "owned"]);
        assert!(sink.escaped("\u{fffe}").is_err());
        assert!(sink.escaped("\u{ffff}").is_err());
        let (output, _, _) = sink.finish().expect("finished output");
        // The second element skips -2, which another element already uses.
        assert_eq!(
            output,
            r#"<g/><g id="owned"/><g id="owned-3"/><g id="owned-2"/><g id="owned-4"/>"#
        );
    }

    #[test]
    fn escaped_writes_utf8_spans_and_exact_xml_entities() {
        let mut sink = SvgSink::new();
        sink.escaped("café & <tag attr=\"x\">'ok'")
            .expect("escaped text");
        let (output, _, _) = sink.finish().expect("finished output");
        assert_eq!(
            output,
            "café &amp; &lt;tag attr=&quot;x&quot;&gt;&apos;ok&apos;"
        );
    }
}

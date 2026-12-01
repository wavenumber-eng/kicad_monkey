//! Observe only complete TF commands and exact KiCad structured comment commands.
use super::*;

pub(super) fn observe(
    source: &str,
    limits: ManufacturingObservationLimits,
    result: &mut ManufacturingOutputObservations,
) {
    let mut state = Reader {
        source,
        limits,
        result,
        position: 0,
        commands: 0,
        header: true,
        file: ManufacturingFileObservation {
            range: 0..source.len(),
            path: None,
            attributes: Vec::new(),
            coherent: true,
        },
    };
    state.scan();
    state.result.files.push(state.file);
}

struct Reader<'a> {
    source: &'a str,
    limits: ManufacturingObservationLimits,
    result: &'a mut ManufacturingOutputObservations,
    position: usize,
    commands: usize,
    header: bool,
    file: ManufacturingFileObservation,
}

impl Reader<'_> {
    fn scan(&mut self) {
        while self.position < self.source.len() {
            let tail = &self.source[self.position..];
            self.position += tail.len() - tail.trim_start_matches(char::is_whitespace).len();
            if self.position == self.source.len() {
                break;
            }
            if self.source.as_bytes()[self.position] == b'%' {
                if !self.parameter_block() {
                    break;
                }
            } else if !self.standard_command() {
                break;
            }
        }
    }

    fn parameter_block(&mut self) -> bool {
        let start = self.position;
        let Some(length) = self.source[start + 1..].find('%') else {
            self.invalid(start..self.source.len(), "Unclosed Gerber parameter block");
            return false;
        };
        let end = start + 1 + length;
        let block = &self.source[start + 1..end];
        // Aperture macro content is its own grammar, not a sequence of TF commands.
        if block.trim_start().starts_with("AM") {
            self.position = end + 1;
            return self.bump_command(start..end + 1);
        }
        if !block.trim_end().ends_with('*') {
            self.invalid(
                start..end + 1,
                "Gerber parameter block has no complete command terminator",
            );
            self.position = end + 1;
            return true;
        }
        let Some(content) = block.trim().strip_suffix('*') else {
            return false;
        };
        if content.contains('*') {
            self.header = false;
            self.invalid(
                start..end + 1,
                "Mixed parameter commands are outside the qualified singleton attribute context",
            );
        } else if !content.starts_with("TF.") {
            // These native header configuration blocks have no nested command language.
            // All other non-metadata blocks stay opaque and cannot restore header authority.
            if !["FS", "MO", "AD"]
                .iter()
                .any(|prefix| content.starts_with(prefix))
            {
                self.header = false;
            }
            self.position = end + 1;
            return self.bump_command(start..end + 1);
        }
        let mut offset = start + 1;
        for command in block.split_inclusive('*') {
            if !self.bump_command(offset..offset + command.len()) {
                return false;
            }
            let text = command.trim_end_matches('*').trim();
            self.consume_attribute(
                text,
                offset..offset + command.len(),
                ManufacturingObservationOrigin::GerberAttribute,
            );
            offset += command.len();
        }
        self.position = end + 1;
        true
    }

    fn standard_command(&mut self) -> bool {
        let start = self.position;
        let Some(length) = self.source[start..].find('*') else {
            self.invalid(start..self.source.len(), "Unclosed Gerber command");
            return false;
        };
        let end = start + length + 1;
        if !self.bump_command(start..end) {
            return false;
        }
        let command = self.source[start..end - 1].trim();
        if let Some(attribute) = command.strip_prefix("G04 #@! ") {
            self.consume_attribute(
                attribute,
                start..end,
                ManufacturingObservationOrigin::KiCadStructuredComment,
            );
        } else if !command.starts_with("G04") {
            if self.header && !known_body_command(command) {
                self.invalid(
                    start..end,
                    "Unsupported standard header command; later declarations remain raw-only",
                );
            }
            self.header = false;
        }
        self.position = end;
        true
    }

    fn bump_command(&mut self, range: std::ops::Range<usize>) -> bool {
        self.commands += 1;
        if self.commands > self.limits.commands {
            self.invalid(range, "Gerber command count exceeds its observation budget");
            return false;
        }
        true
    }

    fn consume_attribute(
        &mut self,
        command: &str,
        range: std::ops::Range<usize>,
        origin: ManufacturingObservationOrigin,
    ) {
        let Some(fields) = command.strip_prefix("TF.") else {
            return;
        };
        let Some((name, raw)) = fields.split_once(',') else {
            if matches!(fields, "FileFunction" | "FilePolarity") {
                self.invalid(range, "Manufacturing attribute has no value");
            }
            return;
        };
        if !matches!(name, "FileFunction" | "FilePolarity") {
            return;
        }
        if raw.len() > self.limits.string_bytes || self.file.attributes.len() >= self.limits.records
        {
            self.invalid(
                range,
                "Manufacturing attribute exceeds its count/string budget",
            );
            return;
        }
        if self
            .file
            .attributes
            .iter()
            .any(|attribute| attribute.name == name)
        {
            self.invalid(
                range.clone(),
                "Duplicate manufacturing attribute retained without first/last-wins authority",
            );
        }
        let value = attribute(name, raw.to_owned(), range.clone(), origin, self.header);
        if !self.header {
            self.invalid(
                range,
                "Manufacturing attribute is outside the declared header",
            );
        }
        self.file.attributes.push(value);
    }

    fn invalid(&mut self, range: std::ops::Range<usize>, message: &str) {
        self.file.coherent = false;
        // The source-byte/command ceilings also bound scanning after malformed input.
        if self.result.diagnostics.len() < self.limits.records {
            self.result.diagnose(range, message.into());
        }
    }
}

fn known_body_command(command: &str) -> bool {
    command.starts_with(['X', 'Y', 'I', 'J', 'D'])
        || [
            "G01", "G02", "G03", "G1", "G2", "G3", "G36", "G37", "G70", "G71", "G74", "G75", "G90",
            "G91", "M02",
        ]
        .iter()
        .any(|prefix| command.starts_with(prefix))
}

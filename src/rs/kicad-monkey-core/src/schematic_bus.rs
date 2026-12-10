//! Bounded KiCad schematic bus-label parsing and expansion.

mod contract;

pub use contract::{
    SchematicBusExpansionError, SchematicBusExpansionErrorKind, SchematicBusPattern,
    canonical_bus_member_name,
};

use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hash};

pub fn parse_schematic_bus_vector(
    text: &str,
) -> Result<Option<SchematicBusPattern>, SchematicBusExpansionError> {
    let Some(vector) = parse_vector_syntax(text) else {
        return Ok(None);
    };
    let count = vector_member_count(&vector)?;
    let mut members = Vec::new();
    members
        .try_reserve_exact(count)
        .map_err(|_| resource_error("bus vector member allocation failed"))?;
    for index in vector.begin..=vector.end {
        let member = format!("{}{}{}", vector.prefix, index, vector.suffix);
        members.push(member);
    }
    Ok(Some(SchematicBusPattern {
        prefix: vector.prefix,
        members,
    }))
}

fn vector_member_count(vector: &VectorSyntax) -> Result<usize, SchematicBusExpansionError> {
    let count = vector
        .end
        .checked_sub(vector.begin)
        .and_then(|distance| distance.checked_add(1))
        .ok_or_else(|| resource_error("bus vector member count overflowed"))?;
    usize::try_from(count).map_err(|_| resource_error("bus vector member count exceeds usize"))
}

pub fn parse_schematic_bus_group(
    text: &str,
) -> Result<Option<SchematicBusPattern>, SchematicBusExpansionError> {
    parse_group_syntax(text, true)
}

pub fn is_schematic_bus_label(text: &str) -> Result<bool, SchematicBusExpansionError> {
    if parse_vector_syntax(text).is_some() {
        return Ok(true);
    }
    Ok(parse_group_syntax(text, false)?.is_some())
}

/// Expand vector, group, and alias bus expressions without recursive calls.
///
/// An alias met again inside its own expansion is one scalar member (tracked
/// internally by `SchematicBusExpansion::repeated_aliases`).
pub fn expand_schematic_bus_label(
    text: &str,
    aliases: &HashMap<String, Vec<String>>,
) -> Result<Vec<String>, SchematicBusExpansionError> {
    Ok(expand_schematic_bus_label_from_map(text, aliases)?.members)
}

/// One bus label's expansion.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct SchematicBusExpansion {
    pub(crate) members: Vec<String>,
    /// Aliases met again inside their own expansion, in the order met. KiCad
    /// looks a name up as an alias only where it is a bus group member
    /// (`eeschema/sch_connection.cpp:184-205`) and configures each alias member
    /// as a label, so a bare member name is a plain net there. An alias member
    /// written as a bus group (`{OTHER}`) can still re-enter alias expansion;
    /// a repeated alias stays a scalar member and reports `bus_alias_cycle`.
    pub(crate) repeated_aliases: Vec<String>,
}

pub(crate) fn expand_schematic_bus_label_from_map<K, V, S>(
    text: &str,
    aliases: &HashMap<K, V, S>,
) -> Result<SchematicBusExpansion, SchematicBusExpansionError>
where
    K: Borrow<str> + Eq + Hash,
    V: AsRef<[String]>,
    S: BuildHasher,
{
    ExpansionState {
        aliases,
        output: Vec::new(),
        repeated_aliases: Vec::new(),
        active_aliases: HashSet::new(),
        stack: Vec::new(),
    }
    .run(text)
}

struct ExpansionState<'a, K, V, S> {
    aliases: &'a HashMap<K, V, S>,
    output: Vec<String>,
    repeated_aliases: Vec<String>,
    active_aliases: HashSet<&'a str>,
    stack: Vec<ExpansionTask<'a>>,
}

impl<'a, K, V, S> ExpansionState<'a, K, V, S>
where
    K: Borrow<str> + Eq + Hash,
    V: AsRef<[String]>,
    S: BuildHasher,
{
    fn run(mut self, text: &str) -> Result<SchematicBusExpansion, SchematicBusExpansionError> {
        self.push_borrowed_expand(text, "", 0)?;
        while let Some(task) = self.stack.pop() {
            match task {
                ExpansionTask::LeaveAlias(alias) => {
                    self.active_aliases.remove(alias);
                }
                ExpansionTask::Expand {
                    text,
                    qualifier,
                    depth,
                    allow_alias,
                } => self.expand(text, qualifier, depth, allow_alias)?,
            }
        }
        Ok(SchematicBusExpansion {
            members: self.output,
            repeated_aliases: self.repeated_aliases,
        })
    }

    fn expand(
        &mut self,
        text: String,
        qualifier: String,
        depth: usize,
        allow_alias: bool,
    ) -> Result<(), SchematicBusExpansionError> {
        if allow_alias
            && let Some((alias_name, members)) = self.aliases.get_key_value(text.as_str())
        {
            let alias_name = alias_name.borrow();
            let members = members.as_ref();
            if members.is_empty() {
                return Ok(());
            }
            if self.active_aliases.contains(alias_name) {
                self.repeated_aliases.push(alias_name.to_owned());
                return push_qualified_output(&mut self.output, &qualifier, &text);
            }
            let child_depth = self.child_depth(depth)?;
            self.active_aliases.insert(alias_name);
            self.push_task(ExpansionTask::LeaveAlias(alias_name))?;
            let mut qualifier = Some(qualifier);
            for (offset, member) in members.iter().rev().enumerate() {
                let child_qualifier = take_last_or_clone(&mut qualifier, offset, members.len())?;
                // Match KiCad's SCH_CONNECTION::ConfigureFromLabel (sch_connection.cpp:184-205):
                // alias members are configured as labels, not looked up as bare aliases.
                self.push_task(ExpansionTask::Expand {
                    text: member.clone(),
                    qualifier: child_qualifier,
                    depth: child_depth,
                    allow_alias: false,
                })?;
            }
            return Ok(());
        }
        if let Some(vector) = parse_vector_syntax(&text) {
            return self.expand_vector(&vector, &qualifier);
        }
        if let Some(group) = parse_schematic_bus_group(&text)? {
            let child_depth = self.child_depth(depth)?;
            let mut nested_qualifier = Some(join_qualifier(&qualifier, &group.prefix));
            let member_count = group.members.len();
            for (offset, member) in group.members.into_iter().rev().enumerate() {
                let child_qualifier =
                    take_last_or_clone(&mut nested_qualifier, offset, member_count)?;
                self.push_task(ExpansionTask::Expand {
                    text: member,
                    qualifier: child_qualifier,
                    depth: child_depth,
                    allow_alias: true,
                })?;
            }
            return Ok(());
        }
        push_qualified_output(&mut self.output, &qualifier, &text)
    }

    fn expand_vector(
        &mut self,
        vector: &VectorSyntax,
        qualifier: &str,
    ) -> Result<(), SchematicBusExpansionError> {
        let count = vector_member_count(vector)?;
        self.output
            .try_reserve(count)
            .map_err(|_| resource_error("bus member allocation failed"))?;
        for index in vector.begin..=vector.end {
            let member = format!("{}{}{}", vector.prefix, index, vector.suffix);
            self.output.push(qualify(qualifier, &member));
        }
        Ok(())
    }

    fn push_task(&mut self, task: ExpansionTask<'a>) -> Result<(), SchematicBusExpansionError> {
        push_task(&mut self.stack, task)
    }

    fn push_borrowed_expand(
        &mut self,
        text: &str,
        qualifier: &str,
        depth: usize,
    ) -> Result<(), SchematicBusExpansionError> {
        self.push_task(ExpansionTask::Expand {
            text: text.to_owned(),
            qualifier: qualifier.to_owned(),
            depth,
            allow_alias: true,
        })
    }

    fn child_depth(&self, depth: usize) -> Result<usize, SchematicBusExpansionError> {
        let child = depth
            .checked_add(1)
            .ok_or_else(|| resource_error("bus expansion nesting overflowed"))?;
        Ok(child)
    }
}

fn take_last_or_clone(
    value: &mut Option<String>,
    offset: usize,
    count: usize,
) -> Result<String, SchematicBusExpansionError> {
    if offset + 1 == count {
        value
            .take()
            .ok_or_else(|| resource_error("bus expansion qualifier state is missing"))
    } else {
        value
            .as_ref()
            .cloned()
            .ok_or_else(|| resource_error("bus expansion qualifier state is missing"))
    }
}

#[derive(Debug)]
enum ExpansionTask<'a> {
    Expand {
        text: String,
        qualifier: String,
        depth: usize,
        allow_alias: bool,
    },
    LeaveAlias(&'a str),
}

impl ExpansionTask<'_> {}

struct VectorSyntax {
    prefix: String,
    begin: u32,
    end: u32,
    suffix: String,
}

fn parse_vector_syntax(text: &str) -> Option<VectorSyntax> {
    let characters = text.chars().collect::<Vec<_>>();
    if characters.len() < 4 {
        return None;
    }
    let (prefix, mut index, mut brace_nesting, format_wraps_name) =
        parse_vector_prefix(&characters, text.len())?;
    index += 1;
    let begin = parse_index(&characters, &mut index, true)?;
    let end = parse_index(&characters, &mut index, false)?;
    let suffix = parse_vector_suffix(&characters, index, &mut brace_nesting, format_wraps_name)?;
    if brace_nesting != 0 || begin == end {
        return None;
    }
    let (begin, end) = if begin < end {
        (begin, end)
    } else {
        (end, begin)
    };
    Some(VectorSyntax {
        prefix,
        begin,
        end,
        suffix,
    })
}

fn parse_vector_prefix(characters: &[char], capacity: usize) -> Option<(String, usize, i64, bool)> {
    let mut prefix = String::with_capacity(capacity);
    let mut index = 0_usize;
    let mut brace_nesting = 0_i64;
    let mut format_wraps_name = false;
    let mut in_quotes = false;
    while index < characters.len() {
        if let Some(next) = consume_quoted_character(characters, index, &mut in_quotes, &mut prefix)
        {
            index = next;
            continue;
        }
        let action = vector_prefix_action(characters, index);
        if matches!(action, PrefixAction::EscapedSpace) {
            index += 1;
        }
        match apply_vector_prefix_action(
            action,
            &mut prefix,
            &mut brace_nesting,
            &mut format_wraps_name,
        ) {
            ScanControl::Continue => {}
            ScanControl::Stop => break,
            ScanControl::Invalid => return None,
        }
        index += 1;
    }
    (index < characters.len() && characters[index] == '[' && !prefix.is_empty() && !in_quotes)
        .then_some((prefix, index, brace_nesting, format_wraps_name))
}

#[derive(Clone, Copy)]
enum PrefixAction {
    OpenFormat,
    CloseFormat,
    EscapedSpace,
    Delimiter,
    Separator,
    Push(char),
    Invalid,
}

#[derive(Clone, Copy)]
enum ScanControl {
    Continue,
    Stop,
    Invalid,
}

fn apply_vector_prefix_action(
    action: PrefixAction,
    prefix: &mut String,
    brace_nesting: &mut i64,
    format_wraps_name: &mut bool,
) -> ScanControl {
    match action {
        PrefixAction::OpenFormat => {
            *brace_nesting += 1;
            prefix.push('{');
            ScanControl::Continue
        }
        PrefixAction::CloseFormat if *brace_nesting > 0 => {
            *brace_nesting -= 1;
            prefix.push('}');
            ScanControl::Continue
        }
        PrefixAction::EscapedSpace => {
            prefix.push(' ');
            ScanControl::Continue
        }
        PrefixAction::Delimiter => {
            adjust_vector_format_prefix(prefix, *brace_nesting, format_wraps_name);
            ScanControl::Stop
        }
        PrefixAction::Push(character) => {
            prefix.push(character);
            ScanControl::Continue
        }
        PrefixAction::CloseFormat | PrefixAction::Invalid => ScanControl::Invalid,
        PrefixAction::Separator => unreachable!("vector prefix separator"),
    }
}

fn vector_prefix_action(characters: &[char], index: usize) -> PrefixAction {
    match characters[index] {
        '{' if index > 0 && is_format_marker(characters[index - 1]) => PrefixAction::OpenFormat,
        '{' => PrefixAction::Invalid,
        '}' => PrefixAction::CloseFormat,
        '\\' if characters.get(index + 1) == Some(&' ') => PrefixAction::EscapedSpace,
        ' ' | ']' => PrefixAction::Invalid,
        '[' => PrefixAction::Delimiter,
        character => PrefixAction::Push(character),
    }
}

fn adjust_vector_format_prefix(
    prefix: &mut String,
    brace_nesting: i64,
    format_wraps_name: &mut bool,
) {
    if brace_nesting <= 0 {
        return;
    }
    let Some(format_start) = prefix.rfind('{') else {
        return;
    };
    let before = prefix[..format_start].chars().next_back();
    if !before.is_some_and(is_format_marker) {
        return;
    }
    if format_start + 1 == prefix.len() {
        let marker_start = prefix[..format_start]
            .char_indices()
            .next_back()
            .map_or(0, |(offset, _)| offset);
        prefix.truncate(marker_start);
    } else {
        *format_wraps_name = true;
    }
}

fn parse_vector_suffix(
    characters: &[char],
    mut index: usize,
    brace_nesting: &mut i64,
    format_wraps_name: bool,
) -> Option<String> {
    let mut suffix = String::new();
    while index < characters.len() {
        match characters[index] {
            '}' => {
                *brace_nesting -= 1;
                if *brace_nesting < 0 {
                    return None;
                }
                if format_wraps_name {
                    suffix.push('}');
                }
            }
            character @ ('+' | '-' | 'P' | 'N') => suffix.push(character),
            _ => return None,
        }
        index += 1;
    }
    Some(suffix)
}

fn parse_index(characters: &[char], index: &mut usize, start: bool) -> Option<u32> {
    let digit_start = *index;
    while *index < characters.len() && characters[*index].is_ascii_digit() {
        *index += 1;
    }
    if digit_start == *index {
        return None;
    }
    let digits = characters[digit_start..*index].iter().collect::<String>();
    let value = digits.parse::<u32>().ok()?;
    if value > i32::MAX as u32 {
        return None;
    }
    if start {
        if characters.get(*index) != Some(&'.') || characters.get(*index + 1) != Some(&'.') {
            return None;
        }
        *index += 2;
    } else {
        if characters.get(*index) != Some(&']') {
            return None;
        }
        *index += 1;
    }
    Some(value)
}

fn parse_group_syntax(
    text: &str,
    collect_members: bool,
) -> Result<Option<SchematicBusPattern>, SchematicBusExpansionError> {
    let characters = text.chars().collect::<Vec<_>>();
    if characters.len() < 3 {
        return Ok(None);
    }
    let Some((prefix, index)) = parse_group_prefix(&characters, text.len()) else {
        return Ok(None);
    };
    parse_group_members(&characters, index + 1, prefix, collect_members)
}

fn parse_group_prefix(characters: &[char], capacity: usize) -> Option<(String, usize)> {
    let mut prefix = String::with_capacity(capacity);
    let mut index = 0_usize;
    let mut brace_nesting = 0_i64;
    let mut in_quotes = false;
    while index < characters.len() {
        if let Some(next) = consume_quoted_character(characters, index, &mut in_quotes, &mut prefix)
        {
            index = next;
            continue;
        }
        let action = group_prefix_action(characters, index);
        if matches!(action, PrefixAction::EscapedSpace) {
            index += 1;
        }
        match apply_group_prefix_action(action, &mut prefix, &mut brace_nesting) {
            ScanControl::Continue => {}
            ScanControl::Stop => break,
            ScanControl::Invalid => return None,
        }
        index += 1;
    }
    (index < characters.len() && characters[index] == '{' && brace_nesting == 0 && !in_quotes)
        .then_some((prefix, index))
}

fn apply_group_prefix_action(
    action: PrefixAction,
    prefix: &mut String,
    brace_nesting: &mut i64,
) -> ScanControl {
    match action {
        PrefixAction::OpenFormat => {
            *brace_nesting += 1;
            prefix.push('{');
            ScanControl::Continue
        }
        PrefixAction::CloseFormat if *brace_nesting > 0 => {
            *brace_nesting -= 1;
            prefix.push('}');
            ScanControl::Continue
        }
        PrefixAction::EscapedSpace => {
            prefix.push(' ');
            ScanControl::Continue
        }
        PrefixAction::Delimiter => ScanControl::Stop,
        PrefixAction::Push(character) => {
            prefix.push(character);
            ScanControl::Continue
        }
        PrefixAction::CloseFormat | PrefixAction::Invalid => ScanControl::Invalid,
        PrefixAction::Separator => unreachable!("group prefix separator"),
    }
}

fn group_prefix_action(characters: &[char], index: usize) -> PrefixAction {
    match characters[index] {
        '{' if index > 0 && is_format_marker(characters[index - 1]) => PrefixAction::OpenFormat,
        '{' => PrefixAction::Delimiter,
        '}' => PrefixAction::CloseFormat,
        '\\' if characters.get(index + 1) == Some(&' ') => PrefixAction::EscapedSpace,
        ' ' | '[' | ']' => PrefixAction::Invalid,
        character => PrefixAction::Push(character),
    }
}

fn parse_group_members(
    characters: &[char],
    mut index: usize,
    prefix: String,
    collect_members: bool,
) -> Result<Option<SchematicBusPattern>, SchematicBusExpansionError> {
    let mut members = Vec::new();
    let mut member_count = 0_usize;
    let mut member = String::new();
    let mut in_quotes = false;
    let mut brace_nesting = 0_i64;
    while index < characters.len() {
        if let Some(next) = consume_quoted_character(characters, index, &mut in_quotes, &mut member)
        {
            index = next;
            continue;
        }
        match group_member_action(characters, index, brace_nesting) {
            PrefixAction::OpenFormat => {
                brace_nesting += 1;
                member.push('{');
            }
            PrefixAction::CloseFormat => {
                brace_nesting -= 1;
                member.push('}');
            }
            PrefixAction::Delimiter => {
                push_group_member(
                    &mut members,
                    &mut member_count,
                    &mut member,
                    collect_members,
                )?;
                return Ok(finish_group(
                    prefix,
                    members,
                    member_count,
                    index + 1,
                    characters.len(),
                ));
            }
            PrefixAction::EscapedSpace => {
                member.push(' ');
                index += 1;
            }
            PrefixAction::Separator => push_group_member(
                &mut members,
                &mut member_count,
                &mut member,
                collect_members,
            )?,
            PrefixAction::Push(character) => member.push(character),
            PrefixAction::Invalid => return Ok(None),
        }
        index += 1;
    }
    Ok(None)
}

fn finish_group(
    prefix: String,
    members: Vec<String>,
    member_count: usize,
    index: usize,
    length: usize,
) -> Option<SchematicBusPattern> {
    (index == length && member_count > 0).then_some(SchematicBusPattern { prefix, members })
}

fn group_member_action(characters: &[char], index: usize, brace_nesting: i64) -> PrefixAction {
    match characters[index] {
        '{' if index > 0 && is_format_marker(characters[index - 1]) => PrefixAction::OpenFormat,
        '{' => PrefixAction::Invalid,
        '}' if brace_nesting > 0 => PrefixAction::CloseFormat,
        '}' => PrefixAction::Delimiter,
        '\\' if characters.get(index + 1) == Some(&' ') => PrefixAction::EscapedSpace,
        ' ' | ',' => PrefixAction::Separator,
        character => PrefixAction::Push(character),
    }
}

fn consume_quoted_character(
    characters: &[char],
    index: usize,
    in_quotes: &mut bool,
    output: &mut String,
) -> Option<usize> {
    let character = characters[index];
    if character == '"' && !is_escaped(characters, index) {
        *in_quotes = !*in_quotes;
        return Some(index + 1);
    }
    if !*in_quotes {
        return None;
    }
    let value_index = if character == '\\' && index + 1 < characters.len() {
        index + 1
    } else {
        index
    };
    output.push(characters[value_index]);
    Some(value_index + 1)
}

fn push_group_member(
    members: &mut Vec<String>,
    member_count: &mut usize,
    member: &mut String,
    collect_member: bool,
) -> Result<(), SchematicBusExpansionError> {
    if member.is_empty() {
        return Ok(());
    }
    if !collect_member {
        *member_count += 1;
        member.clear();
        return Ok(());
    }
    let escaped = escape_net_name(member);
    member.clear();
    *member_count += 1;
    members.push(escaped);
    Ok(())
}

fn escape_net_name(text: &str) -> String {
    text.replace(' ', "\\ ")
        .replace('/', "{slash}")
        .replace(['\n', '\r'], "")
}

fn is_format_marker(character: char) -> bool {
    matches!(character, '_' | '^' | '~')
}

fn is_escaped(characters: &[char], index: usize) -> bool {
    let mut backslashes = 0_usize;
    let mut cursor = index;
    while cursor > 0 && characters[cursor - 1] == '\\' {
        backslashes += 1;
        cursor -= 1;
    }
    backslashes % 2 == 1
}

fn qualify(prefix: &str, member: &str) -> String {
    if prefix.is_empty() {
        member.to_owned()
    } else {
        format!("{prefix}.{member}")
    }
}

fn join_qualifier(outer: &str, inner: &str) -> String {
    match (outer.is_empty(), inner.is_empty()) {
        (true, _) => inner.to_owned(),
        (_, true) => outer.to_owned(),
        (false, false) => format!("{outer}.{inner}"),
    }
}

fn push_qualified_output(
    output: &mut Vec<String>,
    qualifier: &str,
    member: &str,
) -> Result<(), SchematicBusExpansionError> {
    output.push(qualify(qualifier, member));
    Ok(())
}

fn push_task<'a>(
    stack: &mut Vec<ExpansionTask<'a>>,
    task: ExpansionTask<'a>,
) -> Result<(), SchematicBusExpansionError> {
    stack.push(task);
    Ok(())
}

fn resource_error(message: &str) -> SchematicBusExpansionError {
    SchematicBusExpansionError {
        kind: SchematicBusExpansionErrorKind::ResourceLimit,
        message: message.to_owned(),
    }
}

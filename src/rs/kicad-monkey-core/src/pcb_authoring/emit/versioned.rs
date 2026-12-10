//! Target-version emission helpers for KiCad 9 (`20241229`), KiCad 10 (`20260206`),
//! and KiCad 11 (`20261031`).

use super::*;
use std::collections::BTreeMap;

/// Version and board-net lookup context threaded through authoring emitters.
#[derive(Clone, Copy)]
pub(super) struct EmitContext<'a> {
    pub version: i64,
    pub nets: Option<&'a BTreeMap<i64, String>>,
}

impl<'a> EmitContext<'a> {
    pub(super) const fn new(version: i64, nets: Option<&'a BTreeMap<i64, String>>) -> Self {
        Self { version, nets }
    }

    pub(super) const fn is_v10(self) -> bool {
        self.version >= KICAD_SOURCE_VERSION_2026_02_06
    }

    pub(super) const fn has_fp_affine_transform(self) -> bool {
        self.version >= KICAD_SOURCE_VERSION_2026_10_31
    }

    pub(super) fn net_name(self, code: i64) -> &'a str {
        if code == 0 {
            return "";
        }
        self.nets
            .and_then(|table| table.get(&code))
            .map(String::as_str)
            .unwrap_or("")
    }
}

pub(super) fn build_net_map(nets: &[AuthoredNet]) -> BTreeMap<i64, String> {
    nets.iter()
        .map(|item| (item.code, item.name.clone()))
        .collect()
}

pub(super) fn append_setup_protection(
    value: &AuthoredSetup,
    ctx: EmitContext<'_>,
    children: &mut Vec<Sexp>,
) {
    if ctx.is_v10() {
        append_v10_setup_protection(value, children);
        return;
    }
    if let Some(policy) = &value.tenting_declaration {
        let sides = explicit_front_back_sides(policy);
        if !sides.is_empty() {
            children.push(form("tenting", sides));
        }
    } else {
        // Preserve exact legacy 20241229 output, including its empty clause.
        children.push(form(
            "tenting",
            [("front", value.tenting_front), ("back", value.tenting_back)]
                .into_iter()
                .filter(|(_, enabled)| *enabled)
                .map(|(side, _)| atom(side)),
        ));
    }
}

fn append_v10_setup_protection(value: &AuthoredSetup, children: &mut Vec<Sexp>) {
    let (tenting_front, tenting_back) = if let Some(policy) = &value.tenting_declaration {
        (policy.front.unwrap_or(false), policy.back.unwrap_or(false))
    } else {
        (value.tenting_front, value.tenting_back)
    };
    children.push(form(
        "tenting",
        [
            form("front", [yes_no(tenting_front)]),
            form("back", [yes_no(tenting_back)]),
        ],
    ));
    for (head, policy) in [
        ("covering", &value.covering_declaration),
        ("plugging", &value.plugging_declaration),
    ] {
        if let Some(policy) = policy {
            children.push(form(
                head,
                [
                    form("front", [yes_no(policy.front.unwrap_or(false))]),
                    form("back", [yes_no(policy.back.unwrap_or(false))]),
                ],
            ));
        }
    }
    for (head, enabled) in [("capping", value.capping), ("filling", value.filling)] {
        if let Some(enabled) = enabled {
            children.push(form(head, [yes_no(enabled)]));
        }
    }
}

fn explicit_front_back_sides(policy: &AuthoredFrontBackPolicy) -> Vec<Sexp> {
    [("front", policy.front), ("back", policy.back)]
        .into_iter()
        .filter_map(|(side, enabled)| enabled.map(|flag| form(side, [yes_no(flag)])))
        .collect()
}

pub(super) fn front_back_policy(
    head: &str,
    value: &AuthoredFrontBackPolicy,
    ctx: EmitContext<'_>,
) -> Sexp {
    if ctx.is_v10() {
        return form(
            head,
            [
                form("front", [opt_yes_no(value.front)]),
                form("back", [opt_yes_no(value.back)]),
            ],
        );
    }
    form(head, explicit_front_back_sides(value))
}

fn opt_yes_no(value: Option<bool>) -> Sexp {
    match value {
        Some(true) => atom("yes"),
        Some(false) => atom("no"),
        None => atom("none"),
    }
}

pub(super) fn pad_net_form(net: &AuthoredNetRef, ctx: EmitContext<'_>) -> Option<Sexp> {
    if ctx.is_v10() {
        if net.code == 0 || net.name.is_empty() {
            return None;
        }
        return Some(form("net", [quoted(&net.name)]));
    }
    Some(form("net", [integer(net.code), quoted(&net.name)]))
}

pub(super) fn route_net_form(code: i64, ctx: EmitContext<'_>) -> Sexp {
    if ctx.is_v10() {
        form("net", [quoted(ctx.net_name(code))])
    } else {
        form("net", [integer(code)])
    }
}

pub(super) fn zone_net_forms(net: &AuthoredNetRef, ctx: EmitContext<'_>) -> Vec<Sexp> {
    if ctx.is_v10() {
        if net.code == 0 || net.name.is_empty() {
            return Vec::new();
        }
        return vec![form("net", [quoted(&net.name)])];
    }
    vec![
        form("net", [integer(net.code)]),
        form("net_name", [quoted(&net.name)]),
    ]
}

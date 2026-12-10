"""L0 unit, Issue #95 regression, and Synthetic KiCad 11 Torture Tests for lossless S-exp round-trip."""

from __future__ import annotations

from collections import Counter
from dataclasses import dataclass, field
from typing import Any

from kicad_monkey import (
    KiCadFootprint,
    KiCadPcb,
    KiCadSchematic,
    KiCadSymbolLib,
    KiCadWorksheet,
)
from kicad_monkey.kicad_pcb_other import BoardVariant, DrillProps, PostMachiningProps
from kicad_monkey.kicad_sexp_preserve import (
    SexpReader,
    append_unclaimed,
    parse_uuid_field,
    preserve_uuid,
)
from kicad_monkey.kicad_sexpr import QuotedString, SexpWriter, parse_sexp


def _collect_edges(sexp: list) -> Counter[tuple[str, str]]:
    counter: Counter[tuple[str, str]] = Counter()
    stack: list[list[Any]] = [sexp]
    while stack:
        node = stack.pop()
        if not isinstance(node, list) or not node:
            continue
        tag = str(node[0])
        for child in node[1:]:
            if isinstance(child, list) and child:
                counter[(tag, str(child[0]))] += 1
                stack.append(child)
    return counter


def test_sexp_reader_zero_drop_and_source_order() -> None:
    sexp = parse_sexp(
        '(node "pos1" (known 42) (kicad11_a "x") kicad11_flag (kicad11_b (nested 1 2)) (uuid "u1"))'
    )
    reader = SexpReader(sexp, start_index=2)
    assert reader.take_value("known") == 42
    assert preserve_uuid(reader.take_value("uuid")) == "u1"

    rem = reader.remaining()
    assert rem == [
        ["kicad11_a", QuotedString("x")],
        "kicad11_flag",
        ["kicad11_b", ["nested", 1, 2]],
    ]


def test_sexp_reader_no_ghost_resurrection_on_deleted_field() -> None:
    sexp = parse_sexp('(pad "1" smd rect (at 0 0) (clearance 0.25) (kicad11_extra 9))')
    reader = SexpReader(sexp, start_index=4)
    _ = reader.take("at")
    clearance = reader.take_value("clearance")
    assert clearance == 0.25
    unclaimed = reader.remaining()

    # Caller explicitly clears clearance -> must NOT resurrect from unclaimed
    clearance = None
    out: list[Any] = ["pad", QuotedString("1"), "smd", "rect", ["at", 0, 0]]
    if clearance is not None:
        out.append(["clearance", clearance])
    append_unclaimed(out, unclaimed)

    assert all(not (isinstance(x, list) and x and x[0] == "clearance") for x in out)
    assert ["kicad11_extra", 9] in out


def test_sexp_reader_bare_atom_never_matches_quoted_string() -> None:
    sexp = parse_sexp('(gr_text "locked" (at 0 0))')
    reader = SexpReader(sexp, start_index=1)
    assert reader.take_bare_atom("locked") is False
    assert reader.remaining() == [QuotedString("locked"), ["at", 0, 0]]

    sexp_locked = parse_sexp('(gr_text locked "ACTUAL" (at 0 0))')
    reader2 = SexpReader(sexp_locked, start_index=1)
    assert reader2.take_bare_atom("locked") is True
    assert reader2.take("at") == ["at", 0, 0]
    assert reader2.remaining() == [QuotedString("ACTUAL")]


def test_sexp_reader_take_last_claims_duplicates_and_large_nodes() -> None:
    children = [f"(item_{i} {i})" for i in range(70)]
    text = "(big (dup 1) " + " ".join(children) + " (dup 2) (future_tail yes))"
    sexp = parse_sexp(text)
    reader = SexpReader(sexp)
    assert reader.take_value("dup") == 2
    for i in range(70):
        assert reader.take_value(f"item_{i}") == i
    assert reader.remaining() == [["future_tail", "yes"]]


def test_sexp_reader_flag_styles_and_nested_reader() -> None:
    s_bare = parse_sexp('(effects (font (size 1 1)) hide (kicad11_eff 7))')
    r_bare = SexpReader(s_bare)
    _ = r_bare.take("font")
    assert r_bare.take_flag("hide") == (True, True, "bare")
    assert r_bare.remaining() == [["kicad11_eff", 7]]

    s_list = parse_sexp('(zone (fill yes (thermal_gap 0.5) (smoothing fillet) (radius 0.25)))')
    r_zone = SexpReader(s_list)
    r_fill = r_zone.take_reader("fill")
    assert r_fill is not None
    assert r_fill.take_bare_atom("yes") is True
    assert r_fill.take_value("thermal_gap") == 0.5
    assert r_fill.remaining() == [["smoothing", "fillet"], ["radius", 0.25]]


def test_sexp_reader_no_raw_sexp_aliasing() -> None:
    sexp = parse_sexp('(pad "1" smd rect (kicad11_nested (a 1)))')
    reader = SexpReader(sexp, start_index=4)
    unclaimed = reader.remaining()

    out: list[Any] = ["pad", QuotedString("1"), "smd", "rect"]
    append_unclaimed(out, unclaimed)
    out[-1][1][1] = 999
    assert unclaimed == [["kicad11_nested", ["a", 1]]]
    assert sexp[4] == ["kicad11_nested", ["a", 1]]


def test_frozen_dataclass_hash_safe_with_remaining_tuple() -> None:
    @dataclass(frozen=True)
    class FrozenSample:
        val: int
        _unknown_sexp: tuple[Any, ...] = field(
            default=(), repr=False, compare=False, hash=False, kw_only=True
        )

    sexp = parse_sexp("(sample (val 3) (future_list 1 2))")
    r = SexpReader(sexp)
    obj = FrozenSample(val=int(r.take_value("val", 0)), _unknown_sexp=r.remaining_tuple())
    assert hash(obj) == hash(FrozenSample(val=3))
    assert obj == FrozenSample(val=3)
    assert obj._unknown_sexp == (["future_list", 1, 2],)

    # Also verify real frozen PCB dataclasses with unknown list children remain hashable
    dp = DrillProps.from_sexp(parse_sexp('(backdrill (size 0.5) (kicad11_bd (depth 0.8)))'))
    assert hash(dp) == hash(DrillProps(size=0.5))
    assert ["kicad11_bd", ["depth", 0.8]] in dp.to_sexp("backdrill")

    pm = PostMachiningProps.from_sexp(parse_sexp('(countersink laser (size 1.0) (kicad11_pm 3))'))
    assert hash(pm) == hash(PostMachiningProps(mode="laser", size=1.0))
    assert ["kicad11_pm", 3] in pm.to_sexp("countersink")

    bv = BoardVariant.from_sexp(parse_sexp('(variant (name "v1") (kicad11_var yes))'))
    assert hash(bv) == hash(BoardVariant(name="v1"))
    assert ["kicad11_var", "yes"] in bv.to_sexp()


def test_preserve_and_parse_uuid_field_distinguish_absent_vs_empty() -> None:
    assert preserve_uuid(None) is None
    assert preserve_uuid(QuotedString("")) == ""
    assert preserve_uuid('""') == ""
    assert preserve_uuid(QuotedString("abc-123")) == "abc-123"

    assert parse_uuid_field(None) == ("", False)
    assert parse_uuid_field(QuotedString("")) == ("", True)
    assert parse_uuid_field(QuotedString("abc-123")) == ("abc-123", False)


def test_sexp_writer_pts_with_arc_and_bool_formatting() -> None:
    poly = parse_sexp(
        '(polygon (pts (xy 0 0) (arc (start 1 0) (mid 1.5 0.5) (end 1 1)) (xy 0 1)))'
    )
    written = SexpWriter().write(poly)
    assert "['arc'" not in written
    assert "(arc (start 1 0) (mid 1.5 0.5) (end 1 1))" in written
    assert parse_sexp(written) == poly

    bool_sexp = ["flag_check", True, False, 1, 0]
    assert SexpWriter().write(bool_sexp).strip() == "(flag_check yes no 1 0)"


def test_issue_95_pcb_roundtrip_regressions_and_no_ghost_resurrection() -> None:
    """Exact regressions from github.com/wavenumber-eng/kicad_monkey#95."""
    src = """(kicad_pcb
      (version 20260206)
      (generator "pcbnew")
      (generator_version "10.0")
      (general (thickness 1.6) (legacy_teardrops no))
      (paper "A4")
      (layers
        (0 "F.Cu" signal)
        (2 "B.Cu" signal)
      )
      (setup (pad_to_mask_clearance 0))
      (net 0 "")
      (net 1 "GND")
      (footprint "R_0603"
        (layer "F.Cu")
        (uuid "fp-1")
        (at 10 20)
        (pad "1" smd roundrect
          (at 0 0)
          (size 1.0 0.8)
          (layers "F.Cu" "F.Mask")
          (roundrect_rratio 0.25)
          (net 1 "GND")
          (property pad_prop_heatsink)
          (tenting none)
          (drill (offset 0.1 -0.2))
          (clearance 0.25)
          (uuid "")
        )
        (fp_line (start 0 0) (end 1 0) (stroke (width 0.12) (type solid)) (layer "F.SilkS") (uuid ""))
      )
      (via
        (at 15 25)
        (size 0.6)
        (drill 0.3)
        (layers "F.Cu" "B.Cu")
        (net 1)
        (tenting none)
        (capping none)
        (filling none)
        (teardrops (best_length_ratio 0.5) (max_length 1) (best_width_ratio 1) (max_width 2) (curved_edges no) (filter_ratio 0.9) (enabled yes) (allow_two_segments yes) (prefer_zone_connections yes))
        (uuid "via-1")
      )
      (zone
        (net 1)
        (net_name "GND")
        (layer "F.Cu")
        (uuid "zone-1")
        (hatch edge 0.5)
        (connect_pads yes (clearance 0.2))
        (min_thickness 0.25)
        (filled_areas_thickness no)
        (fill yes
          (mode hatched)
          (thermal_gap 0.5)
          (thermal_bridge_width 0.5)
          (smoothing fillet)
          (radius 0.5)
          (hatch_thickness 0.2)
          (hatch_gap 0.4)
          (hatch_orientation 45)
          (hatch_smoothing_level 1)
          (hatch_smoothing_value 0.5)
          (hatch_border_algorithm hatch_thickness)
          (hatch_min_hole_area 0.3)
        )
        (polygon
          (pts
            (xy 0 0)
            (arc (start 10 0) (mid 12 2) (end 10 4))
            (xy 0 4)
          )
        )
      )
      (embedded_files)
    )"""
    orig = parse_sexp(src)
    pcb = KiCadPcb.from_string(src)
    rt_text = pcb.to_string()
    rt_sexp = parse_sexp(rt_text)

    # Zero dropped tokens on first round-trip
    assert (_collect_edges(orig) - _collect_edges(rt_sexp)) == Counter()
    # Issue #95 typed fields populated accurately
    pad = pcb.footprints[0].pads[0]
    assert pad.pad_property == "pad_prop_heatsink"
    assert pad.clearance == 0.25
    assert "(property pad_prop_heatsink)" in rt_text
    assert "(connect_pads yes" in rt_text
    assert "(smoothing fillet)" in rt_text
    assert "(radius 0.5)" in rt_text
    assert "(arc (start 10 0) (mid 12 2) (end 10 4))" in rt_text
    assert "(embedded_files)" in rt_text

    # Double round-trip idempotence
    pcb2 = KiCadPcb.from_string(rt_text)
    assert pcb2.to_sexp() == pcb.to_sexp()

    # Mutation non-resurrection: clearing optional typed fields must stay gone
    pad.pad_property = None
    pad.clearance = None
    pcb.zones[0].fill_smoothing = None
    mutated = pcb.to_string()
    assert "pad_prop_heatsink" not in mutated
    assert "(clearance 0.25)" not in mutated
    assert "(smoothing fillet)" not in mutated


def test_synthetic_kicad11_torture_pcb() -> None:
    """Inject hypothetical KiCad 11 tokens at every nesting level of .kicad_pcb."""
    src = """(kicad_pcb
      (version 20270101)
      (generator "pcbnew")
      (generator_version "11.0")
      (general (thickness 1.6) (kicad11_thermal_model "3d_fem"))
      (paper "A4" (kicad11_paper_ext 42))
      (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
      (setup (pad_to_mask_clearance 0))
      (net 0 "")
      (net 1 "SIG")
      (kicad11_root_block (param "alpha") (nested (x 1) (y 2)))
      kicad11_root_bare_flag
      (gr_line (start 0 0) (end 5 5) (stroke (width 0.15) (type solid) (kicad11_cap "round")) (layer "F.SilkS") (uuid "gl-1") (kicad11_gr_ext yes))
      (gr_text "Hello" (at 1 2) (layer "F.SilkS") (uuid "gt-1") (effects (font (size 1 1) (thickness 0.15) (kicad11_kern 0.2)) (kicad11_eff_ext "glow")) (kicad11_txt_ext 7))
      (segment (start 0 0) (end 10 0) (width 0.25) (layer "F.Cu") (net 1) (uuid "seg-1") (kicad11_impedance 50.0))
      (arc (start 0 0) (mid 1 1) (end 2 0) (width 0.25) (layer "F.Cu") (net 1) (uuid "arc-1") (locked yes) (kicad11_arc_ext "smooth"))
      (via (at 5 5) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 1) (uuid "via-1") (kicad11_via_ext (stub_len 0.1)))
      (footprint "TestFP" (layer "F.Cu") (uuid "fp-1") (at 0 0) (kicad11_fp_ext "v11")
        (property "Reference" "U1" (at 0 0 0) (layer "F.SilkS") (uuid "p1") (effects (font (size 1 1) (thickness 0.15))) (kicad11_prop_ext yes))
        (fp_line (start 0 0) (end 1 1) (stroke (width 0.12) (type solid)) (layer "F.SilkS") (uuid "fpl-1") (kicad11_fpl_ext 9))
        (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net 1 "SIG") (drill (offset 0.1 0.2) (kicad11_drill_ext "laser")) (uuid "pad-1") (kicad11_pad_ext (a 1 2)))
        (model "foo.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)) (kicad11_model_ext "lod2"))
      )
      (group "G1" (uuid "grp-1") (members) (kicad11_grp_ext "locked_bus"))
    )"""
    orig = parse_sexp(src)
    pcb = KiCadPcb.from_string(src)
    rt1 = pcb.to_string()
    rt1_sexp = parse_sexp(rt1)

    assert (_collect_edges(orig) - _collect_edges(rt1_sexp)) == Counter()
    for needle in (
        "kicad11_thermal_model",
        "kicad11_paper_ext",
        "kicad11_root_block",
        "kicad11_root_bare_flag",
        "kicad11_cap",
        "kicad11_gr_ext",
        "kicad11_kern",
        "kicad11_eff_ext",
        "kicad11_txt_ext",
        "kicad11_impedance",
        "kicad11_arc_ext",
        "kicad11_via_ext",
        "kicad11_fp_ext",
        "kicad11_prop_ext",
        "kicad11_fpl_ext",
        "kicad11_drill_ext",
        "kicad11_pad_ext",
        "kicad11_model_ext",
        "kicad11_grp_ext",
        "(members)",
    ):
        assert needle in rt1, f"Lost KiCad 11 token: {needle}"

    pcb2 = KiCadPcb.from_string(rt1)
    assert pcb2.to_sexp() == pcb.to_sexp()


def test_synthetic_kicad11_torture_footprint() -> None:
    src = """(footprint "KiCad11_Mod"
      (version 20270101)
      (generator "pcbnew")
      (layer "F.Cu")
      (attr smd)
      (kicad11_mod_meta (ipc "7351C"))
      (fp_text reference "REF**" (at 0 -1 unlocked) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))) (kicad11_fpt_ext 3))
      (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (kicad11_pad_flag))
      (embedded_files)
    )"""
    orig = parse_sexp(src)
    fp = KiCadFootprint.from_sexp(orig)
    rt1 = SexpWriter().write(fp.to_sexp())
    rt1_sexp = parse_sexp(rt1)
    assert (_collect_edges(orig) - _collect_edges(rt1_sexp)) == Counter()
    for needle in ("kicad11_mod_meta", "kicad11_fpt_ext", "kicad11_pad_flag", "(embedded_files)"):
        assert needle in rt1
    assert KiCadFootprint.from_sexp(rt1_sexp).to_sexp() == fp.to_sexp()


def test_synthetic_kicad11_torture_schematic_and_symbol_lib() -> None:
    sch_src = """(kicad_sch
      (version 20270101)
      (generator "eeschema")
      (generator_version "11.0")
      (uuid "sch-root")
      (paper "A4")
      (kicad11_sch_top (bus_rule "diff_90"))
      (lib_symbols
        (symbol "Device:R"
          (pin_numbers (hide no) (kicad11_pn_ext 1))
          (pin_names (offset 1.016) (kicad11_pnm_ext 2))
          (exclude_from_sim no)
          (in_bom yes)
          (on_board yes)
          (in_pos_files yes)
          (duplicate_pin_numbers_are_jumpers no)
          (kicad11_libsym_ext "power_class")
          (property "Reference" "R" (at 0 0 0) (show_name no) (do_not_autoplace no) (effects (font (size 1.27 1.27)) (hide yes) (kicad11_prop_eff 5)) (kicad11_symprop_ext "v11"))
          (symbol "Device:R_0_1"
            (kicad11_subsym_ext "alt")
            (pin passive line (at 0 0 90) (length 2.54) (name "~" (effects (font (size 1.27 1.27))) (kicad11_pin_name_ext 1)) (number "1" (effects (font (size 1.27 1.27))) (kicad11_pin_num_ext 2)) (kicad11_pin_ext "high_v"))
          )
          (embedded_fonts no)
        )
      )
      (wire (pts (xy 0 0) (xy 10 0)) (stroke (width 0) (type default)) (uuid "w-1") (kicad11_wire_ext "bus_lane"))
      (bus_alias "EMPTY_BUS" (members) (kicad11_ba_ext 1))
      (hierarchical_label "CLK" (shape input) (at 10 10 0) (effects (font (size 1.27 1.27))) (uuid "hl-1") (property "Intersheetrefs" "${INTERSHEET_REFS}" (at 0 0 0) (effects (font (size 1 1)))) (kicad11_hl_ext yes))
      (symbol (lib_id "Device:R") (at 20 20 0) (unit 1) (body_style 2) (exclude_from_sim no) (in_bom yes) (on_board yes) (in_pos_files yes) (dnp no) (uuid "sym-1")
        (property "Reference" "R1" (at 20 20 0) (effects (font (size 1.27 1.27))))
        (pin "1" (uuid "sp-1") (kicad11_schpin_ext 4))
        (instances (project "P" (path "/sch-root" (reference "R1") (unit 1) (kicad11_inst_ext "v11"))))
        (kicad11_schsym_ext "sim_model")
      )
      (sheet_instances (path "/" (page "") (kicad11_si_ext 1)))
      (symbol_instances (path "/sym-1" (reference "R1") (unit 1) (value "10k") (footprint "") (kicad11_symi_ext 2)))
      (embedded_fonts no)
      (embedded_files)
    )"""
    orig_sch = parse_sexp(sch_src)
    sch = KiCadSchematic.from_text(sch_src)
    rt_sch_text = sch.to_text()
    rt_sch_sexp = parse_sexp(rt_sch_text)

    assert (_collect_edges(orig_sch) - _collect_edges(rt_sch_sexp)) == Counter()
    assert sch.symbols[0].body_style == 2
    assert sch.symbols[0].convert == 2
    assert "(convert " not in rt_sch_text

    # KiCad 10 (body_style 0) and authored-order convert/body_style aliases (#782)
    for snippet, expected_convert, expected_body_style, expect_token in (
        ('(body_style 0)', 0, 0, '(body_style 0)'),
        ('(convert 2) (body_style 3)', 3, 3, '(body_style 3)'),
        ('(body_style 2) (convert 3)', 3, 2, '(convert 3)'),
        ('(body_style 0) (convert 1)', 1, 0, '(convert 1)'),
        ('(convert 1) (body_style 0)', 0, 0, '(body_style 0)'),
        ('(convert 0)', 0, None, '(convert 0)'),
    ):
        s_src = (
            f'(kicad_sch (version 20260101) (generator "eeschema") '
            f'(symbol (lib_id "Device:R") (at 0 0 0) (unit 1) {snippet} (uuid "u1")))'
        )
        parsed_s = KiCadSchematic.from_text(s_src)
        sym0 = parsed_s.symbols[0]
        assert sym0.convert == expected_convert, snippet
        assert sym0.body_style == expected_body_style, snippet
        rt = parsed_s.to_text()
        assert expect_token in rt, snippet
        reparsed_sym0 = KiCadSchematic.from_text(rt).symbols[0]
        assert reparsed_sym0.convert == expected_convert, snippet
        assert reparsed_sym0.body_style == expected_body_style, snippet
        if snippet == '(body_style 0)':
            assert "(convert " not in rt

    # Post-parse mutation and programmatic SchSymbol(body_style=0) sync (#782)
    from kicad_monkey.kicad_sch_symbol import SchSymbol
    prog_sym = SchSymbol(lib_id="Device:R", body_style=0)
    assert prog_sym.convert == 0
    mut_sch = KiCadSchematic.from_text(
        '(kicad_sch (version 20260101) (generator "eeschema") '
        '(symbol (lib_id "Device:R") (at 0 0 0) (unit 1) (body_style 0) (uuid "u1")))'
    )
    mut_sch.symbols[0].convert = 2
    mut_reparsed = KiCadSchematic.from_text(mut_sch.to_text()).symbols[0]
    assert mut_reparsed.convert == 2
    assert mut_reparsed.body_style == 2
    for needle in (
        "kicad11_sch_top",
        "kicad11_pn_ext",
        "kicad11_pnm_ext",
        "kicad11_libsym_ext",
        "kicad11_prop_eff",
        "kicad11_symprop_ext",
        "kicad11_subsym_ext",
        "kicad11_pin_name_ext",
        "kicad11_pin_num_ext",
        "kicad11_pin_ext",
        "kicad11_wire_ext",
        "kicad11_ba_ext",
        "kicad11_hl_ext",
        "kicad11_schpin_ext",
        "kicad11_inst_ext",
        "kicad11_schsym_ext",
        "kicad11_si_ext",
        "kicad11_symi_ext",
        "(body_style 2)",
    ):
        assert needle in rt_sch_text, f"Lost schematic KiCad 11 token: {needle}"
    assert ["embedded_files"] in rt_sch_sexp
    assert KiCadSchematic.from_text(rt_sch_text).to_sexp() == sch.to_sexp()

    sym_src = """(kicad_symbol_lib
      (version 20270101)
      (generator "kicad_symbol_editor")
      (generator_version "11.0")
      (kicad11_lib_header "v11_meta")
      (symbol "TestSym"
        (exclude_from_sim no)
        (in_bom yes)
        (on_board yes)
        (in_pos_files no)
        (duplicate_pin_numbers_are_jumpers no)
        (kicad11_sym_ext 123)
        (embedded_fonts no)
      )
    )"""
    orig_sym = parse_sexp(sym_src)
    lib = KiCadSymbolLib.from_text(sym_src)
    rt_sym_text = lib.to_text()
    rt_sym_sexp = parse_sexp(rt_sym_text)
    assert (_collect_edges(orig_sym) - _collect_edges(rt_sym_sexp)) == Counter()
    assert "kicad11_lib_header" in rt_sym_text
    assert "kicad11_sym_ext" in rt_sym_text
    assert "(embedded_fonts no)" in rt_sym_text
    assert KiCadSymbolLib.from_text(rt_sym_text).to_sexp() == lib.to_sexp()


def test_synthetic_kicad11_torture_worksheet() -> None:
    wks_src = """(kicad_wks
      (version 20270101)
      (generator "pl_editor")
      (generator_version "11.0")
      (setup (textsize 1.5 1.5) (linewidth 0.15) (textlinewidth 0.15)
        (left_margin 10) (right_margin 10) (top_margin 10) (bottom_margin 10)
        (kicad11_setup_ext "grid_mm")
      )
      (kicad11_wks_top (watermark "DRAFT"))
      (line (name "L1") (start 0 0 ltcorner) (end 10 0 ltcorner) (kicad11_line_ext "dashed"))
      (rect (name "R1") (start 0 0) (end 10 10) (kicad11_rect_ext 2))
      (tbtext "%T" (name "T1") (pos 5 5) (font (size 2 2) (kicad11_font_ext "mono")) (kicad11_text_ext yes))
    )"""
    orig_wks = parse_sexp(wks_src)
    wks = KiCadWorksheet.from_text(wks_src)
    rt_wks_text = wks.to_text()
    rt_wks_sexp = parse_sexp(rt_wks_text)
    assert (_collect_edges(orig_wks) - _collect_edges(rt_wks_sexp)) == Counter()
    for needle in (
        "kicad11_setup_ext",
        "kicad11_wks_top",
        "kicad11_line_ext",
        "kicad11_rect_ext",
        "kicad11_font_ext",
        "kicad11_text_ext",
    ):
        assert needle in rt_wks_text, f"Lost worksheet KiCad 11 token: {needle}"
    assert KiCadWorksheet.from_text(rt_wks_text).to_sexp() == wks.to_sexp()


def test_reviewer_edge_cases_tenting_locked_padstack_hide_and_aliasing() -> None:
    """Regressions for all 5 external-review findings."""
    from kicad_monkey.kicad_fp_text import FpText
    from kicad_monkey.kicad_padstack import PadstackLayer
    from kicad_monkey.kicad_pcb_gr_circle import GrCircle
    from kicad_monkey.kicad_pcb_gr_line import GrLine
    from kicad_monkey.kicad_pcb_gr_text import GrText
    from kicad_monkey.kicad_pcb_graphics import GrLine as ReExportedGrLine
    from kicad_monkey.kicad_pcb_other import Group
    from kicad_monkey.kicad_pcb_routing import FrontBackOptBool
    from kicad_monkey.kicad_pcb_zone import ZonePolygon
    from kicad_monkey.kicad_property import Property

    # 1. FrontBackOptBool bare forms emit valid KiCad syntax (never `(tenting (front none) (back none) none)`)
    t_none = FrontBackOptBool.from_sexp(parse_sexp("(tenting none)"), preserve_none=True)
    assert t_none is not None and t_none.to_sexp("tenting") == ["tenting", "none"]
    t_fb = FrontBackOptBool.from_sexp(parse_sexp("(tenting front back)"), preserve_none=True)
    assert t_fb is not None and t_fb.front is True and t_fb.back is True
    assert t_fb.to_sexp("tenting") == ["tenting", "front", "back"]

    # 2. Leading bare `locked` on Gr* elements round-trips cleanly twice without ValueError
    gt = GrText.from_sexp(parse_sexp('(gr_text locked "Hi" (at 1 2) (layer "F.SilkS") (effects (font (size 1 1))))'))
    assert gt.locked is True
    gt2 = GrText.from_sexp(gt.to_sexp())
    assert gt2.locked is True and gt2.text == "Hi"

    gl = GrLine.from_sexp(parse_sexp('(gr_line locked (start 0 0) (end 1 1) (stroke (width 0.1) (type solid)) (layer "F.SilkS"))'))
    assert gl.locked is True and GrLine.from_sexp(gl.to_sexp()).locked is True
    gc = GrCircle.from_sexp(parse_sexp('(gr_circle locked (center 0 0) (end 1 0) (stroke (width 0.1) (type solid)) (layer "F.SilkS"))'))
    assert gc.locked is True and GrCircle.from_sexp(gc.to_sexp()).locked is True

    # 3. PadstackLayer preserves (zone_layer_connections ...) instead of dropping it
    pl_src = parse_sexp('(layer "F.Cu" (shape rect) (size 1 1) (zone_layer_connections "F.Cu"))')
    pl = PadstackLayer.from_sexp(pl_src)
    assert ["zone_layer_connections", QuotedString("F.Cu")] in pl.to_sexp()

    # 4. Clearing hide = False on FpText / Property does NOT resurrect nested effects.hide
    fpt = FpText.from_sexp(parse_sexp('(fp_text value "R" (at 0 0) (layer "F.Fab") (effects (font (size 1 1)) (hide yes)))'))
    assert fpt.hide is True
    fpt.hide = False
    fpt_rt = FpText.from_sexp(fpt.to_sexp())
    assert fpt_rt.hide is False

    prop = Property.from_sexp(parse_sexp('(property "Value" "10k" (at 0 0) (layer "F.Fab") (effects (font (size 1 1)) (hide yes)))'))
    assert prop.hide is True
    prop.hide = False
    prop_rt = Property.from_sexp(prop.to_sexp())
    assert prop_rt.hide is False

    # 5. kicad_pcb_graphics re-exports canonical Gr* classes (no dead duplicates)
    assert ReExportedGrLine is GrLine

    # 6. ZonePolygon.to_sexp() does not alias raw _raw_sexp lists; Group preserves empty (uuid "")
    zp_src = parse_sexp('(polygon (pts (xy 0 0) (arc (start 1 0) (mid 1.5 0.5) (end 1 1))))')
    zp = ZonePolygon.from_sexp(zp_src)
    zp_out = zp.to_sexp()
    zp_out[1][1][1] = 999
    assert zp_src[1][1][1] == 0

    grp = Group.from_sexp(parse_sexp('(group "G" (uuid "") (members))'))
    assert ["uuid", QuotedString("")] in grp.to_sexp()


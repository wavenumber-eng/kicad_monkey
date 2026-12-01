"""Python board transforms and their assembly-outline bake regression."""

from __future__ import annotations

import pytest
from kicad_cruncher.kicad_cruncher_pcb_clean_ipc import (
    _empty_generated_groups,
    _partition_operations,
)
from kicad_cruncher.kicad_cruncher_vdoc_ipc import (
    FAB_OUTLINE_LAYERS,
    plan_live_vdoc,
    render_footprint_vdoc,
)
from kicad_cruncher.kicad_cruncher_vdoc_reload import _group_counts
from kicad_monkey import FootprintTransform, KiCadPcb, resolve_footprint_primary_values
from kicad_monkey.fab.virtual import (
    BakeVirtualLayersOptions,
    InductorLayerOptions,
    VirtualLayerOptions,
    bake_virtual_layers_to_pcb,
)
from kicad_monkey.kicad_base import LayerType

RACK = {
    "id": "L0_024",
    "layer": "L0_public_cli",
    "name": "affine_footprint_vdoc_ipc",
    "description": "Round-trip native footprint poses and plan correctly placed Fab outlines.",
}

BOARD = """(kicad_pcb
  (version 20261031)
  (generator "affine-test")
  (general (thickness 1.6))
  (layers
    (0 "F.Cu" signal)
    (2 "B.Cu" signal)
    (47 "F.Fab" user)
    (49 "B.Fab" user)
    (25 "Edge.Cuts" user))
  (gr_line (start 40 40) (end 42 40) (stroke (width 0.12) (type solid))
    (layer "F.Fab") (uuid "9990c492-5f69-480b-828a-f8b7baef4ac7"))
  (footprint "Demo:ASYMMETRIC" (layer "F.Cu")
    (transform (translate 10 20) (rotate 90) (scale 1 1))
    (uuid "b426c00f-6077-4914-8553-9dad76534384")
    (property "Reference" "U1" (at 0 0) (layer "F.Fab") (hide yes)
      (effects (font (size 1 1) (thickness 0.15))))
    (fp_rect (start -1 -2) (end 3 4) (stroke (width 0.1) (type solid))
      (fill no) (layer "F.Fab"))
    (pad "1" smd rect (at 2 0 90) (size 1 2) (layers "F.Cu" "F.Paste" "F.Mask")))
  (footprint "Demo:ASYMMETRIC" (layer "B.Cu")
    (transform (translate 25 30) (rotate -90) (scale 1 1))
    (uuid "4bd5f8bc-b097-4af8-994b-06ec4fc79fd4")
    (property "Reference" "U2" (at 0 0) (layer "B.Fab") (hide yes)
      (effects (font (size 1 1) (thickness 0.15))))
    (fp_rect (start -1 -4) (end 3 2) (stroke (width 0.1) (type solid))
      (fill no) (layer "B.Fab"))
    (pad "1" smd rect (at 2 0 -90) (size 1 2) (layers "B.Cu" "B.Paste" "B.Mask")))
)
"""

OPTIONS = BakeVirtualLayersOptions(
    layers=tuple(FAB_OUTLINE_LAYERS),
    layer_map=FAB_OUTLINE_LAYERS,
)


def test_footprint_transform_native_roundtrip_and_mutation() -> None:
    pcb = KiCadPcb.from_string(BOARD.replace("(scale 1 1)", "(scale 2 3)", 1))
    top, bottom = pcb.footprints
    assert top.has_native_transform
    assert top.transform == FootprintTransform(10, 20, 90, 2, 3)
    assert top.transform.map_point(1, 2) == pytest.approx((16, 18))
    assert top.transform.map_vector(1, 2) == pytest.approx((6, -2))
    assert bottom.transform.map_point(2, -1) == pytest.approx((26, 32))
    assert resolve_footprint_primary_values(top) == {"Reference": "U1"}

    top.at_x = 17
    bottom.transform = FootprintTransform(25, 30, -45)
    assert top.transform.x_mm == 17
    assert bottom.at_angle == -45
    nodes = top.to_sexp()
    assert top.transform.to_sexp() in nodes
    assert not any(isinstance(item, list) and item[0] == "at" for item in nodes)
    again = KiCadPcb.from_string(pcb.to_string())
    assert [fp.transform for fp in again.footprints] == [top.transform, bottom.transform]


def test_legacy_footprint_placement_keeps_at_on_write() -> None:
    board = BOARD.replace("(transform (translate 10 20) (rotate 90) (scale 1 1))", "(at 10 20 90)")
    top = KiCadPcb.from_string(board).footprints[0]
    assert not top.has_native_transform
    assert top.transform == FootprintTransform(10, 20, 90)
    assert ["at", 10, 20, 90] in top.to_sexp()


def test_native_pose_requires_a_native_board_version() -> None:
    pcb = KiCadPcb.from_string(BOARD)
    pcb.version = 20260206
    with pytest.raises(ValueError, match="Migrate the PCB"):
        pcb.to_string()


@pytest.mark.parametrize("scale", ["0 1", "-1 1", "1", "inf 1"])
def test_invalid_affine_scale_is_reported(scale: str) -> None:
    with pytest.raises(ValueError, match="(?i)transform"):
        KiCadPcb.from_string(BOARD.replace("(scale 1 1)", f"(scale {scale})", 1))


def test_live_plan_uses_native_transforms_and_only_generated_shapes(tmp_path) -> None:
    plan = plan_live_vdoc(BOARD, board_path=tmp_path / "affine.kicad_pcb", options=OPTIONS)
    front, back = plan.groups
    assert front.name == "Virtual_ASSEMBLY_OUTLINES_TOP"
    assert back.name == "Virtual_ASSEMBLY_OUTLINES_BOTTOM"
    assert front.graphics and back.graphics
    for group, x, y in ((front, 10, 20), (back, 25, 30)):
        for graphic in group.graphics:
            assert graphic.layer == group.layer
            assert abs(graphic.start_x - x) < 5
            assert abs(graphic.start_y - y) < 5


def test_scaled_board_bake_succeeds_and_maps_footprint_children(tmp_path) -> None:
    scaled_source = BOARD.replace("(scale 1 1)", "(scale 2 1.5)", 1)
    plan = plan_live_vdoc(
        scaled_source,
        board_path=tmp_path / "scaled.kicad_pcb",
        options=OPTIONS,
    )
    front = plan.groups[0]
    assert front.name == "Virtual_ASSEMBLY_OUTLINES_TOP"
    assert front.graphics
    rendered = render_footprint_vdoc(scaled_source, plan)
    reloaded = KiCadPcb.from_string(rendered)
    assert reloaded.footprints[0].transform.scale_x == pytest.approx(2.0)
    assert reloaded.footprints[0].transform.scale_y == pytest.approx(1.5)
    assert reloaded.footprints[0].fp_lines or reloaded.footprints[0].fp_polys


def test_live_plan_accepts_passives_diodes_and_designators_on_user_layers(tmp_path) -> None:
    layers = {
        "DIODES_TOP": "User.10",
        "RESISTORS_TOP": "User.11",
        "CAPACITORS_TOP": "User.12",
        "ASSEMBLY_DESIGNATORS_TOP": "User.4",
    }
    plan = plan_live_vdoc(
        BOARD,
        board_path=tmp_path / "component-marks.kicad_pcb",
        options=BakeVirtualLayersOptions(layers=tuple(layers), layer_map=layers),
    )
    assert [(g.name, g.layer) for g in plan.groups] == [
        (f"Virtual_{key}", layer) for key, layer in layers.items()
    ]
    assert [len(group.graphics) for group in plan.groups[:-1]] == [0, 0, 0]
    assert plan.groups[-1].graphics


def test_live_plan_rejects_copper_destination(tmp_path) -> None:
    with pytest.raises(ValueError, match="canonical Fab or User layer"):
        plan_live_vdoc(
            BOARD,
            board_path=tmp_path / "copper.kicad_pcb",
            options=BakeVirtualLayersOptions(
                layers=("CAPACITORS_TOP",), layer_map={"CAPACITORS_TOP": "F.Cu"}
            ),
        )


def test_paired_user_layers_round_trip_through_pcb_parser() -> None:
    source = BOARD.replace(
        '(25 "Edge.Cuts" user))',
        '(25 "Edge.Cuts" user) (45 "User.4" front "F.Assembly Text")'
        ' (47 "User.5" back "B.Assembly Text"))',
    )
    board = KiCadPcb.from_string(source)
    assert [(layer.layer_type, layer.user_name) for layer in board.layers[-2:]] == [
        (LayerType.FRONT, "F.Assembly Text"),
        (LayerType.BACK, "B.Assembly Text"),
    ]
    assert KiCadPcb.from_string(board.to_string()).layers == board.layers


def test_live_bake_puts_inductor_marks_inside_the_placed_footprint(tmp_path) -> None:
    source = (
        BOARD.replace('"U1"', '"L1"')
        .replace('(25 "Edge.Cuts" user))', '(25 "Edge.Cuts" user) (69 "User.16" user))')
        .replace(
            '(pad "1" smd rect (at 2 0 90)',
            '(pad "2" smd rect (at -2 0 90) (size 1 2) (layers "F.Cu" "F.Paste" "F.Mask"))'
            '(pad "1" smd rect (at 2 0 90)',
        )
    )
    key = "INDUCTORS_TOP"
    plan = plan_live_vdoc(
        source,
        board_path=tmp_path / "inductor.kicad_pcb",
        options=BakeVirtualLayersOptions(
            layers=(key,),
            layer_map={key: "User.16"},
            virtual_options=VirtualLayerOptions(
                inductors=InductorLayerOptions(visibility_mode="all")
            ),
        ),
    )
    rendered = render_footprint_vdoc(source, plan)
    board = KiCadPcb.from_string(rendered)
    assert not board.groups
    assert not board.footprints[1].groups
    assert _group_counts(rendered, plan)[board.footprints[0].uuid, f"Virtual_{key}"] > 0
    assert {layer.canonical_name: layer.user_name for layer in board.layers}["User.16"] == key


def test_footprint_vdoc_output_and_rebake_keep_world_geometry(tmp_path) -> None:
    path = tmp_path / "placed.kicad_pcb"
    plan = plan_live_vdoc(BOARD, board_path=path, options=OPTIONS)
    rendered = render_footprint_vdoc(BOARD, plan)
    saved = KiCadPcb.from_string(rendered)
    assert not saved.groups
    assert [line.uuid for line in saved.gr_lines] == ["9990c492-5f69-480b-828a-f8b7baef4ac7"]
    for fp, group in zip(saved.footprints, plan.groups, strict=True):
        assert set(group.owners.values()) == {fp.uuid}
        assert [item.name for item in fp.groups] == [group.name]
        by_uuid = {line.uuid: line for line in fp.fp_lines}
        for line in group.graphics:
            child = by_uuid[line.uuid]
            assert fp.transform.map_point(child.start_x, child.start_y) == pytest.approx(
                (line.start_x, line.start_y), abs=1e-6
            )
        assert not _empty_generated_groups(rendered, {fp.groups[0].members[0]})
        assert _empty_generated_groups(rendered, set(fp.groups[0].members)) == {fp.groups[0].uuid}

    second_plan = plan_live_vdoc(rendered, board_path=path, options=OPTIONS)
    second_rendered = render_footprint_vdoc(rendered, second_plan)
    assert _group_counts(second_rendered, second_plan) == _group_counts(rendered, plan)


def test_file_and_live_output_share_user_layer_names_and_cutout_scope(tmp_path) -> None:
    source = BOARD.replace(
        '(25 "Edge.Cuts" user))',
        """(25 "Edge.Cuts" user) (39 "User.1" user "Old name"))
        (gr_rect (start 0 0) (end 50 50) (stroke (width 0.15) (type solid))
          (layer "Edge.Cuts") (uuid "e9aa0905-9917-45ac-afab-851c15bc91ce"))
        (gr_rect (start 28 18) (end 36 26) (stroke (width 0.15) (type solid))
          (layer "Edge.Cuts") (uuid "95f0c7d2-d885-4857-be9a-d595103882e1"))""",
    )
    path = tmp_path / "cutout.kicad_pcb"
    mapping = {"CUTOUTS": "User.1", "ASSEMBLY_OUTLINES_TOP": "User.1"}
    single = plan_live_vdoc(
        source,
        board_path=path,
        options=BakeVirtualLayersOptions(layers=("CUTOUTS",), layer_map=mapping),
    )
    assert '"CUTOUTS"' in render_footprint_vdoc(source, single)
    for rename, label in ((True, "CUTOUTS / ASSEMBLY_OUTLINES_TOP"), (False, "Old name")):
        opts = BakeVirtualLayersOptions(
            layers=tuple(mapping), layer_map=mapping, rename_user_layers=rename
        )
        plan = plan_live_vdoc(source, board_path=path, options=opts)
        rendered = render_footprint_vdoc(source, plan)
        counts = _group_counts(rendered, plan)
        assert counts[None, "Virtual_CUTOUTS"] > 0
        assert sum(counts.values()) > counts[None, "Virtual_CUTOUTS"]

        file_board = KiCadPcb.from_string(source)
        bake_virtual_layers_to_pcb(file_board, file_board.fab().view(), opts)
        for result in (file_board, KiCadPcb.from_string(rendered)):
            assert {layer.canonical_name: layer.user_name for layer in result.layers}["User.1"] == (
                label
            )


def test_live_clean_plans_native_items_and_reports_unhandled_operations() -> None:
    removals, fields, unsupported = _partition_operations(
        [
            {"op": "remove_footprint_item", "item_uuid": "mark"},
            {
                "op": "hide_footprint_reference_field",
                "item_uuid": "ref",
                "footprint_uuid": "part",
                "collection": "properties",
            },
            {"op": "reset_user_layer_name"},
            {
                "op": "hide_footprint_value_field",
                "item_uuid": "value",
                "footprint_uuid": "part",
                "collection": "fp_texts",
            },
        ]
    )
    assert removals == {"mark": "remove_footprint_item"}
    assert fields == {"ref": "part"}
    assert unsupported == {"reset_user_layer_name": 1, "hide_footprint_value_field": 1}


def test_live_vdoc_preserves_hidden_layer_token_and_survives_orphan_group_member(
    tmp_path,
) -> None:
    from kicad_cruncher.kicad_cruncher_vdoc_ipc import _layer_entries
    from kicad_cruncher.kicad_cruncher_vdoc_reload import _authored_tree
    from kicad_monkey import find_all_elements, parse_sexp
    from kicad_monkey.kicad_sexpr import SexpWriter

    source = BOARD.replace('(25 "Edge.Cuts" user))', '(25 "Edge.Cuts" user) (39 "User.1" user hide))', 1)
    opts = BakeVirtualLayersOptions(
        layers=("ASSEMBLY_OUTLINES_TOP",),
        layer_map={"ASSEMBLY_OUTLINES_TOP": "User.1"},
        rename_user_layers=True,
    )
    plan = plan_live_vdoc(source, board_path=tmp_path / "hidden.kicad_pcb", options=opts)
    rendered = render_footprint_vdoc(source, plan)
    entry = _layer_entries(parse_sexp(rendered))["User.1"]
    assert entry[3] == "ASSEMBLY_OUTLINES_TOP"
    assert entry[4] == "hide"

    stripped = _authored_tree(rendered, plan)
    stripped_entry = _layer_entries(stripped)["User.1"]
    assert stripped_entry[3:] == ["hide"]

    # Simulate a user manually deleting one generated graphic while its UUID stays in (members ...)
    root = parse_sexp(rendered)
    u1 = next(
        fp
        for fp in find_all_elements(root, "footprint")
        if any(isinstance(ch, list) and ch and ch[0] == "fp_line" for ch in fp)
    )
    for idx, ch in enumerate(u1):
        if isinstance(ch, list) and ch and ch[0] == "fp_line":
            del u1[idx]
            break

    manually_edited = SexpWriter().write(root)
    plan2 = plan_live_vdoc(manually_edited, board_path=tmp_path / "hidden.kicad_pcb", options=opts)
    rebaked = render_footprint_vdoc(manually_edited, plan2)
    assert "Virtual_ASSEMBLY_OUTLINES_TOP" in rebaked


def test_assembly_hlr_per_model_exclusion_and_config_roundtrip() -> None:
    from kicad_monkey.fab import (
        AssemblyOutlineLayerOptions,
        AssemblyOutlineOverride,
        VirtualLayerOptions,
    )
    from kicad_monkey.fab.virtual._assembly import (
        _body_matches_exclude_patterns,
        _effective_excluded_model_patterns,
    )
    from kicad_monkey.fab_view_contracts.generated import (
        FabBody,
        FabBodyPose,
        FabComponent,
        FabModel,
        FabParameter,
    )
    from kicad_monkey.geom.generated import Coordinate2D, GeomAffine2D
    from kicad_cruncher.kicad_cruncher_virtual_layers_config import (
        build_virtual_layer_options,
        resolve_virtual_layer_settings,
        virtual_settings_to_raw_dict,
    )

    class _FakeView:
        def __init__(self, paths: dict[str, str]) -> None:
            self._paths = paths

        def body_model_path(self, body_id: str) -> str | None:
            return self._paths.get(body_id)

    pose = FabBodyPose(
        origin=Coordinate2D(0, 0),
        rotation=0,
        rotation_x=0,
        rotation_y=0,
        rotation_z=0,
        dz=0,
        side="top",
        resolved_rotation_z=0,
    )
    header_body = FabBody(
        id="body:j3:0",
        component="j3",
        kind="generic",
        model="model:aaa",
        model_name="Header_2x05.step",
        pose=pose,
        projection="top",
        colour="#808080",
        opacity=1.0,
        override_colour=False,
    )
    clearance_body = FabBody(
        id="body:j3:1",
        component="j3",
        kind="generic",
        model="model:bbb",
        model_name="Header_2x05_MatingClearance.step",
        pose=pose,
        projection="top",
        colour="#808080",
        opacity=1.0,
        override_colour=False,
    )
    zero_opacity_body = FabBody(
        id="body:j3:2",
        component="j3",
        kind="generic",
        model="model:ccc",
        model_name="InvisibleKeepout.step",
        pose=pose,
        projection="top",
        colour="#808080",
        opacity=0.0,
        override_colour=False,
    )
    models = {
        "model:aaa": FabModel(id="model:aaa", name="Header_2x05.step", checksum=1, sha256="a" * 64),
        "model:bbb": FabModel(
            id="model:bbb", name="Header_2x05_MatingClearance.step", checksum=2, sha256="b" * 64
        ),
        "model:ccc": FabModel(id="model:ccc", name="InvisibleKeepout.step", checksum=3, sha256="c" * 64),
    }
    view = _FakeView(
        {
            "body:j3:0": "kicad-embed://Header_2x05.step",
            "body:j3:1": "${KIPRJMOD}/3d/Header_2x05_MatingClearance.step",
            "body:j3:2": "kicad-embed://InvisibleKeepout.step",
        }
    )

    comp_j3 = FabComponent(
        id="j3",
        designator="J3",
        footprint="Header_2x05",
        side="top",
        placement=GeomAffine2D.identity(),
        rotation=0,
        center=Coordinate2D(0, 0),
        height=0,
        standoff=0,
        saved_height=0,
        variants=(),
        mount="tht",
        fitted=True,
        kind="standard",
        pins=(),
        parameters=(
            FabParameter(name="ASSEMBLY_HLR_EXCLUDE_MODELS", value="*MatingClearance*"),
        ),
    )
    comp_j4 = FabComponent(
        id="j4",
        designator="J4",
        footprint="Header_2x05",
        side="top",
        placement=GeomAffine2D.identity(),
        rotation=0,
        center=Coordinate2D(0, 0),
        height=0,
        standoff=0,
        saved_height=0,
        variants=(),
        mount="tht",
        fitted=True,
        kind="standard",
        pins=(),
        parameters=(),
    )

    # 1. Footprint property excludes clearance model while keeping header model
    opts_default = VirtualLayerOptions()
    j3_pats = _effective_excluded_model_patterns(comp_j3, opts_default)
    assert j3_pats == ("*matingclearance*",)
    assert not _body_matches_exclude_patterns(header_body, j3_pats, view, models)
    assert _body_matches_exclude_patterns(clearance_body, j3_pats, view, models)
    assert _body_matches_exclude_patterns(zero_opacity_body, (), view, models)

    # 2. Config override with () clears global & property exclusions for J3; index selector #1 works on J4
    raw_cfg = {
        "assembly_outlines": {
            "enabled": True,
            "detail": "simple",
            "exclude_models": ["*clearance*"],
            "overrides": {
                "J3": {"exclude_models": []},
                "J4": {"exclude_models": ["#1"]},
            },
        }
    }
    settings = resolve_virtual_layer_settings(raw_cfg)
    assert settings.assembly_outlines.exclude_models == ("*clearance*",)
    assert settings.assembly_outlines.overrides["J3"].exclude_models == ()
    assert settings.assembly_outlines.overrides["J4"].exclude_models == ("#1",)

    roundtrip = virtual_settings_to_raw_dict(settings)
    assert roundtrip["assembly_outlines"]["exclude_models"] == ["*clearance*"]
    assert roundtrip["assembly_outlines"]["overrides"]["J3"]["exclude_models"] == []
    assert roundtrip["assembly_outlines"]["overrides"]["J4"]["exclude_models"] == ["#1"]

    vopts = build_virtual_layer_options(settings)
    assert isinstance(vopts.assembly_outlines, AssemblyOutlineLayerOptions)
    assert isinstance(vopts.assembly_outlines.overrides["J3"], AssemblyOutlineOverride)
    assert _effective_excluded_model_patterns(comp_j3, vopts) == ()
    assert not _body_matches_exclude_patterns(clearance_body, (), view, models)

    j4_pats = _effective_excluded_model_patterns(comp_j4, vopts)
    assert j4_pats == ("#1",)
    assert not _body_matches_exclude_patterns(header_body, j4_pats, view, models)
    assert _body_matches_exclude_patterns(clearance_body, j4_pats, view, models)


def test_live_hardening_path_guard_layer_hide_and_cross_mode_clear(tmp_path) -> None:
    from types import SimpleNamespace
    from kicad_cruncher.kicad_cruncher_pcb_clean import (
        apply_pcb_clean_to_board,
        default_pcb_clean_config,
    )
    from kicad_cruncher.kicad_cruncher_vdoc_ipc import live_board_path
    from kicad_monkey import KiCadPcb, parse_sexp
    from kicad_monkey.fab import clear_baked_virtual_layers
    from kicad_monkey.kicad_pcb_other import Layer

    # 1. live_board_path refuses empty or relative project paths
    empty_proj = SimpleNamespace(
        document=SimpleNamespace(project=SimpleNamespace(path=""), board_filename="board.kicad_pcb")
    )
    with pytest.raises(ValueError, match="no saved project path"):
        live_board_path(empty_proj)  # type: ignore[arg-type]

    rel_proj = SimpleNamespace(
        document=SimpleNamespace(
            project=SimpleNamespace(path="tracks/A"), board_filename="board.kicad_pcb"
        )
    )
    with pytest.raises(ValueError, match="relative project path"):
        live_board_path(rel_proj)  # type: ignore[arg-type]

    # 2. Layer.from_sexp / to_sexp preserves trailing `hide` separately from user_name
    hidden_unnamed = Layer.from_sexp(parse_sexp('(39 "User.1" user hide)'))
    assert hidden_unnamed.user_name is None
    assert hidden_unnamed.hidden is True
    assert hidden_unnamed.to_sexp()[-1] == "hide"

    hidden_named = Layer.from_sexp(parse_sexp('(39 "User.1" user "OUTLINES" hide)'))
    assert hidden_named.user_name == "OUTLINES"
    assert hidden_named.hidden is True
    assert hidden_named.to_sexp()[3] == "OUTLINES"
    assert hidden_named.to_sexp()[4] == "hide"

    # 3. File-mode clear_baked_virtual_layers and pcb clean handle footprint-owned Virtual_* groups
    path = tmp_path / "cross_mode.kicad_pcb"
    plan = plan_live_vdoc(BOARD, board_path=path, options=OPTIONS)
    rendered = render_footprint_vdoc(BOARD, plan)

    pcb_for_clear = KiCadPcb.from_string(rendered)
    removed = clear_baked_virtual_layers(pcb_for_clear)
    assert removed > 0
    assert all(not fp.groups for fp in pcb_for_clear.footprints)
    assert all(not fp.fp_lines for fp in pcb_for_clear.footprints)

    pcb_for_clean = KiCadPcb.from_string(rendered)
    apply_pcb_clean_to_board(pcb_for_clean, default_pcb_clean_config())
    assert all(not fp.groups for fp in pcb_for_clean.footprints)

    # 4. _empty_generated_groups still detects groups when a member UUID was manually orphaned
    u1_group = KiCadPcb.from_string(rendered).footprints[0].groups[0]
    first_member, *rest_members = u1_group.members
    # Remove first_member from the S-expression as if a user manually deleted one line in KiCad
    orphan_src = rendered.replace(f'(uuid "{first_member}")', '(uuid "00000000-0000-0000-0000-000000000001")', 1)
    assert _empty_generated_groups(orphan_src, set(rest_members)) == {u1_group.uuid}

    # 5. render_footprint_vdoc rejects duplicate footprint UUIDs
    dup_src = BOARD.replace(
        "4bd5f8bc-b097-4af8-994b-06ec4fc79fd4",
        "b426c00f-6077-4914-8553-9dad76534384",
    )
    dup_plan = plan_live_vdoc(dup_src, board_path=path, options=OPTIONS)
    with pytest.raises(ValueError, match="Duplicate footprint UUID"):
        render_footprint_vdoc(dup_src, dup_plan)


def test_nonadjacent_paired_user_layers_file_live_clean_and_both_flip_directions(tmp_path) -> None:
    from kicad_cruncher.kicad_cruncher_pcb_clean import (
        apply_pcb_clean_to_board,
        default_pcb_clean_config,
    )
    from kicad_cruncher.kicad_cruncher_vdoc_reload import _authored_tree
    from kicad_monkey.fab.virtual import CapacitorLayerOptions

    # Single top capacitor C1 on F.Cu (no bottom capacitors), plus User.12 / User.16 NOT enabled yet.
    cap_board = """(kicad_pcb (version 20261031) (generator "pcbnew")
  (general (thickness 1.6))
  (layers
    (0 "F.Cu" signal)
    (2 "B.Cu" signal)
    (25 "Edge.Cuts" user)
    (33 "B.Fab" user)
    (35 "F.Fab" user)
    (39 "User.1" user "Legacy Aux"))
  (gr_rect (start 0 0) (end 40 30) (stroke (width 0.15) (type solid))
    (layer "Edge.Cuts") (uuid "e9aa0905-9917-45ac-afab-851c15bc91ce"))
  (gr_rect (start 26 16) (end 34 24) (stroke (width 0.15) (type solid))
    (layer "Edge.Cuts") (uuid "95f0c7d2-d885-4857-be9a-d595103882e1"))
  (footprint "Capacitor_SMD:C_0805" (layer "F.Cu")
    (transform (translate 10 12) (rotate 0) (scale 1 1))
    (uuid "11111111-1111-4111-8111-111111111111")
    (property "Reference" "C1" (at 0 0) (layer "F.Fab") (hide yes)
      (effects (font (size 1 1) (thickness 0.15))))
    (property "Value" "100nF" (at 0 2) (layer "F.Fab") (hide yes)
      (effects (font (size 1 1) (thickness 0.15))))
    (pad "1" smd rect (at -1 0) (size 1 1.2) (layers "F.Cu" "F.Paste" "F.Mask"))
    (pad "2" smd rect (at 1 0) (size 1 1.2) (layers "F.Cu" "F.Paste" "F.Mask")))
)
"""
    pair_map = {
        "CUTOUTS": "User.1",
        "ASSEMBLY_OUTLINES_TOP": "F.Fab",
        "ASSEMBLY_OUTLINES_BOTTOM": "B.Fab",
        "CAPACITORS_TOP": "User.12",
        "CAPACITORS_BOTTOM": "User.16",
    }
    opts = BakeVirtualLayersOptions(
        layers=("CUTOUTS", "ASSEMBLY_OUTLINES_TOP", "ASSEMBLY_OUTLINES_BOTTOM", "CAPACITORS_TOP", "CAPACITORS_BOTTOM"),
        layer_map=pair_map,
        virtual_options=VirtualLayerOptions(
            capacitors=CapacitorLayerOptions(visibility_mode="all")
        ),
        rename_user_layers=True,
    )

    # 1. File bake enables BOTH nonadjacent User.12 (front) and User.16 (back) even with 0 bottom caps,
    #    keeps CUTOUTS Auxiliary (user), and leaves F.Fab/B.Fab native.
    file_pcb = KiCadPcb.from_string(cap_board)
    bake_virtual_layers_to_pcb(file_pcb, file_pcb.fab().view(), opts)
    file_layers = {layer.canonical_name: layer for layer in file_pcb.layers}
    assert file_layers["User.1"].layer_type == LayerType.USER
    assert file_layers["User.1"].user_name == "CUTOUTS"
    assert file_layers["User.12"].layer_type == LayerType.FRONT
    assert file_layers["User.12"].user_name == "F.Capacitors"
    assert file_layers["User.16"].layer_type == LayerType.BACK
    assert file_layers["User.16"].user_name == "B.Capacitors"
    assert file_layers["F.Fab"].layer_type == LayerType.USER
    assert file_layers["B.Fab"].layer_type == LayerType.USER

    # 2. Live bake + reload verification enables both nonadjacent layers identically and passes _authored_tree.
    path = tmp_path / "cap_pair.kicad_pcb"
    plan = plan_live_vdoc(cap_board, board_path=path, options=opts)
    assert plan.added_layers == frozenset({"User.12", "User.16"})
    rendered = render_footprint_vdoc(cap_board, plan)
    assert _authored_tree(rendered, plan) == _authored_tree(cap_board, plan)
    counts = _group_counts(rendered, plan)
    c1_uid = "11111111-1111-4111-8111-111111111111"
    assert counts[c1_uid, "Virtual_CAPACITORS_TOP"] > 0
    assert counts[c1_uid, "Virtual_CAPACITORS_BOTTOM"] == 0

    live_pcb = KiCadPcb.from_string(rendered)
    live_layers = {layer.canonical_name: layer for layer in live_pcb.layers}
    assert live_layers["User.1"].layer_type == LayerType.USER
    assert live_layers["User.1"].user_name == "CUTOUTS"
    assert live_layers["User.12"].layer_type == LayerType.FRONT
    assert live_layers["User.12"].user_name == "F.Capacitors"
    assert live_layers["User.16"].layer_type == LayerType.BACK
    assert live_layers["User.16"].user_name == "B.Capacitors"
    assert {g.name for g in live_pcb.footprints[0].groups} == {
        "Virtual_ASSEMBLY_OUTLINES_TOP",
        "Virtual_CAPACITORS_TOP",
    }

    # 3. Clean preserves paired front/back User layers (type + F./B. names) while resetting unpaired User.1.
    cleaned_pcb = KiCadPcb.from_string(rendered)
    apply_pcb_clean_to_board(cleaned_pcb, default_pcb_clean_config())
    cleaned_layers = {layer.canonical_name: layer for layer in cleaned_pcb.layers}
    assert cleaned_layers["User.1"].user_name is None
    assert cleaned_layers["User.12"].layer_type == LayerType.FRONT
    assert cleaned_layers["User.12"].user_name == "F.Capacitors"
    assert cleaned_layers["User.16"].layer_type == LayerType.BACK
    assert cleaned_layers["User.16"].user_name == "B.Capacitors"

    # 4. Simulate an earlier unpaired flip (C1 moved to B.Cu while old Virtual_CAPACITORS_TOP stayed on User.12)
    #    and a native F flip (C1 moved to B.Cu with fp_lines flipped to User.16, group still named *_TOP):
    #    rebaking regenerates cleanly from C1's current side (B.Cu) onto User.16 under Virtual_CAPACITORS_BOTTOM.
    def _flip_footprint(text: str, to_back: bool, *, flip_user_layers: bool) -> str:
        pcb = KiCadPcb.from_string(text)
        fp = pcb.footprints[0]
        fp.layer = "B.Cu" if to_back else "F.Cu"
        for pad in fp.pads:
            pad.layers = [
                ("B." + l[2:] if to_back and l.startswith("F.") else "F." + l[2:] if (not to_back) and l.startswith("B.") else l)
                for l in pad.layers
            ]
        if flip_user_layers:
            for col in (fp.fp_lines, fp.fp_arcs, fp.fp_circles, fp.fp_polys):
                for item in col:
                    if item.layer == "User.12" and to_back:
                        item.layer = "User.16"
                    elif item.layer == "User.16" and not to_back:
                        item.layer = "User.12"
                    elif item.layer == "F.Fab" and to_back:
                        item.layer = "B.Fab"
                    elif item.layer == "B.Fab" and not to_back:
                        item.layer = "F.Fab"
        return pcb.to_string()

    # 4a. Earlier unpaired flip (stranded top graphics on User.12 inside B.Cu footprint) -> rebake bottom only
    stranded_back = _flip_footprint(rendered, to_back=True, flip_user_layers=False)
    back_only_opts = BakeVirtualLayersOptions(
        layers=("CAPACITORS_BOTTOM",),
        layer_map={"CAPACITORS_TOP": "User.12", "CAPACITORS_BOTTOM": "User.16"},
        virtual_options=VirtualLayerOptions(capacitors=CapacitorLayerOptions(visibility_mode="all")),
    )
    back_plan = plan_live_vdoc(stranded_back, board_path=path, options=back_only_opts)
    back_rendered = render_footprint_vdoc(stranded_back, back_plan)
    assert _authored_tree(back_rendered, back_plan) == _authored_tree(stranded_back, back_plan)
    back_pcb = KiCadPcb.from_string(back_rendered)
    assert "Virtual_CAPACITORS_TOP" not in {g.name for g in back_pcb.footprints[0].groups}
    assert "Virtual_CAPACITORS_BOTTOM" in {g.name for g in back_pcb.footprints[0].groups}
    assert not any(line.layer == "User.12" for line in back_pcb.footprints[0].fp_lines)
    assert any(line.layer == "User.16" for line in back_pcb.footprints[0].fp_lines)

    # 4b. Flip back to front (B.Cu -> F.Cu) with paired User.16 -> User.12 -> rebake restores Virtual_CAPACITORS_TOP
    flipped_to_front = _flip_footprint(back_rendered, to_back=False, flip_user_layers=True)
    front_plan = plan_live_vdoc(flipped_to_front, board_path=path, options=opts)
    front_rendered = render_footprint_vdoc(flipped_to_front, front_plan)
    assert _authored_tree(front_rendered, front_plan) == _authored_tree(flipped_to_front, front_plan)
    front_pcb = KiCadPcb.from_string(front_rendered)
    assert {g.name for g in front_pcb.footprints[0].groups} == {
        "Virtual_ASSEMBLY_OUTLINES_TOP",
        "Virtual_CAPACITORS_TOP",
    }
    assert any(line.layer == "User.12" for line in front_pcb.footprints[0].fp_lines)
    assert not any(line.layer == "User.16" for line in front_pcb.footprints[0].fp_lines)

    # 5. Conflicting pair assignment raises a clear error
    bad_opts = BakeVirtualLayersOptions(
        layers=("CAPACITORS_TOP", "CAPACITORS_BOTTOM", "INDUCTORS_TOP", "INDUCTORS_BOTTOM"),
        layer_map={
            "CAPACITORS_TOP": "User.12",
            "CAPACITORS_BOTTOM": "User.16",
            "INDUCTORS_TOP": "User.12",
            "INDUCTORS_BOTTOM": "User.18",
        },
    )
    with pytest.raises(ValueError, match="Conflicting KiCad layer-pair mapping"):
        bake_virtual_layers_to_pcb(KiCadPcb.from_string(cap_board), KiCadPcb.from_string(cap_board).fab().view(), bad_opts)

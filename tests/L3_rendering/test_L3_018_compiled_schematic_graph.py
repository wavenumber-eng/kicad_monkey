"""Corpus acceptance tests for the embedded compiled schematic graph."""

from __future__ import annotations

import copy
import json
from functools import lru_cache
from pathlib import Path

import pytest

from kicad_monkey import KiCadDesign, validate_compiled_schematic_graph
from kicad_monkey.contracts.generated import decode_compiled_schematic_graph_a0
from kicad_monkey.kicad_compiled_schematic_graph import build_compiled_schematic_graph
from kicad_monkey.kicad_compiled_schematic_graph_identity import (
    SchCompiledSchematicGraphIdentityAllocator,
    compiled_schematic_graph_design_scope,
)
from kicad_monkey.kicad_schematic_occurrence import walk_schematic_occurrences
from kicad_monkey.testing.corpus import (
    get_kicad_corpus_case,
    real_world_case,
    real_world_cases,
    resolve_kicad_manifest_path,
)

pytestmark = pytest.mark.release


COLLECTIONS = (
    "unit_definitions",
    "page_definitions",
    "unit_occurrences",
    "page_occurrences",
    "hierarchy_occurrences",
    "component_occurrences",
    "local_net_occurrences",
    "terminal_occurrences",
    "hierarchy_terminal_bindings",
    "graphical_artifact_links",
)
PACKAGE_ROOT = Path(__file__).resolve().parents[2]
# Every real_world case, plus the third-party Jumperless project, whose
# repeated UUIDs KiCad makes unique on load.
JUMPERLESS = "projects/jumperless_v5r7"
REFERENCE_CASES = (
    *(f"real_world/{case.key}" for case in real_world_cases()),
    JUMPERLESS,
)


def _project_path(case_id: str) -> Path:
    if case_id.startswith("real_world/"):
        return real_world_case(case_id.removeprefix("real_world/")).project
    case = get_kicad_corpus_case(case_id)
    project_path = resolve_kicad_manifest_path(case, "project_file")
    assert project_path is not None
    return project_path


@lru_cache(maxsize=2)
def _compiled_graph(case_id: str) -> dict[str, object]:
    return KiCadDesign.from_project_file(_project_path(case_id)).to_json()[
        "compiled_schematic_graph"
    ]


def _design(case_id: str) -> KiCadDesign:
    return KiCadDesign.from_project_file(_project_path(case_id))


def _kicad_cli_page_count(case_id: str) -> int:
    """Number of pages kicad-cli plotted for the case's sch_svg reference."""
    case = real_world_case(case_id.removeprefix("real_world/"))
    assert case.sch_svg is not None, case.key
    return len(list(case.sch_svg.glob("*.svg")))


@pytest.mark.parametrize("case_id", REFERENCE_CASES)
def test_reference_projects_emit_complete_valid_graphs(case_id: str) -> None:
    graph = _compiled_graph(case_id)

    if case_id == JUMPERLESS:
        # SW3's two pins numbered 3 are two terminals, each with its own UUID.
        assert tuple(len(graph[name]) for name in COLLECTIONS) == (
            2, 2, 2, 2, 1, 704, 1174, 3851, 0, 7752,
        )
    else:
        # The one count kicad-cli supplies: a page per plotted sheet.
        assert len(graph["page_occurrences"]) == _kicad_cli_page_count(case_id)
    assert all(
        row["parent_terminal_occurrence_ref"] and row["child_terminal_occurrence_ref"]
        for row in graph["hierarchy_terminal_bindings"]
    )
    validate_compiled_schematic_graph(graph)
    decode_compiled_schematic_graph_a0(json.dumps(graph).encode())
    row_ids = [row["id"] for name in COLLECTIONS for row in graph[name]]
    assert len(row_ids) == len(set(row_ids))
    selectors = [
        (row["page_occurrence_ref"], row["artifact_key"], row["element_id"])
        for row in graph["graphical_artifact_links"]
    ]
    assert len(selectors) == len(set(selectors))
    assert not any(
        policy_key in row
        for name in COLLECTIONS
        for row in graph[name]
        for policy_key in ("dnp", "in_bom", "on_board", "variant")
    )


def test_identity_vectors_match_the_governed_generic_allocator() -> None:
    scope = compiled_schematic_graph_design_scope(
        source_cad="KiCad", project={"filename": r"Board\Main.kicad_pro"}
    )
    allocator = SchCompiledSchematicGraphIdentityAllocator(design_scope=scope)
    source = {
        "sch.source_key.source_path": "sheet.kicad_sch",
        "sch.source_key.source_uuid": "11111111-1111-1111-1111-111111111111",
    }
    unit_ref = allocator.allocate_source(
        object_type="sch.unit_definition", source_identity=source
    )
    page_ref = allocator.allocate_source(
        object_type="sch.page_definition",
        source_identity=source,
        owner_refs=(unit_ref,),
    )
    terminal_ref = allocator.allocate_source(
        object_type="sch.terminal_occurrence",
        source_identity={
            "sch.source_key.source_uuid": "22222222-2222-2222-2222-222222222222",
            "sch.source_key.source_subobject": "1",
            "sch.source_key.source_path": "ignored",
        },
        owner_refs=(
            "33333333-3333-7333-8333-333333333333",
            "44444444-4444-7444-8444-444444444444",
        ),
    )
    local_ref = allocator.allocate_derived(
        object_type="sch.local_net_occurrence",
        identity={
            "page_occurrence_ref": "33333333-3333-7333-8333-333333333333",
            "terminal_occurrence_refs": [terminal_ref],
        },
    )

    assert scope == {
        "source_cad": "kicad",
        "project_file": "board/main.kicad_pro",
    }
    assert unit_ref == "019fd985-0000-70bd-a222-1ececf294168"
    assert page_ref == "019fd985-0000-775f-b855-85c6a18a16b0"
    assert terminal_ref == "019fd985-0000-7add-b1e5-e963dc94ae89"
    assert local_ref == "019fd985-0000-72f1-ae66-5eb49119d483"


def test_wire_uuid_edit_does_not_change_terminal_topology_local_net_identity() -> None:
    design = _design("real_world/yoshi_mainboard_A")
    assert design.top_schematic is not None
    wire = next(
        wire for wire in design.top_schematic.wires if getattr(wire, "uuid", "")
    )
    old_uuid = str(wire.uuid)
    before = build_compiled_schematic_graph(design).to_json()
    old_link = next(
        row
        for row in before["graphical_artifact_links"]
        if row["element_id"] == old_uuid
        and row["target_type"] == "sch.local_net_occurrence"
    )

    wire.uuid = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
    after = build_compiled_schematic_graph(design).to_json()
    new_link = next(
        row
        for row in after["graphical_artifact_links"]
        if row["element_id"] == wire.uuid
        and row["target_type"] == "sch.local_net_occurrence"
    )

    assert new_link["target_ref"] == old_link["target_ref"]


def test_jumperless_global_ports_and_deferred_bus_drawing_evidence_are_complete() -> (
    None
):
    design = _design(JUMPERLESS)
    assert design.top_schematic is not None
    graph = build_compiled_schematic_graph(design).to_json()
    selectors = {
        (row["page_occurrence_ref"], row["element_id"]): row
        for row in graph["graphical_artifact_links"]
    }
    pages_by_path = {
        str(row["source_identity"].get("sch.source_key.source_path", "")): row["id"]
        for row in graph["page_occurrences"]
    }
    terminal_by_selector = {
        (
            row["page_occurrence_ref"],
            row["source_identity"].get("sch.source_key.source_uuid", ""),
        ): row
        for row in graph["terminal_occurrences"]
    }

    bus_count = 0
    global_label_count = 0
    for occurrence in walk_schematic_occurrences(design.top_schematic):
        page_ref = pages_by_path[occurrence.sheet_path_uuids]
        for source_object in (
            *(occurrence.schematic.buses or ()),
            *(occurrence.schematic.bus_entries or ()),
        ):
            bus_count += 1
            assert (page_ref, source_object.uuid) in selectors
        for label in occurrence.schematic.global_labels or ():
            global_label_count += 1
            terminal = terminal_by_selector[(page_ref, label.uuid)]
            assert terminal["role"] == "port"

    assert bus_count == 236
    assert global_label_count > 0


def test_unmatched_hierarchy_boundary_is_diagnosed_and_valid() -> None:
    design = _design("real_world/speedy_processing_module_C")
    assert design.top_schematic is not None
    occurrence = next(
        item
        for item in walk_schematic_occurrences(design.top_schematic)
        if item.sheet_symbol is not None
        and item.sheet_symbol.pins
        and item.schematic.hierarchical_labels
        and any(
            pin.name == label.text
            for pin in item.sheet_symbol.pins
            for label in item.schematic.hierarchical_labels
        )
    )
    pin = next(
        pin
        for pin in occurrence.sheet_symbol.pins
        if any(
            pin.name == label.text for label in occurrence.schematic.hierarchical_labels
        )
    )
    label = next(
        label
        for label in occurrence.schematic.hierarchical_labels
        if label.text == pin.name
    )
    label.text = f"{label.text}_UNMATCHED"

    graph = build_compiled_schematic_graph(design).to_json()
    terminals = {
        row["source_identity"].get("sch.source_key.source_uuid", ""): row
        for row in graph["terminal_occurrences"]
    }
    parent = terminals[pin.uuid]
    child = terminals[label.uuid]
    bindings = graph["hierarchy_terminal_bindings"]

    assert not any(
        row["parent_terminal_occurrence_ref"] == parent["id"]
        or row["child_terminal_occurrence_ref"] == child["id"]
        for row in bindings
    )
    assert "hierarchy_terminal_binding_unresolved" in parent["resolution_diagnostics"]
    assert "hierarchy_terminal_binding_unresolved" in child["resolution_diagnostics"]
    validate_compiled_schematic_graph(graph)

    invalid = copy.deepcopy(graph)
    invalid_parent = next(
        row for row in invalid["terminal_occurrences"] if row["id"] == parent["id"]
    )
    invalid_parent["resolution_diagnostics"].remove(
        "hierarchy_terminal_binding_unresolved"
    )
    with pytest.raises(ValueError, match="needs a binding or diagnostic"):
        validate_compiled_schematic_graph(invalid)


def test_matched_hierarchy_endpoint_rename_preserves_semantic_identities() -> None:
    design = _design("real_world/speedy_processing_module_C")
    assert design.top_schematic is not None
    occurrence = next(
        item
        for item in walk_schematic_occurrences(design.top_schematic)
        if item.sheet_symbol is not None
        and any(
            pin.name == label.text
            for pin in item.sheet_symbol.pins
            for label in item.schematic.hierarchical_labels
        )
    )
    pin = next(
        pin
        for pin in occurrence.sheet_symbol.pins
        if any(
            pin.name == label.text for label in occurrence.schematic.hierarchical_labels
        )
    )
    label = next(
        label
        for label in occurrence.schematic.hierarchical_labels
        if label.text == pin.name
    )

    before = build_compiled_schematic_graph(design).to_json()
    before_terminals = {
        row["source_identity"].get("sch.source_key.source_uuid", ""): row
        for row in before["terminal_occurrences"]
    }
    before_parent = before_terminals[pin.uuid]
    before_child = before_terminals[label.uuid]
    before_binding = next(
        row
        for row in before["hierarchy_terminal_bindings"]
        if row["parent_terminal_occurrence_ref"] == before_parent["id"]
        and row["child_terminal_occurrence_ref"] == before_child["id"]
    )

    renamed = f"{pin.name}_RENAMED"
    pin.name = renamed
    label.text = renamed
    after = build_compiled_schematic_graph(design).to_json()
    after_terminals = {
        row["source_identity"].get("sch.source_key.source_uuid", ""): row
        for row in after["terminal_occurrences"]
    }
    after_parent = after_terminals[pin.uuid]
    after_child = after_terminals[label.uuid]
    after_binding = next(
        row
        for row in after["hierarchy_terminal_bindings"]
        if row["parent_terminal_occurrence_ref"] == after_parent["id"]
        and row["child_terminal_occurrence_ref"] == after_child["id"]
    )

    assert after_parent["id"] == before_parent["id"]
    assert after_child["id"] == before_child["id"]
    assert (
        after_parent["local_net_occurrence_ref"]
        == before_parent["local_net_occurrence_ref"]
    )
    assert (
        after_child["local_net_occurrence_ref"]
        == before_child["local_net_occurrence_ref"]
    )
    assert after_binding["id"] == before_binding["id"]


def test_validator_rejects_wrong_type_reference_contract_vector() -> None:
    invalid = copy.deepcopy(_compiled_graph("real_world/yoshi_mainboard_A"))
    page_definition = invalid["page_definitions"][0]
    page_definition["unit_definition_ref"] = page_definition["id"]

    with pytest.raises(ValueError, match="must target sch.unit_definition"):
        validate_compiled_schematic_graph(invalid)


def test_validator_rejects_wrong_owner_reference_contract_vector() -> None:
    invalid = copy.deepcopy(_compiled_graph("real_world/taillight_C"))
    page_definitions = {row["id"]: row for row in invalid["page_definitions"]}
    page = invalid["page_occurrences"][0]
    expected_unit_definition_ref = page_definitions[page["page_definition_ref"]][
        "unit_definition_ref"
    ]
    wrong_unit = next(
        row
        for row in invalid["unit_occurrences"]
        if row["unit_definition_ref"] != expected_unit_definition_ref
    )
    page["unit_occurrence_ref"] = wrong_unit["id"]

    with pytest.raises(ValueError, match="wrong unit owner"):
        validate_compiled_schematic_graph(invalid)


def test_validator_rejects_missing_inverse_page_membership_contract_vector() -> None:
    invalid = copy.deepcopy(_compiled_graph("real_world/yoshi_mainboard_A"))
    invalid["unit_occurrences"][0]["page_occurrence_refs"] = []

    with pytest.raises(ValueError, match="not listed by its owning unit occurrence"):
        validate_compiled_schematic_graph(invalid)


def test_validator_rejects_hierarchy_cycle_contract_vector() -> None:
    invalid = copy.deepcopy(_compiled_graph("real_world/taillight_C"))
    hierarchy = invalid["hierarchy_occurrences"][0]
    child_ref = hierarchy["child_unit_occurrence_ref"]
    child_page = next(
        row
        for row in invalid["page_occurrences"]
        if row["unit_occurrence_ref"] == child_ref
    )
    hierarchy["parent_unit_occurrence_ref"] = child_ref
    hierarchy["parent_page_occurrence_ref"] = child_page["id"]

    with pytest.raises(ValueError, match="must be acyclic"):
        validate_compiled_schematic_graph(invalid)

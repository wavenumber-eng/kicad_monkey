"""One kcr cache layer: layout, keys, bad entries, cleaning and reuse.

Twin of the Rust ``cache`` module's unit tests in
``src/rs/kicad-cruncher-cli/src/cache.rs``; both pin the same canonical key.
"""

from __future__ import annotations

import json
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import geometer as g
import pytest
from kicad_cruncher.kicad_cruncher_cache import (
    KcrCache,
    cache_key,
    canonical_json,
    command_cache,
    default_cache_dir,
)
from kicad_cruncher.kicad_cruncher_cmd_pcb_svg import _assembly_projection_options
from kicad_cruncher.kicad_cruncher_geometer_workers import (
    HLR_PRODUCT,
    GeometerWorkers,
    hlr_cache_key,
)
from kicad_cruncher.kicad_cruncher_pcb_illustration import Illustration, ModelJob, model_request
from kicad_cruncher.kicad_cruncher_pcb_model_pose import kicad_model_local_pose
from kicad_cruncher.kicad_cruncher_pcb_svg_projection import (
    _AssemblyProjectedGeometry,
    _AssemblyProjectionCache,
    _AssemblyProjectionOptions,
    hlr_request_options,
)
from kicad_monkey import KiCadPcb
from kicad_monkey.testing.synthetics import synthetic_case

RACK = {
    "id": "L3_016",
    "title": "One kcr Cache Layer",
    "purpose": {
        "checks": (
            "Entries live at <cache dir>/<product>/<version>/<key>.json under "
            ".kcr/cache beside the project or board; keys are SHA-256 of canonical "
            "inputs that agree with Rust; a bad entry warns, is deleted and is "
            "computed again; cleaning removes stale versions only; Toon and pcb-svg "
            "reuse persisted Geometer results without starting Geometer."
        ),
        "because": "A second run must not redo Geometer work, in either language.",
    },
    "concerns": ["cli", "contracts"],
    "resources": [],
    "implementations": {
        "python": {
            "status": "implemented",
            "code": [
                {
                    "file": "src/py/kicad_cruncher/kicad_cruncher_cache.py",
                    "module": "kicad_cruncher.kicad_cruncher_cache",
                    "function": "KcrCache",
                }
            ],
        },
        "rust": {
            "status": "implemented",
            "test": "src/rs/kicad-cruncher-cli/src/cache.rs",
            "code": [
                {
                    "file": "src/rs/kicad-cruncher-cli/src/cache.rs",
                    "module": "cache",
                    "function": "KcrCache",
                }
            ],
        },
    },
    "test_case_type": "contract",
}

TOON_PROJECTION = synthetic_case("toon", "projection")


def test_canonical_keys_agree_with_the_rust_rule() -> None:
    value = {"b": [1, 1.0, -0.0, 0.35, 1e-6, 1e21, 2.5e-7], "a": "é\n", "z": None}
    assert (
        canonical_json(value) == '{"a":"é\\n","b":[1e0,1e0,0e0,3.5e-1,1e-6,1e21,2.5e-7]}'.encode()
    )
    assert cache_key("geometer-hlr", value) == (
        "91b2f5911c44fdab445a6e43c53de5b15b7bbb787a0aabbe5eb2a2b03bb4b6ee"
    )


def test_cache_dir_defaults_beside_the_project_or_board(tmp_path: Path) -> None:
    board = tmp_path / "board.kicad_pcb"
    assert default_cache_dir(board) == tmp_path / ".kcr" / "cache"
    assert command_cache(None, True, board) == (None, "disabled")
    explicit, mode = command_cache(tmp_path / "elsewhere", False, board)
    assert mode == "explicit" and explicit is not None
    assert explicit.directory == (tmp_path / "elsewhere").resolve()
    default, mode = command_cache(None, False, board)
    assert mode == "default" and default is not None
    assert default.directory == tmp_path / ".kcr" / "cache"
    assert not default.directory.exists(), "nothing is created until an entry is stored"


def _accept(payload: object) -> object:
    return payload


def test_stores_finds_discards_and_cleans_entries(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    cache = KcrCache(tmp_path)
    key = cache_key("geometer-hlr", {"model": 1})
    assert cache.load("geometer-hlr", key, _accept) is None
    cache.store("geometer-hlr", key, {"views": []})
    path = cache.path("geometer-hlr", key)
    assert path == tmp_path / "geometer-hlr" / "c0" / f"{key}.json"
    assert cache.load("geometer-hlr", key, _accept) == {"views": []}
    assert (cache.hits, cache.writes) == (1, 1)

    def reject(_payload: object) -> object:
        raise ValueError("bad payload")

    assert cache.load("geometer-hlr", key, reject) is None
    assert not path.exists(), "a bad entry is deleted so the result is computed again"
    assert "discarding bad cache entry" in caplog.text

    stale = tmp_path / "geometer-hlr" / "old"
    stale.mkdir()
    (stale / f"{key}.json").write_text("{}")
    unknown = tmp_path / "future-product" / "z9"
    unknown.mkdir(parents=True)
    (unknown / f"{key}.json").write_text("{}")
    retired = tmp_path / "geometer-hlr-cli" / "b0"
    retired.mkdir(parents=True)
    (retired / f"{key}.json").write_text("{}")
    cache.store("geometer-hlr", key, {})
    cache.finish()
    assert not stale.exists(), "stale versions are removed after a write"
    assert not (tmp_path / "geometer-hlr-cli").exists(), "a retired product goes whole"
    assert path.exists() and (unknown / f"{key}.json").exists()


def _empty_illustration() -> g.ModelIllustrationGeometryC0:
    fixture = json.loads((TOON_PROJECTION / "successful-empty.c0.json").read_text())
    return g.ModelIllustrationGeometryC0(
        g.decode_contract_json(
            g.ModelIllustrationGeometryResultC0, json.dumps(fixture["metadata"])
        ),
        g.decode_contract_json(g.MeshIllustrationGeometryC0, json.dumps(fixture["geometry"])),
    )


def test_toon_second_run_reuses_entries_without_starting_geometer(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    board = KiCadPcb.from_string("(kicad_pcb (version 20260101) (general (thickness 1.6)))")
    request = model_request(
        board,
        SimpleNamespace(layer="F.Cu"),
        SimpleNamespace(offset=(0, 0, 0), scale=(1, 1, 1), rotate=(0, 0, 0)),
        "top",
        {},
    )
    job = ModelJob("d" * 64, b"step", request)
    result = _empty_illustration()
    client = SimpleNamespace(model_illustration_geometry_c0=lambda _request, _step: result)
    monkeypatch.setattr(GeometerWorkers, "_client", lambda self: client)
    with GeometerWorkers(1, KcrCache(tmp_path)) as cold:
        assert cold.complete([job])[job.key] is result
        assert (cold.requests, cold.disk_hits) == (1, 0)
    entries = list((tmp_path / "geometer-illustration" / "c0").glob("*.json"))
    assert len(entries) == 1
    monkeypatch.setattr(
        GeometerWorkers, "_client", lambda self: pytest.fail("warm run started Geometer")
    )
    with GeometerWorkers(1, KcrCache(tmp_path)) as warm:
        assert warm.complete([job])[job.key].metadata.empty
        assert (warm.requests, warm.disk_hits) == (0, 1)


@pytest.mark.parametrize(
    "corrupt",
    [
        lambda pair: pair["geometry"]["surfaces"][0]["layers"][0]["regions"][0]["outer"][
            "points"
        ][0].append(0),
        lambda pair: pair["geometry"]["surfaces"][0]["layers"][0].update(opacity="1"),
    ],
    ids=["three-coordinate-point", "string-opacity"],
)
def test_bad_toon_entry_warns_is_deleted_and_recomputed(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture, corrupt: Any
) -> None:
    """Cached results skip Geometer's validating decoder; a malformed one is still caught."""
    fixture = json.loads((synthetic_case("toon", "masks") / "uncut.c0.json").read_text())
    result = g.ModelIllustrationGeometryC0(
        g.decode_contract_json(
            g.ModelIllustrationGeometryResultC0, json.dumps(fixture["metadata"])
        ),
        g.decode_contract_json(g.MeshIllustrationGeometryC0, json.dumps(fixture["geometry"])),
    )
    board = KiCadPcb.from_string("(kicad_pcb (version 20260101) (general (thickness 1.6)))")
    request = model_request(
        board,
        SimpleNamespace(layer="F.Cu"),
        SimpleNamespace(offset=(0, 0, 0), scale=(1, 1, 1), rotate=(0, 0, 0)),
        "top",
        {},
    )
    job = ModelJob("f" * 64, b"step", request)
    client = SimpleNamespace(model_illustration_geometry_c0=lambda _request, _step: result)
    monkeypatch.setattr(GeometerWorkers, "_client", lambda self: client)
    with GeometerWorkers(1, KcrCache(tmp_path)) as cold:
        cold.complete([job])
    (entry,) = (tmp_path / "geometer-illustration" / "c0").glob("*.json")
    with GeometerWorkers(1, KcrCache(tmp_path)) as warm:
        cached = warm.complete([job])[job.key]
        assert isinstance(cached, Illustration) and warm.disk_hits == 1
        assert cached.geometry.surfaces[0].layers[0].regions[0].outer.points[0] == (-8.0, -6.0)
    original = entry.read_text()
    stored = json.loads(original)
    corrupt(stored["payload"])
    entry.write_text(json.dumps(stored))
    with GeometerWorkers(1, KcrCache(tmp_path)) as rerun:
        assert rerun.complete([job])[job.key] is result
        assert (rerun.requests, rerun.disk_hits) == (1, 0), "the bad entry is computed again"
    assert "discarding bad cache entry" in caplog.text
    assert entry.read_text() == original, "the bad entry is replaced by the recomputed one"


def test_pcb_svg_second_run_reuses_projections(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    empty = {"segments": [], "arcs": [], "beziers": [], "paths": []}
    projection = g.decode_contract_json(
        g.ModelHlrProjectionResultC0,
        json.dumps(
            {
                "schema": "geometry.model_hlr_projection.result.c0",
                "units": "mm",
                "source": {"kind": "step", "hash": "e" * 64},
                "views": [
                    {
                        "id": "view",
                        "direction": [0, 0, 1],
                        "up": [0, 1, 0],
                        "modes": {
                            "outline": {
                                "segments": [[0, 0, 1, 0]],
                                "arcs": [],
                                "beziers": [],
                                "paths": [
                                    {"points": [[0, 0], [1, 0]], "segs": [{"kind": "line"}]}
                                ],
                            },
                            "detail": empty,
                            "bbox": empty,
                        },
                    }
                ],
                "timings": {"step_read_ms": 0, "mesh_ms": 0, "hlr_ms": 0, "extract_ms": 0},
            }
        ),
    )
    calls = []

    def project(*_args: object, **_kwargs: object) -> object:
        calls.append(1)
        return projection

    client = SimpleNamespace(model_hlr_projection_c0=project)

    def run() -> _AssemblyProjectedGeometry:
        projections = _AssemblyProjectionCache()
        with GeometerWorkers(2, KcrCache(tmp_path)) as workers:
            projections.workers = workers
            _, geometry = projections.project(
                model_hash="e" * 64,
                step_bytes=b"step",
                pose_signature=(),
                transform_matrix=[[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]],
                options=_AssemblyProjectionOptions(side="top"),
            )
        return geometry

    monkeypatch.setattr(GeometerWorkers, "_client", lambda self: client)
    cold = run()
    monkeypatch.setattr(
        GeometerWorkers, "_client", lambda self: pytest.fail("warm run started Geometer")
    )
    warm = run()
    assert calls == [1], "the second run reads the persisted projection"
    assert cold == warm and cold.outline_line_segments == (((0.0, 0.0), (1.0, 0.0)),)
    assert len(cold.outline_paths) == 1
    assert len(list((tmp_path / HLR_PRODUCT / "c0").glob("*.json"))) == 1


def test_hlr_key_vector_matches_rust() -> None:
    """Python and Rust pcb-svg share geometer-hlr entries only while keys agree.

    Rust pins the same vector in cache.rs (hlr_key_vector_matches_python).
    """
    board = KiCadPcb.from_string("(kicad_pcb (version 20260101) (general (thickness 1.6)))")
    footprint: Any = SimpleNamespace(layer="F.Cu", at_angle=0)
    model: Any = SimpleNamespace(offset=(0.3, 0.4, 0.2), scale=(1, 1, 1), rotate=(0, 0, 90))
    pose = kicad_model_local_pose(board, footprint, model)
    options = hlr_request_options(pose.matrix, _assembly_projection_options(side="top", styles={}))
    identity = {
        "release": "2026.12.4",
        "c_abi_generation": 20261204,
        "catalog_sha256": "c" * 64,
        "engine_sha256": "e" * 64,
    }
    assert hlr_cache_key(identity, "a" * 64, options) == (
        "a6e2254ea0de66b9a1669fe4ed335f4a5b5edb84b9a4283304cfa5c12f4bf7e4"
    )

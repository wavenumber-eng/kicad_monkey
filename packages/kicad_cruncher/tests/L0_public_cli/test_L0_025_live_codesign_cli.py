"""L0 tests for shared LiveBoardSession, persistent HLR cache, and co-design CLI commands."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from types import SimpleNamespace

import pytest
from kicad_monkey import KiCadPcb, KiCadSchematic
from kicad_monkey.fab.virtual._types import HlrProjectedArc, HlrProjectedGeometry

from kicad_cruncher._cli import build_parser
from kicad_cruncher.kicad_cruncher_cache import KcrCache, PersistentAssemblyHlrCache
from kicad_cruncher.kicad_cruncher_cmd_pcb import cmd_pcb
from kicad_cruncher.kicad_cruncher_cmd_project import cmd_project_vars
from kicad_cruncher.kicad_cruncher_cmd_sch import cmd_sch
from kicad_cruncher.kicad_cruncher_cmd_variant import cmd_variant
from kicad_cruncher.kicad_cruncher_live_ipc import (
    LiveBoardSnapshot,
    SafeReloadTransaction,
    check_kicad_lock_files,
    create_bounded_backup_dir,
    default_ipc_socket_hint,
    live_pcb_read_context,
    resolve_ipc_timeout_ms,
    sha256_text,
)
from kicad_cruncher.kicad_cruncher_vdoc_ipc import LIVE_VDOC_KEYS, plan_live_vdoc
from kicad_monkey.fab.virtual import BakeVirtualLayersOptions

RACK = {
    "id": "L0_025",
    "layer": "L0",
    "name": "live_codesign_cli",
    "description": "Shared LiveBoardSession, persistent HLR cache, lock guards, and co-design CLI commands",
}

MINIMAL_PCB = """(kicad_pcb (version 20260206) (generator "pcbnew")
  (general (thickness 1.6))
  (layers
    (0 "F.Cu" signal)
    (2 "B.Cu" signal)
    (25 "Edge.Cuts" user)
    (33 "B.Fab" user)
    (35 "F.Fab" user)
    (37 "F.SilkS" user)
    (39 "User.1" user)
    (41 "User.2" user)
    (43 "User.3" user))
  (net 0 "")
  (net 1 "VCC")
  (gr_rect (start 0 0) (end 40 30) (stroke (width 0.15) (type solid)) (layer "Edge.Cuts") (uuid "edge-1"))
  (footprint "Connector:Header_2x05" (layer "F.Cu") (at 10 12 0) (uuid "fp-j3")
    (property "Reference" "J3" (at 0 -2 0) (layer "F.SilkS") (uuid "prop-j3-ref")
      (effects (font (size 1 1) (thickness 0.15))))
    (property "Value" "HDR_2x5" (at 0 2 0) (layer "F.Fab") (uuid "prop-j3-val")
      (effects (font (size 1 1) (thickness 0.15))))
    (pad "1" smd rect (at -1 0) (size 1 1) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "VCC"))
    (pad "2" smd rect (at 1 0) (size 1 1) (layers "F.Cu" "F.Paste" "F.Mask") (net 0 ""))
  )
)
"""

MINIMAL_SCH = """(kicad_sch (version 20260306) (generator "eeschema")
  (uuid "11111111-1111-4111-8111-111111111111")
  (paper "A4")
  (lib_symbols)
  (symbol (lib_id "Device:R") (at 50 50 0) (unit 1) (in_bom yes) (on_board yes) (dnp no)
    (uuid "22222222-2222-4222-8222-222222222222")
    (property "Reference" "R1" (at 50 48 0) (effects (font (size 1.27 1.27))))
    (property "Value" "10k" (at 50 52 0) (effects (font (size 1.27 1.27))))
    (property "Footprint" "Resistor_SMD:R_0603" (at 50 54 0) (effects (font (size 1.27 1.27)) (hide yes)))
    (property "Datasheet" "~" (at 50 56 0) (effects (font (size 1.27 1.27)) (hide yes)))
  )
)
"""


def test_live_ipc_foundation_timeout_locks_and_bounded_backups(tmp_path: Path) -> None:
    assert resolve_ipc_timeout_ms(None) >= 30_000
    assert resolve_ipc_timeout_ms(45_000) == 45_000
    with pytest.raises(ValueError, match="at least 1000"):
        resolve_ipc_timeout_ms(500)
    assert "ipc://" in default_ipc_socket_hint()

    pcb_path = tmp_path / "fio2.kicad_pcb"
    pcb_path.write_text(MINIMAL_PCB, encoding="utf-8")
    check_kicad_lock_files(pcb_path)  # clean

    lock = tmp_path / "~fio2.kicad_pcb.lck"
    lock.write_text("locked", encoding="utf-8")
    with pytest.raises(RuntimeError, match="KiCad lock file detected"):
        check_kicad_lock_files(pcb_path)
    lock.unlink()

    # Bounded backup ring keeps only max_retained newest directories
    created = [create_bounded_backup_dir(pcb_path, tag="vdoc", max_retained=3) for _ in range(5)]
    backup_root = tmp_path / ".kcr-backups"
    remaining = sorted(p for p in backup_root.iterdir() if p.is_dir())
    assert len(remaining) == 3
    assert remaining[-1] == created[-1]
    assert (backup_root / ".gitignore").is_file()


def test_persistent_assembly_hlr_cache_roundtrip(tmp_path: Path) -> None:
    cache_dir = tmp_path / ".kcr" / "cache"
    geom = HlrProjectedGeometry(
        outline_segments=(((0.0, 0.0), (1.0, 0.0)),),
        outline_arcs=(
            HlrProjectedArc(
                start=(1.0, 0.0),
                end=(0.0, 1.0),
                center=(0.0, 0.0),
                radius=1.0,
                extent_rad=1.570796,
                ccw=True,
                full_circle=False,
            ),
        ),
        detail_segments=(((0.2, 0.2), (0.8, 0.8)),),
        detail_arcs=(),
    )
    writer = PersistentAssemblyHlrCache(KcrCache(cache_dir))
    writer.store("abc123", "top", (0.0, 0.0, 90.0), geom)

    # Fresh instance must reload from disk JSON
    reader = PersistentAssemblyHlrCache(KcrCache(cache_dir))
    loaded = reader.load("abc123", "top", (0.0, 0.0, 90.0))
    assert loaded == geom


def test_pcb_inspect_props_rules_place_silk_and_variant_file_mode(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    pcb_path = tmp_path / "fio2.kicad_pcb"
    pcb_path.write_text(MINIMAL_PCB, encoding="utf-8")
    parser = build_parser()

    # 1. pcb inspect --json
    assert cmd_pcb(parser.parse_args(["pcb", "inspect", str(pcb_path), "--refs", "J3", "--json"])) == 0
    inspected = json.loads(capsys.readouterr().out)
    assert inspected["schema"] == "kicad_cruncher.pcb.inspect.a0"
    assert inspected["footprint_count"] == 1
    assert inspected["footprints"][0]["reference"] == "J3"

    # 2. pcb props --set ASSEMBLY_HLR_EXCLUDE_MODELS=*MatingClearance* --apply --json
    assert (
        cmd_pcb(
            parser.parse_args(
                [
                    "pcb",
                    "props",
                    str(pcb_path),
                    "--refs",
                    "J3",
                    "--set",
                    "ASSEMBLY_HLR_EXCLUDE_MODELS=*MatingClearance*",
                    "--hide",
                    "Value",
                    "--apply",
                    "--json",
                ]
            )
        )
        == 0
    )
    props_out = json.loads(capsys.readouterr().out)
    assert props_out["status"] == "applied"
    assert props_out["change_count"] == 2
    reloaded = KiCadPcb.from_file(pcb_path)
    assert reloaded.footprints[0].get_property_value("ASSEMBLY_HLR_EXCLUDE_MODELS") == "*MatingClearance*"
    assert reloaded.footprints[0].get_property_object("Value").hide is True

    # 3. pcb place-silk --offset-mm 0.5,-0.5 --apply --json
    assert (
        cmd_pcb(
            parser.parse_args(
                [
                    "pcb",
                    "place-silk",
                    str(pcb_path),
                    "--refs",
                    "J3",
                    "--offset-mm",
                    "0.5,-0.5",
                    "--apply",
                    "--json",
                ]
            )
        )
        == 0
    )
    silk_out = json.loads(capsys.readouterr().out)
    assert silk_out["status"] == "applied"
    assert silk_out["nudges"][0]["new_xy_mm"] == [0.5, -2.5]

    # 4. pcb rules (file inspect)
    assert cmd_pcb(parser.parse_args(["pcb", "rules", str(pcb_path), "--json"])) == 0
    rules_out = json.loads(capsys.readouterr().out)
    assert rules_out["schema"] == "kicad_cruncher.pcb.rules.a0"
    assert rules_out["net_count"] == 2

    # 5. variant edit --dnp J3 --apply --json (default attr + named variant)
    assert cmd_variant(parser.parse_args(["variant", "edit", str(pcb_path), "--dnp", "J3", "--apply", "--json"])) == 0
    var_out = json.loads(capsys.readouterr().out)
    assert var_out["status"] == "applied"
    assert "dnp" in KiCadPcb.from_file(pcb_path).footprints[0].attr
    assert (
        cmd_variant(
            parser.parse_args(
                ["variant", "edit", str(pcb_path), "--variant", "ProtoA", "--dnp", "J3", "--apply", "--json"]
            )
        )
        == 0
    )
    named_out = json.loads(capsys.readouterr().out)
    assert named_out["status"] == "applied"
    reloaded_var = KiCadPcb.from_file(pcb_path).footprints[0]
    assert any(v.name == "ProtoA" and v.dnp is True for v in reloaded_var.variants)

    # 6. variant edit rejects overlap between --dnp and --fit
    assert cmd_variant(parser.parse_args(["variant", "edit", str(pcb_path), "--dnp", "J3", "--fit", "J3", "--json"])) == 1
    assert "both --dnp and --fit" in json.loads(capsys.readouterr().out)["error"]


def test_project_vars_and_sch_props_and_group_bare_exit(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    parser = build_parser()

    # Bare group commands exit 2 with usage on stderr and empty stdout
    for cmd_name, handler in (("sch", cmd_sch), ("variant", cmd_variant)):
        assert handler(parser.parse_args([cmd_name])) == 2
        captured = capsys.readouterr()
        assert captured.out == ""
        assert "usage:" in captured.err.lower()

    # project vars --set --apply
    pro_path = tmp_path / "demo.kicad_pro"
    pro_path.write_text(json.dumps({"text_variables": {"REV": "A"}}), encoding="utf-8")
    assert (
        cmd_project_vars(
            parser.parse_args(
                ["project", "vars", str(pro_path), "--set", "REV=B", "--set", "BUILD=12", "--apply", "--json"]
            )
        )
        == 0
    )
    vars_out = json.loads(capsys.readouterr().out)
    assert vars_out["status"] == "applied"
    assert vars_out["text_variables"] == {"REV": "B", "BUILD": "12"}

    # sch props --set --apply
    sch_path = tmp_path / "demo.kicad_sch"
    sch_path.write_text(MINIMAL_SCH, encoding="utf-8")
    assert (
        cmd_sch(
            parser.parse_args(
                ["sch", "props", str(sch_path), "--refs", "R1", "--set", "MPN=RC0603FR-0710KL", "--apply", "--json"]
            )
        )
        == 0
    )
    sch_out = json.loads(capsys.readouterr().out)
    assert sch_out["status"] == "applied"
    assert sch_out["change_count"] == 1
    reloaded_sch = KiCadSchematic.from_file(sch_path)
    props = {p.key: p.value for p in reloaded_sch.symbols[0].properties}
    assert props["MPN"] == "RC0603FR-0710KL"


def test_live_vdoc_extended_layers_and_read_live_flags(tmp_path: Path) -> None:
    assert {"PIN1_TOP", "PIN1_BOTTOM", "PAD_LABELS_TOP", "PAD_LABELS_BOTTOM"} <= LIVE_VDOC_KEYS
    plan = plan_live_vdoc(
        MINIMAL_PCB,
        board_path=tmp_path / "fio2.kicad_pcb",
        options=BakeVirtualLayersOptions(
            layers=("PIN1_TOP", "PAD_LABELS_TOP"),
            layer_map={"PIN1_TOP": "User.2", "PIN1_BOTTOM": "User.3", "PAD_LABELS_TOP": "Eco1.User"},
        ),
    )
    assert [g.name for g in plan.groups] == ["Virtual_PIN1_TOP", "Virtual_PAD_LABELS_TOP"]

    parser = build_parser()
    for cmd in ("fab", "toon", "pcb-svg", "health", "design", "bom", "pnp", "jlc"):
        ns = parser.parse_args([cmd, "--live", "--ipc-timeout", "45000"])
        assert ns.live is True
        assert ns.ipc_timeout == 45000


def test_safe_reload_transaction_and_live_read_context(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    pcb_path = tmp_path / "fio2.kicad_pcb"
    pcb_path.write_text(MINIMAL_PCB, encoding="utf-8")
    (tmp_path / "fio2.kicad_pro").write_text("{}", encoding="utf-8")
    (tmp_path / "fio2.kicad_dru").write_text("(version 1)\n", encoding="utf-8")

    # Verify live_pcb_read_context patches KiCadPcb.from_file ONLY for target board
    live_text = MINIMAL_PCB.replace('"HDR_2x5"', '"UNSAVED_LIVE_VAL"')

    class _FakeBoard:
        def __init__(self) -> None:
            self.text = live_text
            self.document = SimpleNamespace(
                project=SimpleNamespace(path=str(tmp_path)),
                board_filename=pcb_path.name,
            )

        def get_as_string(self) -> str:
            return self.text

        def save(self) -> None:
            pcb_path.write_text(self.text, encoding="utf-8", newline="\n")

        def revert(self) -> None:
            self.text = pcb_path.read_text(encoding="utf-8")

    fake_board = _FakeBoard()

    class _FakeSession:
        def __enter__(self):
            return self

        def __exit__(self, *_a):
            return False

        def get_board(self):
            return fake_board

        def get_version(self):
            return SimpleNamespace(full_version="10.99.0")

    monkeypatch.setattr(
        "kicad_cruncher.kicad_cruncher_live_ipc.require_kipy",
        lambda: (lambda **_kw: _FakeSession(), RuntimeError),
    )
    args = argparse.Namespace(file=None, live=True, ipc_socket=None, ipc_timeout=30000)
    with live_pcb_read_context(args, client_name="test-read") as snap:
        assert snap is not None and snap.is_dirty is True
        loaded = KiCadPcb.from_file(pcb_path)
        assert loaded.footprints[0].get_property_value("Value") == "UNSAVED_LIVE_VAL"

    # After exiting context, KiCadPcb.from_file reads disk again
    assert KiCadPcb.from_file(pcb_path).footprints[0].get_property_value("Value") == "HDR_2x5"

    # Verify SafeReloadTransaction end-to-end with mocked headless KiCad
    revised = live_text.replace('"UNSAVED_LIVE_VAL"', '"RELOADED_VAL"')

    class _FakeHeadless:
        def __init__(self, *, file_path: str, **_kw):
            self._p = Path(file_path)
            assert (self._p.parent / "fio2.kicad_dru").is_file()

        def __enter__(self):
            return self

        def __exit__(self, *_a):
            return False

        def get_board(self):
            p = self._p
            return SimpleNamespace(
                get_as_string=lambda: p.read_text(encoding="utf-8"),
                save=lambda: None,
            )

    monkeypatch.setattr(
        "kicad_cruncher.kicad_cruncher_live_ipc.require_kipy",
        lambda: (_FakeHeadless, RuntimeError),
    )
    snap = LiveBoardSnapshot(
        board=fake_board,
        board_path=pcb_path,
        project_path=tmp_path / "fio2.kicad_pro",
        source_text=live_text,
        snapshot_sha256=sha256_text(live_text),
        disk_bytes=pcb_path.read_bytes(),
        is_dirty=True,
        kicad_version="10.99.0",
        enabled_layers=("F.Cu", "B.Cu"),
        layer_display_names={},
        socket_path=None,
    )
    tx = SafeReloadTransaction(snap, tag="test-reload")
    res = tx.execute(revised)
    assert res.backup_path.is_file()
    assert '"RELOADED_VAL"' in pcb_path.read_text(encoding="utf-8")
    assert '"RELOADED_VAL"' in fake_board.get_as_string()

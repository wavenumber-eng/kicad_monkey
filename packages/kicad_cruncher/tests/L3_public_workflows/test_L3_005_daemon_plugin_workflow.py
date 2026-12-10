"""Public workflow tests for daemon/plugin PCB cleanup routing."""

from __future__ import annotations

import importlib.util
import json
import shutil
import sys
from contextlib import contextmanager
from pathlib import Path
from types import ModuleType, SimpleNamespace
from typing import Protocol, cast

from kicad_cruncher import kicad_cruncher_daemon as daemon_mod
from kicad_cruncher.kicad_cruncher_cmd_daemon import run_daemon
from kicad_cruncher.kicad_cruncher_daemon import (
    _JOB_MANAGER,
    _tool_center_html,
    create_app,
    daemon_command_inventory_payload,
    daemon_kicad_session_payload,
    daemon_pcb_layer_cleanup,
    register_kicad_session,
    start_pcb_clean_job,
)
from kicad_cruncher.kicad_cruncher_daemon_jobs import DaemonJobManager
from kicad_cruncher.kicad_cruncher_daemon_state import DAEMON_STATE_SCHEMA, write_daemon_state
from kicad_cruncher.kicad_cruncher_live_ipc import LiveBoardSnapshot, sha256_text
from kicad_cruncher.kicad_cruncher_plugin_installer import (
    DEFAULT_PLUGIN_NAME,
    _copy_filter,
    find_default_python_interpreter,
    install_plugin,
    plugin_identifier,
    plugin_package_root,
)
from kicad_monkey import KiCadPcb
from kicad_monkey.testing.synthetics import synthetic_case

_PROJECT_ROOT = Path(__file__).resolve().parents[2]
_HLR_TEST_PCB = synthetic_case("assembly", "hlr") / "input" / "hlr_test.kicad_pcb"
_PLUGIN_MAIN_PATH = (
    _PROJECT_ROOT
    / "src"
    / "py"
    / "kicad_cruncher"
    / "kicad_plugins"
    / "kicad-cruncher-tools"
    / "main.py"
)


class _PluginMainModule(Protocol):
    def main(self) -> int: ...

    def _resolve_daemon_url(self) -> str: ...


class _WebbrowserModule(Protocol):
    def open(self, url: str) -> bool: ...


class _PluginRuntimeModule(_PluginMainModule, Protocol):
    webbrowser: _WebbrowserModule


def _json_object(value: object) -> dict[str, object]:
    assert isinstance(value, dict)
    return value


def _json_list(value: object) -> list[object]:
    assert isinstance(value, list)
    return value


def _load_plugin_main_module() -> ModuleType:
    spec = importlib.util.spec_from_file_location("kicad_cruncher_plugin_main", _PLUGIN_MAIN_PATH)
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return cast(ModuleType, module)


def _load_plugin_main() -> _PluginMainModule:
    return cast(_PluginMainModule, _load_plugin_main_module())


class _RecordingServerRunner:
    def __init__(self) -> None:
        self.calls: list[dict[str, object]] = []

    def __call__(
        self,
        app: str,
        *,
        factory: bool,
        host: str,
        port: int,
        reload: bool,
    ) -> None:
        self.calls.append(
            {
                "app": app,
                "factory": factory,
                "host": host,
                "port": port,
                "reload": reload,
            }
        )


def test_daemon_command_inventory_exposes_pcb_clean() -> None:
    """Verify the daemon advertises the shared PCB clean command."""
    app = create_app()
    paths = {str(getattr(route, "path", "")) for route in getattr(app, "routes", [])}
    payload = daemon_command_inventory_payload()
    commands = _json_list(payload["commands"])
    pcb_clean = next(
        _json_object(item)
        for item in commands
        if _json_object(item)["id"] == "pcb.clean"
    )

    assert "/api/v1/commands" in paths
    assert "/api/v1/pcb/layer-cleanup" in paths
    assert payload["schema"] == "kicad_cruncher.daemon.commands.a0"
    assert pcb_clean["endpoint"] == "/api/v1/pcb/layer-cleanup"
    assert "daemon:kicad-ipc-plan" in _json_list(pcb_clean["adapters"])


def test_daemon_tool_center_exposes_pcb_clean_controls() -> None:
    """Verify the daemon web UI exposes PCB Clean, KiCad Stroke font, and ANSI terminal."""
    html = _tool_center_html()

    assert 'id="quick-clean-apply"' in html
    assert 'id="quick-clean-plan"' not in html
    assert "Ctrl+Z Undo" not in html
    assert 'id="terminal"' in html
    assert "/api/v1/jobs/pcb-clean" in html
    assert "kicad_cruncher.daemon.pcb.layer_cleanup.request.a0" in html
    assert "/fonts/kicad-stroke.woff2" in html
    assert "Berkeley Mono" not in html
    assert "Advanced" not in html


def test_daemon_startup_writes_state_and_invokes_runner(tmp_path: Path, monkeypatch) -> None:
    """Verify daemon startup writes discovery state before running the server."""
    state_path = tmp_path / "daemon.json"
    runner = _RecordingServerRunner()
    monkeypatch.setenv("KICAD_CRUNCHER_DAEMON_STATE", str(state_path))

    exit_code = run_daemon(
        host="127.0.0.1",
        port=9021,
        reload=True,
        allow_remote_host=False,
        server_runner=runner,
    )

    payload = json.loads(state_path.read_text(encoding="utf-8"))
    assert exit_code == 0
    assert payload["schema"] == DAEMON_STATE_SCHEMA
    assert payload["url"] == "http://127.0.0.1:9021"
    assert runner.calls == [
        {
            "app": "kicad_cruncher.kicad_cruncher_daemon:create_app",
            "factory": True,
            "host": "127.0.0.1",
            "port": 9021,
            "reload": True,
        }
    ]


def test_daemon_startup_rejects_remote_host_before_runner(tmp_path: Path, monkeypatch) -> None:
    """Verify daemon startup refuses remote hosts unless explicitly allowed."""
    state_path = tmp_path / "daemon.json"
    runner = _RecordingServerRunner()
    monkeypatch.setenv("KICAD_CRUNCHER_DAEMON_STATE", str(state_path))

    exit_code = run_daemon(
        host="0.0.0.0",
        port=9021,
        reload=False,
        allow_remote_host=False,
        server_runner=runner,
    )

    assert exit_code == 2
    assert runner.calls == []
    assert not state_path.exists()


def test_plugin_main_reports_daemon_start_failure(monkeypatch) -> None:
    """Verify plugin entrypoint fails clearly when the daemon cannot start."""
    module = _load_plugin_main_module()
    plugin_main = cast(_PluginMainModule, module)

    monkeypatch.setattr(module, "_resolve_daemon_url", lambda: "http://127.0.0.1:9999")
    monkeypatch.setattr(module, "_daemon_is_healthy", lambda _url, timeout=2.0: False)
    monkeypatch.setattr(module, "_start_daemon_for_url", lambda _url: (False, "no command"))

    assert plugin_main.main() == 1


def test_plugin_main_starts_daemon_and_opens_tool_center(monkeypatch) -> None:
    """Verify plugin entrypoint starts the daemon and opens the tool center."""
    module = _load_plugin_main_module()
    plugin_main = cast(_PluginRuntimeModule, module)
    opened_urls: list[str] = []
    started_urls: list[str] = []
    health_results = [False, True]

    def fake_daemon_is_healthy(url: str, *, timeout: float = 2.0) -> bool:
        assert url == "http://127.0.0.1:9999"
        assert timeout in {1, 2.0}
        return health_results.pop(0)

    def fake_start_daemon_for_url(url: str) -> tuple[bool, str]:
        started_urls.append(url)
        return True, "started"

    def fake_open(url: str) -> bool:
        opened_urls.append(url)
        return True

    monkeypatch.setattr(module, "_resolve_daemon_url", lambda: "http://127.0.0.1:9999")
    monkeypatch.setattr(module, "_daemon_is_healthy", fake_daemon_is_healthy)
    monkeypatch.setattr(module, "_start_daemon_for_url", fake_start_daemon_for_url)
    monkeypatch.setattr(module, "_register_kicad_session", lambda _url: False)
    monkeypatch.setattr(module, "_launch_app_window", lambda _url: False)
    monkeypatch.setattr(module, "_launch_firefox_window", lambda _url: False)
    monkeypatch.setattr(plugin_main.webbrowser, "open", fake_open)

    assert plugin_main.main() == 0
    assert started_urls == ["http://127.0.0.1:9999"]
    assert opened_urls == ["http://127.0.0.1:9999"]


def test_plugin_main_registers_session_and_opens_floating_app_window(monkeypatch) -> None:
    """Verify plugin entrypoint registers KiCad IPC session and prefers chromeless app window."""
    module = _load_plugin_main_module()
    plugin_main = cast(_PluginRuntimeModule, module)
    registered_urls: list[str] = []
    app_window_urls: list[str] = []
    tab_urls: list[str] = []

    monkeypatch.setattr(module, "_resolve_daemon_url", lambda: "http://127.0.0.1:8765")
    monkeypatch.setattr(module, "_daemon_is_healthy", lambda _url, timeout=2.0: True)
    monkeypatch.setattr(
        module,
        "_register_kicad_session",
        lambda url: registered_urls.append(url) or True,
    )
    monkeypatch.setattr(
        module,
        "_launch_app_window",
        lambda url: app_window_urls.append(url) or True,
    )
    monkeypatch.setattr(plugin_main.webbrowser, "open", lambda url: tab_urls.append(url) or True)

    assert plugin_main.main() == 0
    assert registered_urls == ["http://127.0.0.1:8765"]
    assert app_window_urls == ["http://127.0.0.1:8765"]
    assert tab_urls == []


def test_plugin_launch_app_window_starts_visible_not_hidden(monkeypatch) -> None:
    """Verify chromeless browser --app launch passes hidden=False so Windows shows the window."""
    module = _load_plugin_main_module()
    calls: list[tuple[list[str], bool]] = []

    monkeypatch.setattr(module, "_find_chromium_browser", lambda: Path("msedge.exe"))
    monkeypatch.setattr(
        module,
        "_start_detached_process",
        lambda cmd, *, hidden=True: calls.append((list(cmd), hidden)),
    )

    assert module._launch_app_window("http://127.0.0.1:8765") is True
    assert len(calls) == 1
    cmd, hidden = calls[0]
    assert hidden is False
    assert "--app=http://127.0.0.1:8765" in cmd


def test_plugin_falls_back_to_firefox_standalone_window_when_no_chromium(monkeypatch) -> None:
    """Verify Firefox --new-window fallback is used when Chromium browsers are absent."""
    module = _load_plugin_main_module()
    calls: list[tuple[list[str], bool]] = []

    monkeypatch.setattr(module, "_find_chromium_browser", lambda: None)
    monkeypatch.setattr(module, "_find_firefox_browser", lambda: Path("/usr/bin/firefox"))
    monkeypatch.setattr(
        module,
        "_start_detached_process",
        lambda cmd, *, hidden=True: calls.append((list(cmd), hidden)),
    )

    assert module._open_panel_window("http://127.0.0.1:8765") is True
    assert len(calls) == 1
    cmd, hidden = calls[0]
    assert hidden is False
    assert cmd == [str(Path("/usr/bin/firefox")), "--new-window", "http://127.0.0.1:8765"]


def test_daemon_kicad_session_catches_lazy_kipy_connection_error(monkeypatch) -> None:
    """Verify lazy kipy.errors.ConnectionError inside connect_live_kicad never escapes as 500."""

    class _LazyFailError(Exception):
        pass

    class _LazyKiCad:
        def __init__(self, **_kwargs: object) -> None:
            pass

        def get_board(self) -> object:
            raise _LazyFailError("Connection refused")

    monkeypatch.setattr(
        "kicad_cruncher.kicad_cruncher_live_ipc.require_kipy",
        lambda: (_LazyKiCad, (_LazyFailError,)),
    )

    payload = daemon_kicad_session_payload(probe_live=True)
    assert payload["connected"] is False
    assert "Connection refused" in str(payload.get("reason", ""))


def test_plugin_install_copies_phosphor_monkey_icons_and_manifest(tmp_path: Path) -> None:
    """Verify plugin.json wires monkey icons, requirements.txt, and install copies them."""
    plugins_dir = tmp_path / "plugins"

    results = install_plugin(plugins_dir=plugins_dir)
    target_dir = results[0].target_dir
    manifest = json.loads((target_dir / "plugin.json").read_text(encoding="utf-8"))
    action = manifest["actions"][0]
    expected_light_icons = [
        "resources/monkey-light-16.png",
        "resources/monkey-light-24.png",
        "resources/monkey-light-32.png",
        "resources/monkey-light-48.png",
        "resources/monkey-light-64.png",
    ]
    expected_dark_icons = [
        "resources/monkey-16.png",
        "resources/monkey-24.png",
        "resources/monkey-32.png",
        "resources/monkey-48.png",
        "resources/monkey-64.png",
    ]

    assert (target_dir / "requirements.txt").is_file()
    assert action["show-button"] is True
    assert action["icons-light"] == expected_light_icons
    assert action["icons-dark"] == expected_dark_icons
    for rel in (*action["icons-light"], *action["icons-dark"]):
        icon_file = target_dir / rel
        assert icon_file.is_file()
        assert icon_file.read_bytes().startswith(b"\x89PNG\r\n\x1a\n")


def test_daemon_detects_kicad_light_dark_and_auto_themes(tmp_path: Path, monkeypatch) -> None:
    """Verify daemon maps KiCad appearance.app_theme (0=light, 1=dark, 2=auto) accurately."""
    cfg_dir = tmp_path / "10.0"
    cfg_dir.mkdir(parents=True)
    cfg_file = cfg_dir / "kicad_common.json"
    monkeypatch.setenv("KICAD_CONFIG_HOME", str(tmp_path))

    for raw, expected in ((0, "light"), (1, "dark"), (2, "auto")):
        cfg_file.write_text(json.dumps({"appearance": {"app_theme": raw}}), encoding="utf-8")
        assert daemon_mod._detect_kicad_theme("10.0.8") == expected


def test_kicad11_installer_falls_back_to_host_python_when_bundled_missing(
    tmp_path: Path, monkeypatch
) -> None:
    """KiCad 10.99/11 removed bundled bin/python.exe; installer must fall back to host Python."""
    fake_kicad11 = tmp_path / "KiCad" / "10.99"
    (fake_kicad11 / "bin").mkdir(parents=True)
    fake_host_py = tmp_path / "host_python.exe"
    fake_host_py.write_text("", encoding="utf-8")

    monkeypatch.setattr(
        "kicad_cruncher.kicad_cruncher_plugin_installer.discover_kicad_installs",
        lambda versions=None: [fake_kicad11],
    )
    monkeypatch.setattr(
        "kicad_cruncher.kicad_cruncher_plugin_installer._find_host_python_interpreter",
        lambda: fake_host_py,
    )

    resolved = find_default_python_interpreter("10.99")
    assert resolved == fake_host_py


def test_plugin_install_copies_apply_adapter(tmp_path: Path) -> None:
    """Verify installed plugin package includes the IPC apply adapter."""
    plugins_dir = tmp_path / "plugins"

    results = install_plugin(plugins_dir=plugins_dir)

    source_dir = plugin_package_root(DEFAULT_PLUGIN_NAME)
    target_dir = plugins_dir / plugin_identifier(source_dir)
    assert len(results) == 1
    assert results[0].target_dir == target_dir
    assert (target_dir / "plugin.json").is_file()
    assert (target_dir / "main.py").is_file()
    assert (target_dir / "ipc_apply.py").is_file()
    assert not list(target_dir.rglob("__pycache__"))


def test_plugin_namespace_policy_avoids_retired_appz_metadata() -> None:
    """Verify plugin identity and runtime metadata namespaces follow the ADR."""
    source_dir = plugin_package_root(DEFAULT_PLUGIN_NAME)
    metadata = json.loads((source_dir / "plugin.json").read_text(encoding="utf-8"))
    package_text = "\n".join(
        path.read_text(encoding="utf-8")
        for path in sorted(source_dir.glob("*"))
        if path.is_file()
    )

    assert metadata["identifier"] == "com.wavenumber.kicad-cruncher.tools"
    assert metadata["name"] == "Wavenumber KiCad Cruncher Tools"
    assert "ALX_HLR_META" not in package_text
    assert "wavenumber.kicad_footprint_hlr" not in package_text


def test_plugin_copy_filter_excludes_generated_artifacts() -> None:
    """Verify plugin install copy filter excludes caches, tests, and package outputs."""
    ignored = _copy_filter(
        "unused",
        [
            "plugin.json",
            "main.py",
            "ipc_apply.py",
            "__pycache__",
            ".venv",
            "dist",
            "tests",
            "plugin.pyc",
        ],
    )

    assert ignored == {"__pycache__", ".venv", "dist", "tests", "plugin.pyc"}


def test_plugin_discovers_daemon_url_from_state_file(tmp_path: Path, monkeypatch) -> None:
    """Verify plugin daemon discovery uses the daemon state file."""
    state_path = tmp_path / "daemon.json"
    monkeypatch.setenv("KICAD_CRUNCHER_DAEMON_STATE", str(state_path))
    monkeypatch.delenv("KICAD_CRUNCHER_DAEMON_URL", raising=False)
    write_daemon_state(host="127.0.0.1", port=9012)

    assert _load_plugin_main()._resolve_daemon_url() == "http://127.0.0.1:9012"


def test_plugin_daemon_url_env_overrides_state_file(tmp_path: Path, monkeypatch) -> None:
    """Verify explicit daemon URL env remains the highest-priority override."""
    state_path = tmp_path / "daemon.json"
    monkeypatch.setenv("KICAD_CRUNCHER_DAEMON_STATE", str(state_path))
    monkeypatch.setenv("KICAD_CRUNCHER_DAEMON_URL", "http://127.0.0.1:9123/")
    write_daemon_state(host="127.0.0.1", port=9012)

    assert _load_plugin_main()._resolve_daemon_url() == "http://127.0.0.1:9123"


def test_plugin_ignores_remote_daemon_state_url(tmp_path: Path, monkeypatch) -> None:
    """Verify plugin state discovery does not trust remote daemon URLs."""
    state_path = tmp_path / "daemon.json"
    monkeypatch.setenv("KICAD_CRUNCHER_DAEMON_STATE", str(state_path))
    monkeypatch.delenv("KICAD_CRUNCHER_DAEMON_URL", raising=False)
    write_daemon_state(host="0.0.0.0", port=9012)

    assert _load_plugin_main()._resolve_daemon_url() == "http://127.0.0.1:8765"


def test_daemon_pcb_clean_kicad_ipc_mode_returns_mutation_request() -> None:
    """Verify plugin-mode requests get IPC operations instead of file mutation."""
    payload = daemon_pcb_layer_cleanup(
        {
            "schema": "kicad_cruncher.daemon.pcb.layer_cleanup.request.a0",
            "mode": "kicad-ipc",
            "board_path": str(_HLR_TEST_PCB),
        }
    )

    result = _json_object(payload["result"])
    operation_counts = _json_object(result["operation_counts"])
    operations = _json_list(result["operations"])
    first_graphic = _json_object(
        next(item for item in operations if _json_object(item)["op"] == "remove_footprint_item")
    )

    assert payload["schema"] == "kicad_cruncher.daemon.pcb.layer_cleanup.response.a0"
    assert payload["mode"] == "kicad-ipc"
    assert payload["applied"] is False
    assert result["schema"] == "kicad_cruncher.pcb.clean.mutation_request.a0"
    assert result["operation_target"] == "kicad-ipc"
    assert result["plugin_apply_required"] is True
    assert operation_counts == {
        "hide_footprint_reference_field": 1,
        "remove_footprint_item": 310,
        "reset_layer_user_name": 4,
    }
    assert first_graphic["collection"] == "fp_lines"
    assert first_graphic["layer"] == "F.Fab"
    assert first_graphic["footprint_reference"] == "U1"


def test_daemon_pcb_clean_file_mode_apply_mutates_copy(tmp_path: Path) -> None:
    """Verify daemon file mode delegates to the same safe direct-file apply."""
    board_copy = tmp_path / "hlr_test.kicad_pcb"
    shutil.copy2(_HLR_TEST_PCB, board_copy)
    pcb = KiCadPcb(board_copy)
    value_property = pcb.footprints[0].get_property_object("Value")
    assert value_property is not None
    value_property.hide = False
    pcb.save(board_copy)

    payload = daemon_pcb_layer_cleanup(
        {
            "schema": "kicad_cruncher.daemon.pcb.layer_cleanup.request.a0",
            "mode": "file",
            "apply": True,
            "board_path": str(board_copy),
        }
    )

    result = _json_object(payload["result"])
    mutation_report = _json_object(result["mutation_report"])
    removed = _json_object(mutation_report["footprint_graphics_removed"])
    after = KiCadPcb(board_copy)
    after_value = after.footprints[0].get_property_object("Value")

    assert payload["applied"] is True
    assert result["status"] == "applied"
    assert removed["total"] == 310
    assert after_value is not None
    assert after_value.hide is True


class _FakeLiveBoard:
    def __init__(self, source_text: str) -> None:
        self._source_text = source_text

    def get_as_string(self) -> str:
        return self._source_text


def test_daemon_live_session_and_streaming_pcb_clean_job(tmp_path: Path, monkeypatch) -> None:
    """Verify daemon session registration and live SSE-streaming PCB Clean job."""
    board_copy = tmp_path / "hlr_test.kicad_pcb"
    shutil.copy2(_HLR_TEST_PCB, board_copy)
    source_text = board_copy.read_text(encoding="utf-8")
    pcb = KiCadPcb.from_string(source_text)

    fake_board = _FakeLiveBoard(source_text)
    fake_snapshot = LiveBoardSnapshot(
        board=fake_board,
        board_path=board_copy,
        project_path=None,
        source_text=source_text,
        snapshot_sha256=sha256_text(source_text),
        disk_bytes=source_text.encode("utf-8"),
        is_dirty=False,
        kicad_version="10.0.8",
        enabled_layers=tuple(layer.canonical_name for layer in pcb.layers),
        layer_display_names={},
        socket_path=r"ipc://\\.\pipe\kicad\api.sock",
    )

    seen_tokens: list[str | None] = []

    @contextmanager
    def fake_connect(*, socket_path=None, kicad_token=None, timeout_ms=None, client_name="test"):
        seen_tokens.append(kicad_token)
        yield SimpleNamespace(socket_path=socket_path, client_name=client_name)

    monkeypatch.setattr(daemon_mod, "connect_live_kicad", fake_connect)
    monkeypatch.setattr(daemon_mod, "open_live_board", lambda _s, **_kw: fake_snapshot)
    monkeypatch.setattr(
        daemon_mod,
        "clean_live_pcb",
        lambda _board, _src, ops, *, apply=False: {
            "status": "applied" if apply else "planned",
            "removed_items": len(ops),
            "hidden_fields": 1,
            "skipped_operations": {},
        },
    )

    try:
        reg = register_kicad_session(
            {
                "socket_path": r"ipc://\\.\pipe\kicad\api.sock",
                "kicad_token": "tok-123",
                "source": "test-plugin",
            }
        )
        assert reg["connected"] is True
        assert reg["kicad_version"] == "10.0.8"
        assert reg["board_name"] == "hlr_test.kicad_pcb"
        assert seen_tokens[-1] == "tok-123"

        job_info = start_pcb_clean_job({"mode": "live", "apply": True})
        assert job_info["ok"] is True
        job_id = str(job_info["job_id"])
        frames = list(_JOB_MANAGER.iter_sse(job_id))
        joined = "".join(frames)
        assert "event: start" in joined
        assert "event: ansi" in joined
        assert "event: stage" in joined
        assert "event: result" in joined
        assert "event: done" in joined
        assert "Ctrl+Z" in joined
        assert '"exit_code": 0' in joined
    finally:
        disconnected = register_kicad_session({"disconnect": True})
        assert disconnected["connected"] is False
        assert daemon_kicad_session_payload(probe_live=False)["connected"] is False


def test_daemon_job_manager_streams_subprocess_ansi_output() -> None:
    """Verify DaemonJobManager streams live ANSI output from Python subprocesses."""
    manager = DaemonJobManager()
    code = (
        "import os, sys; "
        "print(f'\\x1b[92mFORCE_COLOR={os.environ.get(\"FORCE_COLOR\")}\\x1b[0m', flush=True)"
    )
    job = manager.start_subprocess_job(
        title="ANSI Echo",
        argv=[sys.executable, "-c", code],
    )
    frames = list(manager.iter_sse(job.job_id))
    joined = "".join(frames)
    assert "FORCE_COLOR=1" in joined
    assert "\\u001b[92m" in joined
    assert '"exit_code": 0' in joined


def test_daemon_panel_ui_has_docs_square_styling_quick_action_and_ansi_terminal() -> None:
    """Verify the control panel has tab group, PCB Clean, Vdoc Refresh, and terminal."""
    html = _tool_center_html()
    assert "border-radius: 0 !important" in html
    assert "font-family: 'KiCad Stroke'" in html
    assert "Berkeley Mono" not in html
    assert 'role="tablist"' in html
    assert 'data-tab="quick"' in html
    assert 'id="quick-clean-apply"' in html
    assert 'id="quick-vdoc-refresh"' in html
    assert 'id="quick-clean-plan"' not in html
    assert 'id="terminal"' in html
    assert "/api/v1/jobs/pcb-clean" in html
    assert "/api/v1/jobs/vdoc-refresh" in html
    assert "new EventSource" in html
    assert 'id="tab-params"' not in html
    assert 'id="tab-vdoc"' not in html
    assert 'id="theme-toggle"' not in html
    assert "details class=\"advanced\"" not in html

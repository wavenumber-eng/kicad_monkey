"""Rack tests for the standalone public CLI package."""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

import pytest
from colorama import Fore, Style
from kicad_cruncher import kicad_cruncher_cmd_kicad as kicad_runtime
from kicad_cruncher._cli import _color_command_names_in_help, _format_parser_error_line
from kicad_cruncher._version import __version__, cli_version_text
from kicad_cruncher.kicad_cruncher_cmd_daemon import (
    daemon_host_allowed,
    daemon_host_is_loopback,
)
from kicad_cruncher.kicad_cruncher_common import resolve_output_dir

_PROJECT_ROOT = Path(__file__).resolve().parents[2]
_MANIFEST_PATH = _PROJECT_ROOT / "docs" / "contracts" / "command_manifest.a0.json"


def _run_cli(*args: str, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    """Run the current checkout's CLI through the active Python environment."""
    # The kcr process, and any kicad-cli it starts, reads a fresh empty
    # KICAD_CONFIG_HOME, never the real KiCad configuration.
    # A test that stages its own scratch config passes it in ``env``.
    with tempfile.TemporaryDirectory(
        prefix="kicad-config-home-", ignore_cleanup_errors=True
    ) as home:
        run_env = dict(os.environ if env is None else env)
        if env is None or "KICAD_CONFIG_HOME" not in env:
            run_env["KICAD_CONFIG_HOME"] = home
        return subprocess.run(
            [sys.executable, "-m", "kicad_cruncher", *args],
            cwd=_PROJECT_ROOT,
            env=run_env,
            capture_output=True,
            text=True,
            check=False,
        )


def _manifest_commands() -> list[str]:
    """Return public command names in manifest order."""
    manifest = json.loads(_MANIFEST_PATH.read_text(encoding="utf-8"))
    return [entry["name"] for entry in manifest["commands"]]


def test_cli_version_command() -> None:
    """Verify that the version subcommand reports the package version."""
    result = _run_cli("version")

    assert result.returncode == 0, result.stderr
    assert __version__ in result.stdout


def test_cli_no_args_prints_versioned_help() -> None:
    """Verify that a bare CLI invocation prints versioned command help."""
    result = _run_cli()

    assert result.returncode == 0, result.stderr
    assert cli_version_text() in result.stdout
    assert "usage: kicad-cruncher" in result.stdout
    assert "Run `kicad-cruncher <command> --help`" in result.stdout


def test_cli_help_lists_manifest_commands() -> None:
    """Verify that manifest commands are visible from root help output."""
    expected_commands = _manifest_commands()

    result = _run_cli("--help")

    assert result.returncode == 0, result.stderr
    assert cli_version_text() in result.stdout
    assert "usage: kicad-cruncher" in result.stdout
    assert "Run `kicad-cruncher <command> --help`" in result.stdout
    for command in expected_commands:
        assert command in result.stdout


def test_cli_help_lists_global_logging_controls() -> None:
    """Verify that root help documents global logging controls."""
    result = _run_cli("--help")

    assert result.returncode == 0, result.stderr
    assert "--quiet" in result.stdout
    assert "--verbose" in result.stdout
    assert "--log-level" in result.stdout


def test_kicad_help_exposes_runtime_helpers() -> None:
    """Verify kicad help exposes workstation helper actions."""
    result = _run_cli("kicad", "--help")

    assert result.returncode == 0, result.stderr
    assert "installs" in result.stdout
    assert "running" in result.stdout
    assert "launch" in result.stdout
    assert "stop" in result.stdout
    assert "prefs" in result.stdout


def test_design_help_describes_design_json_contents() -> None:
    """Verify design help explains the D0 design review payload and options."""
    result = _run_cli("design", "--help")

    assert result.returncode == 0, result.stderr
    assert "design review bundle" in result.stdout
    assert "review_summary.json" in result.stdout
    assert "bom.csv" in result.stdout
    assert "notes.json" in result.stdout
    assert "compilation.json" in result.stdout
    assert ".layout.json" in result.stdout
    assert "pnp.csv" in result.stdout
    assert "board_summary.json" in result.stdout
    assert "routing_context.json" in result.stdout
    assert "--variant" in result.stdout
    assert "--include-source-docs" in result.stdout
    assert "--no-color" in result.stdout


def test_lib_extract_help_describes_lib_cruncher_extraction() -> None:
    """Verify lib-extract help exposes cleaned library ingestion controls."""
    result = _run_cli("lib-extract", "--help")

    assert result.returncode == 0, result.stderr
    assert "lib_cruncher ingestion bundle" in result.stdout
    assert "--mode" not in result.stdout
    assert "project_local" not in result.stdout
    assert "--dedupe" in result.stdout
    assert "--include-asset-scan" in result.stdout
    assert "--no-asset-scan" not in result.stdout
    assert "--validate-kicad-cli" in result.stdout


def test_megamaid_help_describes_project_dissection() -> None:
    """Verify megamaid help exposes aggressive project dissection controls."""
    result = _run_cli("megamaid", "--help")

    assert result.returncode == 0, result.stderr
    assert "decoded embedded project assets" in result.stdout
    assert "design JSON" in result.stdout
    assert "netlists" in result.stdout
    assert "schematic SVGs" in result.stdout
    assert "PCB review SVGs" in result.stdout
    assert "dissection bundle" in result.stdout
    assert "--mode" not in result.stdout
    assert "project_local" not in result.stdout
    assert "--dedupe" in result.stdout
    assert "--include-asset-scan" in result.stdout
    assert "--no-asset-scan" not in result.stdout
    assert "--validate-kicad-cli" in result.stdout


def test_health_help_describes_asset_diagnostics() -> None:
    """Verify health help exposes asset diagnostic controls."""
    result = _run_cli("health", "--help")

    assert result.returncode == 0, result.stderr
    assert "model references" in result.stdout
    assert "--fail-on-issues" in result.stdout


def test_project_lib_help_describes_project_local_extraction() -> None:
    """Verify project-lib help exposes metadata-preserving extraction controls."""
    result = _run_cli("project-lib", "--help")

    assert result.returncode == 0, result.stderr
    assert "metadata-preserving project-local" in result.stdout
    assert "--mode" not in result.stdout
    assert "--dedupe" not in result.stdout
    assert "--include-asset-scan" in result.stdout
    assert "--no-asset-scan" not in result.stdout
    assert "--no-update-library-tables" in result.stdout
    assert "--symbol-library-dir" in result.stdout
    assert "--footprint-library-dir" in result.stdout
    assert "--symbol-library-name" in result.stdout
    assert "--footprint-library-name" in result.stdout
    assert "--include-models" in result.stdout
    assert "--relink-dry-run" in result.stdout
    assert "--relink-sources" in result.stdout
    assert "--repair-cache-links" in result.stdout
    assert "--validate-kicad-cli" in result.stdout
    assert "default: ./local-library" in result.stdout


@pytest.mark.parametrize("alias", ("design-review", "dr"))
def test_design_alias_help_starts(alias: str) -> None:
    """Verify the public design review aliases start and print help."""
    result = _run_cli(alias, "--help")

    assert result.returncode == 0, result.stderr
    assert "usage:" in result.stdout
    assert "design review bundle" in result.stdout


def test_pcb_svg_help_describes_config_and_hlr() -> None:
    """Verify pcb-svg help explains config-driven SVG/HLR behavior."""
    result = _run_cli("pcb-svg", "--help")

    assert result.returncode == 0, result.stderr
    assert "pcb.svg.config" in result.stdout
    assert "geometer-backed assembly HLR" in result.stdout
    assert ".kicad_pcb" in result.stdout


def test_pcb_layer_step_help_describes_fixture_step_config() -> None:
    """Verify pcb-layer-step help explains fixture-alignment STEP behavior."""
    result = _run_cli("pcb-layer-step", "--help")

    assert result.returncode == 0, result.stderr
    assert "fixture-alignment model" in result.stdout
    assert "pcb-layer-step.jsonc" in result.stdout
    assert ".kicad_pcb" in result.stdout


def test_plugin_help_describes_install_flow() -> None:
    """Verify plugin help exposes the KiCad IPC install surface."""
    result = _run_cli("plugin", "install", "--help")

    assert result.returncode == 0, result.stderr
    assert "--enable-api" in result.stdout
    assert "--plugins-dir" in result.stdout
    assert "kicad-cruncher-tools" in result.stdout


def test_daemon_health_outputs_json() -> None:
    """Verify daemon health can be checked without starting a long-running server."""
    result = _run_cli("daemon", "--health")

    assert result.returncode == 0, result.stderr
    payload = json.loads(result.stdout)
    assert payload["schema"] == "kicad_cruncher.daemon.health.a0"
    assert payload["ok"] is True
    assert payload["service"] == "kicad-cruncher"


def test_daemon_help_describes_remote_host_opt_in() -> None:
    """Verify daemon help exposes the explicit remote-bind opt in."""
    result = _run_cli("daemon", "--help")

    assert result.returncode == 0, result.stderr
    assert "--allow-remote-host" in result.stdout


def test_daemon_host_policy_requires_remote_opt_in() -> None:
    """Verify daemon remote binding is explicit instead of accidental."""
    assert daemon_host_is_loopback("127.0.0.1") is True
    assert daemon_host_is_loopback("localhost") is True
    assert daemon_host_is_loopback("::1") is True
    assert daemon_host_is_loopback("0.0.0.0") is False
    assert daemon_host_allowed("0.0.0.0", allow_remote=False) is False
    assert daemon_host_allowed("0.0.0.0", allow_remote=True) is True


def test_pcb_clean_writes_config_and_dry_run_plan(tmp_path: Path) -> None:
    """Verify PCB clean has a CLI/config path before plugin UI work lands."""
    config_path = tmp_path / "pcb.clean.config"
    write_result = _run_cli("pcb", "clean", "--write-config", str(config_path))

    assert write_result.returncode == 0, write_result.stderr
    assert config_path.is_file()
    assert "kicad_cruncher.pcb.clean.config.a0" in config_path.read_text(encoding="utf-8")

    dry_run = _run_cli("pcb", "clean", "board.kicad_pcb", "--config", str(config_path), "--dry-run")
    assert dry_run.returncode == 0, dry_run.stderr
    payload = json.loads(dry_run.stdout)
    assert payload["schema"] == "kicad_cruncher.pcb.clean.plan.a0"
    assert payload["dry_run"] is True
    assert payload["mutation_supported"] is True
    assert payload["apply_policy"]["silkscreen"] == (
        "opt-in through layers.include; not selected by default"
    )


def test_plugin_install_dry_run_accepts_explicit_target(tmp_path: Path) -> None:
    """Verify plugin installer can dry-run against an explicit KiCad plugin folder."""
    plugins_dir = tmp_path / "KiCad" / "10.0" / "plugins"
    result = _run_cli(
        "plugin",
        "install",
        "--plugins-dir",
        str(plugins_dir),
        "--dry-run",
        "--enable-api",
    )

    assert result.returncode == 0, result.stderr
    assert "Would install kicad-cruncher-tools" in result.stdout
    assert "com.wavenumber.kicad-cruncher.tools" in result.stdout
    assert not plugins_dir.exists()


def test_plugin_install_enable_api_sets_discovered_kicad_python(tmp_path: Path) -> None:
    """Verify plugin install can configure KiCad IPC with the bundled Python path."""
    plugins_dir = tmp_path / "KiCad" / "10.0" / "plugins"
    config_root = tmp_path / "config"
    config_path = config_root / "10.0" / "kicad_common.json"
    install_root = tmp_path / "KiCadInstall" / "10.0"
    bin_dir = install_root / "bin"
    python_path = bin_dir / ("python.exe" if os.name == "nt" else "python3")
    kicad_cli_path = bin_dir / ("kicad-cli.exe" if os.name == "nt" else "kicad-cli")
    config_path.parent.mkdir(parents=True)
    bin_dir.mkdir(parents=True)
    config_path.write_text('{"api": {}}\n', encoding="utf-8")
    python_path.write_text("", encoding="utf-8")
    kicad_cli_path.write_text("", encoding="utf-8")
    env = os.environ.copy()
    env["KICAD_CONFIG_HOME"] = str(config_root)
    env["KICAD_INSTALL_ROOT"] = str(install_root)

    result = _run_cli(
        "plugin",
        "install",
        "--plugins-dir",
        str(plugins_dir),
        "--kicad-version",
        "10.0",
        "--enable-api",
        env=env,
    )

    payload = json.loads(config_path.read_text(encoding="utf-8"))
    assert result.returncode == 0, result.stderr
    assert "Updated KiCad 10.0 config: enable KiCad IPC API" in result.stdout
    assert f"Updated KiCad 10.0 config: set Python interpreter to {python_path}" in result.stdout
    assert payload["api"]["enable_server"] is True
    assert payload["api"]["interpreter_path"] == str(python_path)


def test_plugin_management_commands_use_manifest_identifier(tmp_path: Path) -> None:
    """Verify plugin list/status/install/uninstall share the manifest identifier."""
    plugins_dir = tmp_path / "KiCad" / "10.0" / "plugins"

    list_result = _run_cli("plugin", "list-targets", "--plugins-dir", str(plugins_dir))
    before_status = _run_cli("plugin", "status", "--plugins-dir", str(plugins_dir))
    install_result = _run_cli("plugin", "install", "--plugins-dir", str(plugins_dir))
    after_status = _run_cli("plugin", "status", "--plugins-dir", str(plugins_dir))
    dry_uninstall = _run_cli("plugin", "uninstall", "--plugins-dir", str(plugins_dir), "--dry-run")
    uninstall_result = _run_cli("plugin", "uninstall", "--plugins-dir", str(plugins_dir))

    target_dir = plugins_dir / "com.wavenumber.kicad-cruncher.tools"
    assert list_result.returncode == 0, list_result.stderr
    assert f"custom: {plugins_dir}" in list_result.stdout
    assert before_status.returncode == 0, before_status.stderr
    assert "installed=false" in before_status.stdout
    assert install_result.returncode == 0, install_result.stderr
    assert "Installed kicad-cruncher-tools" in install_result.stdout
    assert after_status.returncode == 0, after_status.stderr
    assert "installed=true" in after_status.stdout
    assert dry_uninstall.returncode == 0, dry_uninstall.stderr
    assert "Would uninstall kicad-cruncher-tools" in dry_uninstall.stdout
    assert uninstall_result.returncode == 0, uninstall_result.stderr
    assert not target_dir.exists()


def test_kicad_installs_reports_env_install_with_nightly_json(tmp_path: Path) -> None:
    """Verify kicad installs reports env-discovered nightly install roots."""
    install_root = tmp_path / "KiCad" / "10.99"
    bin_dir = install_root / "bin"
    bin_dir.mkdir(parents=True)
    (bin_dir / "kicad-cli").write_text("", encoding="utf-8")
    (bin_dir / "pcbnew").write_text("", encoding="utf-8")
    env = os.environ.copy()
    env["KICAD_INSTALL_ROOT"] = str(install_root)

    result = _run_cli("kicad", "installs", "--version", "10.99", "--json", env=env)

    assert result.returncode == 0, result.stderr
    payload = json.loads(result.stdout)
    assert payload["schema"] == "kicad_cruncher.kicad.installs.a0"
    assert payload["installs"][0]["version"] == "10.99"
    assert payload["installs"][0]["nightly"] is True
    assert payload["installs"][0]["executables"]["pcbnew"] == str(bin_dir / "pcbnew")


def test_kicad_prefs_reports_env_config_documents_and_api(tmp_path: Path) -> None:
    """Verify kicad prefs reports env-discovered config and plugin paths."""
    config_root = tmp_path / "config"
    config_path = config_root / "10.99" / "kicad_common.json"
    documents_root = tmp_path / "documents" / "KiCad"
    plugins_dir = documents_root / "10.99" / "plugins"
    python_path = tmp_path / "KiCad" / "10.99" / "bin" / "python"
    config_path.parent.mkdir(parents=True)
    plugins_dir.mkdir(parents=True)
    python_path.parent.mkdir(parents=True)
    python_path.write_text("", encoding="utf-8")
    config_path.write_text(
        json.dumps({"api": {"enable_server": True, "interpreter_path": str(python_path)}}),
        encoding="utf-8",
    )
    env = os.environ.copy()
    env["KICAD_CONFIG_HOME"] = str(config_root)
    env["KICAD_DOCUMENTS_HOME"] = str(documents_root)

    result = _run_cli("kicad", "prefs", "--version", "10.99", "--json", env=env)

    assert result.returncode == 0, result.stderr
    payload = json.loads(result.stdout)
    record = payload["preferences"][0]
    assert payload["schema"] == "kicad_cruncher.kicad.prefs.a0"
    assert record["version"] == "10.99"
    assert record["nightly"] is True
    assert record["config_path"] == str(config_path)
    assert record["plugins_dir"] == str(plugins_dir)
    assert record["api_enabled"] is True
    assert record["python_interpreter"] == str(python_path)
    assert record["python_exists"] is True


def test_kicad_launch_dry_run_uses_requested_version_app_and_project(tmp_path: Path) -> None:
    """Verify kicad launch can build a safe command without starting KiCad."""
    install_root = tmp_path / "KiCad" / "10.99"
    bin_dir = install_root / "bin"
    project = tmp_path / "board.kicad_pcb"
    bin_dir.mkdir(parents=True)
    project.write_text("", encoding="utf-8")
    (bin_dir / "kicad-cli").write_text("", encoding="utf-8")
    (bin_dir / "pcbnew").write_text("", encoding="utf-8")
    env = os.environ.copy()
    env["KICAD_INSTALL_ROOT"] = str(install_root)

    result = _run_cli(
        "kicad",
        "launch",
        "--version",
        "10.99",
        "--app",
        "pcbnew",
        "--project",
        str(project),
        "--dry-run",
        "--json",
        env=env,
    )

    assert result.returncode == 0, result.stderr
    payload = json.loads(result.stdout)
    assert payload["schema"] == "kicad_cruncher.kicad.launch.a0"
    assert payload["dry_run"] is True
    assert payload["pid"] is None
    assert payload["command"] == [str(bin_dir / "pcbnew"), str(project)]


def test_kicad_launch_new_flag_prevents_last_project_reload(tmp_path: Path) -> None:
    """Verify kicad launch exposes KiCad's project-manager --new switch."""
    install_root = tmp_path / "KiCad" / "10.0"
    bin_dir = install_root / "bin"
    bin_dir.mkdir(parents=True)
    (bin_dir / "kicad").write_text("", encoding="utf-8")
    (bin_dir / "kicad-cli").write_text("", encoding="utf-8")
    env = os.environ.copy()
    env["KICAD_INSTALL_ROOT"] = str(install_root)

    result = _run_cli(
        "kicad",
        "launch",
        "--version",
        "10.0",
        "--new",
        "--dry-run",
        "--json",
        env=env,
    )

    assert result.returncode == 0, result.stderr
    payload = json.loads(result.stdout)
    assert payload["command"] == [str(bin_dir / "kicad"), "--new"]


def test_kicad_windows_process_parser_infers_version() -> None:
    """Verify Windows process JSON parser normalizes KiCad process records."""
    payload = json.dumps(
        {
            "ProcessId": 1234,
            "Name": "kicad.exe",
            "ExecutablePath": r"C:\Program Files\KiCad\10.99\bin\kicad.exe",
            "CommandLine": r'"C:\Program Files\KiCad\10.99\bin\kicad.exe"',
        }
    )

    processes = kicad_runtime._processes_from_windows_json(payload)

    assert len(processes) == 1
    assert processes[0].pid == 1234
    assert processes[0].name == "kicad.exe"
    assert processes[0].version == "10.99"


def test_kicad_stop_is_dry_run_by_default(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Verify kicad stop does not terminate processes without --all."""
    process = kicad_runtime.KiCadProcess(
        pid=1234,
        name="kicad.exe",
        executable=r"C:\Program Files\KiCad\10.99\bin\kicad.exe",
        command_line=None,
        version="10.99",
    )

    def fail_terminate(_process: kicad_runtime.KiCadProcess) -> dict[str, object]:
        raise AssertionError("stop should be dry-run without --all")

    monkeypatch.setattr(kicad_runtime, "running_kicad_processes", lambda: [process])
    monkeypatch.setattr(kicad_runtime, "_terminate_process", fail_terminate)
    args = argparse.Namespace(
        kicad_action="stop",
        version="10.99",
        app=None,
        all=False,
        json=True,
    )

    assert kicad_runtime.cmd_kicad(args) == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload["dry_run"] is True
    assert payload["results"] == [{"pid": 1234, "name": "kicad.exe", "status": "dry-run"}]


def test_kicad_stop_all_confirms_matching_processes(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Verify --all is the explicit destructive gate for kicad stop."""
    process = kicad_runtime.KiCadProcess(
        pid=1234,
        name="kicad.exe",
        executable=r"C:\Program Files\KiCad\10.99\bin\kicad.exe",
        command_line=None,
        version="10.99",
    )

    def fake_terminate(item: kicad_runtime.KiCadProcess) -> dict[str, object]:
        return {
            "pid": item.pid,
            "name": item.name,
            "status": "stopped",
            "returncode": 0,
        }

    monkeypatch.setattr(kicad_runtime, "running_kicad_processes", lambda: [process])
    monkeypatch.setattr(kicad_runtime, "_terminate_process", fake_terminate)
    args = argparse.Namespace(
        kicad_action="stop",
        version="10.99",
        app=None,
        all=True,
        json=True,
    )

    assert kicad_runtime.cmd_kicad(args) == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload["dry_run"] is False
    assert payload["results"] == [
        {"pid": 1234, "name": "kicad.exe", "status": "stopped", "returncode": 0}
    ]


def test_cli_help_lists_commands_alphabetically() -> None:
    """Verify that root help presents commands in alphabetical order."""
    expected_commands = _manifest_commands()
    result = _run_cli("--help")
    command_pattern = re.compile(r"^    ([a-z0-9][a-z0-9-]*)(?:\s|$)")

    help_commands = [
        match.group(1)
        for line in result.stdout.splitlines()
        if (match := command_pattern.match(line)) is not None
        and match.group(1) in expected_commands
    ]

    assert result.returncode == 0, result.stderr
    assert help_commands == sorted(expected_commands)


def test_cli_help_colorizes_root_command_names_with_kicad_amber() -> None:
    """Verify terminal help highlights root command names in amber/yellow."""
    help_text = "\n".join(
        [
            "positional arguments:",
            "  <command>             Available commands",
            "    design (design-review, dr)",
            "                        generate KiCad design review artifacts",
            "    pcb-layer-step      generate a colored STEP model",
            "    pcb-svg             generate PCB SVG design views",
            "    version             Print version information",
        ]
    )

    colored = _color_command_names_in_help(
        help_text,
        ("design", "pcb-layer-step", "pcb-svg", "version"),
    )
    color = f"{Style.BRIGHT}{Fore.YELLOW}"

    assert f"    {color}design{Style.RESET_ALL} (design-review, dr)" in colored
    assert f"    {color}pcb-layer-step{Style.RESET_ALL}      generate" in colored
    assert f"    {color}pcb-svg{Style.RESET_ALL}             generate" in colored
    assert f"    {color}version{Style.RESET_ALL}             Print" in colored


def test_cli_parser_error_formatter_supports_red_terminal_output() -> None:
    """Verify parser errors can be highlighted in red for terminal output."""
    formatted = _format_parser_error_line(
        "kicad-cruncher",
        "invalid choice: 'netlist'",
        color=True,
    )

    assert formatted == (
        f"{Style.BRIGHT}{Fore.RED}"
        "kicad-cruncher: error: invalid choice: 'netlist'"
        f"{Style.RESET_ALL}\n"
    )


def test_cli_command_help_starts_for_manifest_commands() -> None:
    """Verify that each manifest command has command-level help."""
    expected_commands = _manifest_commands()

    for command in expected_commands:
        result = _run_cli(command, "--help")

        assert result.returncode == 0, f"{command}: {result.stderr}"
        assert cli_version_text() in result.stdout
        assert "usage:" in result.stdout
        assert command in result.stdout


def test_resolve_output_dir_defaults_to_command_subfolder(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Verify shared output policy supports common and command-specific defaults."""
    monkeypatch.chdir(tmp_path)

    output_dir = resolve_output_dir(None, "design")
    assert output_dir == Path("output") / "design"
    assert (tmp_path / "output" / "design").is_dir()

    explicit_dir = tmp_path / "custom"
    resolved = resolve_output_dir(explicit_dir, "design")
    assert resolved == explicit_dir
    assert explicit_dir.is_dir()

    local_library_dir = resolve_output_dir(
        None,
        "project-lib",
        default_dir="local-library",
    )
    assert local_library_dir == Path("local-library")
    assert (tmp_path / "local-library").is_dir()


def test_unknown_command_and_group_without_subaction_show_full_help() -> None:
    """Bad root command shows the same command list as no-args; group cmds show subparser help."""
    no_args = _run_cli()
    assert no_args.returncode == 0
    bad = _run_cli("not-a-real-cmd")
    assert bad.returncode == 2
    assert bad.stdout == ""
    assert no_args.stdout.strip() in bad.stderr
    assert "invalid choice: 'not-a-real-cmd'" in bad.stderr
    assert "(choose from" not in bad.stderr

    for group_cmd in ("kicad", "pcb", "plugin", "project"):
        res = _run_cli(group_cmd)
        assert res.returncode == 2, f"{group_cmd}: {res.stdout} {res.stderr}"
        assert res.stdout == "", f"{group_cmd} leaked stdout: {res.stdout}"
        assert "usage:" in res.stderr, f"{group_cmd} missing subparser help: {res.stderr}"


def test_health_heuristics_exempt_tp_fid_mh_and_flag_real_missing_models(tmp_path: Path) -> None:
    """1-pad TP/FID/MH, board_only, and DNP are exempt; multi-pin U1 & 2-pin TP2 still warn."""
    proj = tmp_path / "demo.kicad_pro"
    proj.write_text('{"meta": {"filename": "demo.kicad_pro"}}\n', encoding="utf-8")
    wrl_model = tmp_path / "legacy_only.wrl"
    wrl_model.write_text("#VRML V2.0 utf8\n", encoding="utf-8")
    pcb = tmp_path / "demo.kicad_pcb"
    pcb.write_text(
        f"""(kicad_pcb (version 20240108) (generator pcbnew)
          (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (37 "F.SilkS" user) (44 "Edge.Cuts" user))
          (gr_rect (start 0 0) (end 40 20) (stroke (width 0.1)) (layer "Edge.Cuts"))
          (footprint "TestPoint:TestPoint_Pad_D1.0mm" (layer "F.Cu") (at 5 5)
            (property "Reference" "TP1" (at 0 0) (layer "F.SilkS"))
            (pad "1" smd circle (at 0 0) (size 1.0 1.0) (layers "F.Cu")))
          (footprint "Fiducial:Fiducial_1mm_Mask2mm" (layer "F.Cu") (at 8 5)
            (property "Reference" "FID1" (at 0 0) (layer "F.SilkS"))
            (pad "1" smd circle (at 0 0) (size 1.0 1.0) (layers "F.Cu")))
          (footprint "MountingHole:MountingHole_3.2mm" (layer "F.Cu") (at 12 5)
            (property "Reference" "H1" (at 0 0) (layer "F.SilkS"))
            (pad "" np_thru_hole circle (at 0 0) (size 3.2 3.2) (drill 3.2) (layers "*.Cu")))
          (footprint "Symbol:Logo_BoardOnly" (layer "F.Cu") (at 16 5) (attr board_only)
            (property "Reference" "G1" (at 0 0) (layer "F.SilkS")))
          (footprint "Resistor_SMD:R_0603" (layer "F.Cu") (at 20 5) (attr smd dnp)
            (property "Reference" "R9" (at 0 0) (layer "F.SilkS"))
            (pad "1" smd rect (at -0.8 0) (size 0.8 0.9) (layers "F.Cu"))
            (pad "2" smd rect (at 0.8 0) (size 0.8 0.9) (layers "F.Cu")))
          (footprint "Package_SO:SOIC-8" (layer "F.Cu") (at 26 5)
            (property "Reference" "U1" (at 0 0) (layer "F.SilkS"))
            (pad "1" smd rect (at -2 -1) (size 1.0 0.6) (layers "F.Cu"))
            (pad "2" smd rect (at -2 1) (size 1.0 0.6) (layers "F.Cu")))
          (footprint "Connector_PinHeader:PinHeader_1x02" (layer "F.Cu") (at 32 5)
            (property "Reference" "TP2" (at 0 0) (layer "F.SilkS"))
            (pad "1" thru_hole rect (at 0 0) (size 1.7 1.7) (drill 1.0) (layers "*.Cu"))
            (pad "2" thru_hole oval (at 2.54 0) (size 1.7 1.7) (drill 1.0) (layers "*.Cu")))
          (footprint "Package_SO:SOT-23" (layer "F.Cu") (at 36 12)
            (property "Reference" "Q1" (at 0 0) (layer "F.SilkS"))
            (pad "1" smd rect (at -1 0) (size 0.6 0.8) (layers "F.Cu"))
            (pad "2" smd rect (at 1 0) (size 0.6 0.8) (layers "F.Cu"))
            (model "{wrl_model.as_posix()}")))""",
        encoding="utf-8",
    )
    out_dir = tmp_path / "health_out"
    res = _run_cli("health", str(proj), "-o", str(out_dir), "--show-exempt", "--no-color")
    assert res.returncode == 0, res.stderr
    assert res.stdout == ""
    assert "Project Health" in res.stderr
    assert "Missing 3D Models" in res.stderr
    assert "WRL-only models" in res.stderr
    assert "Ignored (expected model-less: 5)" in res.stderr

    report = json.loads((out_dir / "project_health.json").read_text(encoding="utf-8"))
    summary = report["summary"]
    issues = report["issues"]
    actionable_refs = sorted(
        d for item in issues["footprints_without_models"] for d in item["designators"]
    )
    exempt_refs = sorted(
        d for item in issues["exempt_footprints_without_models"] for d in item["designators"]
    )
    assert actionable_refs == ["TP2", "U1"]
    assert exempt_refs == ["FID1", "G1", "H1", "R9", "TP1"]
    assert summary["wrl_only_models"] == 1
    assert summary["fitted_footprints"] == 3  # Q1 (modeled) + U1 + TP2
    assert summary["modeled_footprints"] == 1

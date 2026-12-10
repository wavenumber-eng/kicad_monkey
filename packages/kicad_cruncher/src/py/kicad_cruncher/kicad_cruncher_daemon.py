"""Local KiCad Cruncher daemon application, KiCad IPC relay, and streaming job runner."""

from __future__ import annotations

import json
import time
from collections import Counter
from dataclasses import dataclass
from datetime import UTC, datetime
from importlib.metadata import version as distribution_version
from pathlib import Path

from kicad_cruncher._version import __version__
from kicad_cruncher.kicad_cruncher_daemon_jobs import (
    ANSI_BOLD,
    ANSI_BRIGHT_CYAN,
    ANSI_DIM,
    ANSI_GREEN,
    ANSI_RESET,
    ANSI_YELLOW,
    DaemonJobManager,
    JobEmitter,
    kcr_python_argv,
)
from kicad_cruncher.kicad_cruncher_daemon_ui import tool_center_html as _tool_center_html
from kicad_cruncher.kicad_cruncher_live_ipc import (
    LiveIpcError,
    connect_live_kicad,
    open_live_board,
)
from kicad_cruncher.kicad_cruncher_pcb_clean import (
    apply_pcb_clean,
    build_pcb_clean_mutation_request,
    default_pcb_clean_config,
    load_pcb_clean_config,
    pcb_clean_operations_on_board,
    plan_pcb_clean,
)
from kicad_cruncher.kicad_cruncher_pcb_clean_ipc import clean_live_pcb
from kicad_cruncher.kicad_cruncher_plugin_installer import (
    DEFAULT_KICAD_VERSIONS,
    kicad_common_path,
)

DAEMON_API_SCHEMA = "kicad_cruncher.daemon.health.a0"
DAEMON_COMMANDS_SCHEMA = "kicad_cruncher.daemon.commands.a0"
DAEMON_KICAD_SESSION_SCHEMA = "kicad_cruncher.daemon.kicad_session.a0"
DAEMON_PCB_LAYER_CLEANUP_REQUEST_SCHEMA = "kicad_cruncher.daemon.pcb.layer_cleanup.request.a0"
DAEMON_PCB_LAYER_CLEANUP_RESPONSE_SCHEMA = "kicad_cruncher.daemon.pcb.layer_cleanup.response.a0"
DEFAULT_DAEMON_HOST = "127.0.0.1"
DEFAULT_DAEMON_PORT = 8765
_SESSION_PROBE_TIMEOUT_MS = 3_000


@dataclass
class _RegisteredKiCadSession:
    socket_path: str | None = None
    kicad_token: str | None = None
    source: str | None = None
    registered_at: str | None = None


_ACTIVE_SESSION = _RegisteredKiCadSession()
_JOB_MANAGER = DaemonJobManager()


def _daemon_font_path(filename: str) -> Path | None:
    if filename not in {"kicad-stroke.woff2", "kicad-stroke-bold.woff2"}:
        return None
    path = Path(__file__).resolve().parent / "daemon_assets" / filename
    return path if path.is_file() else None


def _monkey_icon_path(*, light: bool = False) -> Path:
    filename = "monkey-light-48.png" if light else "monkey-48.png"
    return (
        Path(__file__).resolve().parent
        / "kicad_plugins"
        / "kicad-cruncher-tools"
        / "resources"
        / filename
    )


def _detect_kicad_theme(kicad_version: str | None = None) -> str:
    """Read KiCad's appearance.app_theme (0=light, 1=dark, 2=auto) from kicad_common.json."""
    versions: list[str] = []
    if kicad_version:
        parts = kicad_version.strip().split(".")
        if len(parts) >= 2:
            versions.append(f"{parts[0]}.{parts[1].split('-')[0]}")
    for ver in DEFAULT_KICAD_VERSIONS:
        if ver not in versions:
            versions.append(ver)
    for ver in versions:
        cfg_path = kicad_common_path(ver)
        if not cfg_path.is_file():
            continue
        try:
            payload = json.loads(cfg_path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            continue
        appearance = payload.get("appearance") if isinstance(payload, dict) else None
        if not isinstance(appearance, dict):
            continue
        raw = appearance.get("app_theme")
        if raw == 0:
            return "light"
        if raw == 1:
            return "dark"
        if raw == 2:
            return "auto"
    return "auto"


def register_kicad_session(payload: dict[str, object]) -> dict[str, object]:
    """Store KiCad's injected IPC socket/token from a plugin action and probe status."""
    if bool(payload.get("disconnect", False)):
        _ACTIVE_SESSION.socket_path = None
        _ACTIVE_SESSION.kicad_token = None
        _ACTIVE_SESSION.source = None
        _ACTIVE_SESSION.registered_at = None
        return daemon_kicad_session_payload(probe_live=False)

    socket_raw = str(payload.get("socket_path") or "").strip()
    token_raw = str(payload.get("kicad_token") or "").strip()
    source_raw = str(payload.get("source") or "kicad-ipc-plugin").strip()
    if socket_raw:
        _ACTIVE_SESSION.socket_path = socket_raw
    if token_raw:
        _ACTIVE_SESSION.kicad_token = token_raw
    _ACTIVE_SESSION.source = source_raw or "kicad-ipc-plugin"
    _ACTIVE_SESSION.registered_at = datetime.now(UTC).isoformat()
    return daemon_kicad_session_payload(probe_live=True)


def daemon_health_payload() -> dict[str, object]:
    """Return the daemon health payload shared by CLI and HTTP routes."""
    return {
        "schema": DAEMON_API_SCHEMA,
        "ok": True,
        "service": "kicad-cruncher",
        "version": __version__,
        "controlled_dependencies": {
            "kicad-monkey": _safe_distribution_version("kicad-monkey"),
            "wn-geometer": _safe_distribution_version("wn-geometer"),
        },
    }


def daemon_command_inventory_payload() -> dict[str, object]:
    """Return the local daemon command inventory."""
    return {
        "schema": DAEMON_COMMANDS_SCHEMA,
        "service": "kicad-cruncher",
        "version": __version__,
        "commands": [
            {
                "id": "pcb.clean",
                "name": "PCB Clean",
                "status": "available",
                "adapters": ["cli:file", "daemon:file", "daemon:live", "daemon:kicad-ipc-plan"],
                "endpoint": "/api/v1/pcb/layer-cleanup",
                "job_endpoint": "/api/v1/jobs/pcb-clean",
                "config_schema": "kicad_cruncher.pcb.clean.config.a0",
                "description": (
                    "Plan or apply safe documentation-layer cleanup for KiCad PCB files "
                    "or live open KiCad boards under KiCad's commit/undo model."
                ),
            },
            {
                "id": "pcb.vdoc",
                "name": "Virtual Layer Refresh",
                "status": "available",
                "adapters": ["cli:live", "daemon:live"],
                "job_endpoint": "/api/v1/jobs/vdoc-refresh",
                "description": (
                    "Refresh baked virtual documentation layers on the live open KiCad board "
                    "using verified safe reload."
                ),
            },
        ],
    }


def daemon_kicad_session_payload(*, probe_live: bool = True) -> dict[str, object]:
    """Return daemon-visible KiCad session state, probing the live IPC socket when available."""
    base: dict[str, object] = {
        "schema": DAEMON_KICAD_SESSION_SCHEMA,
        "connected": False,
        "socket_path": _ACTIVE_SESSION.socket_path,
        "source": _ACTIVE_SESSION.source,
        "registered_at": _ACTIVE_SESSION.registered_at,
        "kicad_version": None,
        "kicad_theme": _detect_kicad_theme(None),
        "board_path": None,
        "board_name": None,
        "is_dirty": None,
    }
    if not probe_live:
        base["reason"] = "disconnected"
        return base

    try:
        with connect_live_kicad(
            socket_path=_ACTIVE_SESSION.socket_path,
            kicad_token=_ACTIVE_SESSION.kicad_token,
            timeout_ms=_SESSION_PROBE_TIMEOUT_MS,
            client_name="kcr-daemon-probe",
        ) as session:
            snapshot = open_live_board(session, socket_path=_ACTIVE_SESSION.socket_path)
            base.update(
                {
                    "connected": True,
                    "kicad_version": snapshot.kicad_version,
                    "kicad_theme": _detect_kicad_theme(snapshot.kicad_version),
                    "board_path": str(snapshot.board_path),
                    "board_name": snapshot.board_path.name,
                    "is_dirty": snapshot.is_dirty,
                    "reason": None,
                }
            )
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        base["reason"] = str(exc)
    return base


def daemon_pcb_layer_cleanup(payload: dict[str, object]) -> dict[str, object]:
    """Plan or apply PCB layer cleanup synchronously through the daemon contract."""
    mode = str(payload.get("mode", "kicad-ipc") or "kicad-ipc").strip()
    board_path = _payload_path(payload, "board_path")
    config_path = _payload_path(payload, "config_path")
    apply = bool(payload.get("apply", False))

    if mode in {"live", "kicad-live"}:
        return _daemon_pcb_clean_live(config_path=config_path, apply=apply)

    if mode in {"file", "direct-file"}:
        result = (
            apply_pcb_clean(board_path=board_path, config_path=config_path)
            if apply
            else plan_pcb_clean(board_path=board_path, config_path=config_path, dry_run=True)
        )
        return _daemon_pcb_layer_cleanup_response(
            mode=mode,
            applied=apply and result.get("status") == "applied",
            result=result,
        )

    if mode in {"kicad-ipc", "ipc", "ipc-plan"}:
        result = build_pcb_clean_mutation_request(
            board_path=board_path,
            config_path=config_path,
        )
        return _daemon_pcb_layer_cleanup_response(
            mode="kicad-ipc",
            applied=False,
            result=result,
            message="plugin must apply returned operations through KiCad IPC commit/undo",
        )

    return _daemon_pcb_layer_cleanup_response(
        mode=mode,
        applied=False,
        result={
            "status": "unsupported_mode",
            "supported_modes": ["live", "file", "kicad-ipc"],
        },
        ok=False,
    )


def _daemon_pcb_clean_live(*, config_path: Path | None, apply: bool) -> dict[str, object]:
    try:
        config = load_pcb_clean_config(config_path) if config_path else default_pcb_clean_config()
        with connect_live_kicad(
            socket_path=_ACTIVE_SESSION.socket_path,
            kicad_token=_ACTIVE_SESSION.kicad_token,
            client_name="kcr-daemon-pcb-clean",
        ) as session:
            snapshot = open_live_board(session, socket_path=_ACTIVE_SESSION.socket_path)
            operations = pcb_clean_operations_on_board(snapshot.to_pcb(), config)
            result = clean_live_pcb(
                snapshot.board,
                snapshot.source_text,
                operations,
                apply=apply,
            )
            return _daemon_pcb_layer_cleanup_response(
                mode="live",
                applied=apply and result.get("status") == "applied",
                result={"board": str(snapshot.board_path), **result},
            )
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        return _daemon_pcb_layer_cleanup_response(
            mode="live",
            applied=False,
            result={"status": "error", "error": str(exc)},
            ok=False,
            message=str(exc),
        )


def start_pcb_clean_job(payload: dict[str, object]) -> dict[str, object]:
    """Launch PCB Clean as a background streaming job with live ANSI terminal updates."""
    mode = str(payload.get("mode", "live") or "live").strip()
    board_path = _payload_path(payload, "board_path")
    config_path = _payload_path(payload, "config_path")
    apply = bool(payload.get("apply", False))

    cmd_parts = ["kcr", "pcb", "clean"]
    if mode in {"live", "kicad-live"}:
        cmd_parts.append("--live")
    elif board_path is not None:
        cmd_parts.append(str(board_path))
    if config_path is not None:
        cmd_parts.extend(["--config", str(config_path)])
    if not apply:
        cmd_parts.append("--dry-run")
    command_display = " ".join(cmd_parts)
    title = "PCB Clean (Apply)" if apply else "PCB Clean (Preview)"

    def _runner(emitter: JobEmitter) -> int:
        t0 = time.monotonic()
        if mode in {"live", "kicad-live"}:
            return _run_live_pcb_clean_streaming(
                emitter,
                config_path=config_path,
                apply=apply,
                t0=t0,
            )

        emitter.stage("Running PCB Clean...", progress=0.35)
        emitter.step_info("Mode", f"{mode} ({'apply' if apply else 'dry-run'})")
        if board_path is not None:
            emitter.step_info("Board", str(board_path))
        response = daemon_pcb_layer_cleanup(payload)
        emitter.result(response)
        if response.get("ok") is False:
            emitter.step_err("PCB Clean failed", str(response.get("message") or ""))
            return 1
        elapsed = time.monotonic() - t0
        emitter.step_ok("PCB Clean", f"{mode} completed in {elapsed:.2f}s")
        return 0

    job = _JOB_MANAGER.start_python_job(title=title, command=command_display, runner=_runner)
    return {"ok": True, **job.to_summary()}


def _run_live_pcb_clean_streaming(
    emitter: JobEmitter,
    *,
    config_path: Path | None,
    apply: bool,
    t0: float,
) -> int:
    emitter.stage("Loading cleanup configuration...", progress=0.10)
    config = load_pcb_clean_config(config_path) if config_path else default_pcb_clean_config()
    if config_path is not None:
        emitter.step_info("Config", str(config_path))

    emitter.stage("Connecting to KiCad IPC...", progress=0.22)
    emitter.step_info("Connecting to KiCad IPC...", _ACTIVE_SESSION.socket_path or "default pipe")
    try:
        with connect_live_kicad(
            socket_path=_ACTIVE_SESSION.socket_path,
            kicad_token=_ACTIVE_SESSION.kicad_token,
            client_name="kcr-daemon-pcb-clean",
        ) as session:
            emitter.stage("Reading live PCB snapshot...", progress=0.38)
            snapshot = open_live_board(session, socket_path=_ACTIVE_SESSION.socket_path)
            ver = snapshot.kicad_version or "KiCad"
            dirty_note = " (unsaved edits)" if snapshot.is_dirty else ""
            emitter.step_ok(
                f"Connected ({ver})",
                dirty_note.strip(),
                target=snapshot.board_path.name,
            )

            emitter.stage("Scanning footprints & documentation layers...", progress=0.58)
            pcb = snapshot.to_pcb()
            operations = pcb_clean_operations_on_board(pcb, config)
            counts = Counter(str(op.get("op", "unknown")) for op in operations)
            if not operations:
                emitter.step_ok("Board is already clean", "0 operations needed")
            else:
                emitter.step_info(
                    f"Planned {len(operations)} operation(s)",
                    f"across {len(pcb.footprints)} footprints",
                )
                for op_name, count in sorted(counts.items()):
                    emitter.line(
                        f"    {ANSI_DIM}•{ANSI_RESET} {ANSI_BRIGHT_CYAN}{op_name:<34}{ANSI_RESET} "
                        f"{ANSI_BOLD}{count}{ANSI_RESET}"
                    )

            if apply:
                emitter.stage("Committing cleanup to KiCad (Ctrl+Z undoable)...", progress=0.80)
                emitter.step_info("Committing changes to KiCad IPC...")
            else:
                emitter.stage("Building live preview...", progress=0.82)

            result = clean_live_pcb(
                snapshot.board,
                snapshot.source_text,
                operations,
                apply=apply,
            )
            response = _daemon_pcb_layer_cleanup_response(
                mode="live",
                applied=apply and result.get("status") == "applied",
                result={"board": str(snapshot.board_path), **result},
            )
            emitter.result(response)

            elapsed = time.monotonic() - t0
            removed = result.get("removed_items", 0)
            hidden = result.get("hidden_fields", 0)
            skipped = result.get("skipped_operations")
            if isinstance(skipped, dict) and skipped:
                skipped_str = ", ".join(f"{k}={v}" for k, v in sorted(skipped.items()))
                emitter.step_warn("Skipped (not supported over direct IPC):", skipped_str)

            if apply and response.get("applied"):
                emitter.line()
                summary = f"({removed} removed, {hidden} fields hidden in {elapsed:.2f}s)"
                emitter.line(
                    f"{ANSI_GREEN}{ANSI_BOLD}✓ PCB Clean applied{ANSI_RESET} "
                    f"{ANSI_DIM}{summary}{ANSI_RESET}"
                )
                emitter.line(
                    f"  {ANSI_YELLOW}Undo:{ANSI_RESET} Press {ANSI_BOLD}Ctrl+Z{ANSI_RESET} "
                    "in KiCad PCB Editor to revert."
                )
            elif apply:
                emitter.step_ok("PCB Clean", f"no changes applied ({elapsed:.2f}s)")
            else:
                emitter.line()
                summary = f"({removed} removable, {hidden} fields to hide in {elapsed:.2f}s)"
                emitter.line(
                    f"{ANSI_BRIGHT_CYAN}{ANSI_BOLD}✓ Preview ready{ANSI_RESET} "
                    f"{ANSI_DIM}{summary}{ANSI_RESET}"
                )
            return 0
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        err_resp = _daemon_pcb_layer_cleanup_response(
            mode="live",
            applied=False,
            result={"status": "error", "error": str(exc)},
            ok=False,
            message=str(exc),
        )
        emitter.result(err_resp)
        emitter.step_err("PCB Clean failed:", str(exc))
        return 1


def start_vdoc_refresh_job(payload: dict[str, object] | None = None) -> dict[str, object]:
    """Launch ``kcr vdoc --live --reload --stamp-params`` as a streaming subprocess job.

    Saves the open PCB first (with pre-save/pre-reload backups), runs shared doc
    cleanup + full ``User.1``..``User.9`` virtual layer bake with custom KiCad
    layer names and native front/back flip pairs, stamps missing virtual params,
    and reloads the verified board into KiCad.
    """
    opts = payload or {}
    subargs = ["vdoc", "--live", "--reload", "--stamp-params"]
    config_path = _payload_path(opts, "config_path")
    if config_path is not None:
        subargs.extend(["--config", str(config_path)])

    extra_env: dict[str, str] = {}
    if _ACTIVE_SESSION.socket_path:
        extra_env["KICAD_API_SOCKET"] = _ACTIVE_SESSION.socket_path
    if _ACTIVE_SESSION.kicad_token:
        extra_env["KICAD_API_TOKEN"] = _ACTIVE_SESSION.kicad_token

    argv = kcr_python_argv(*subargs)
    display = " ".join(["kcr", *subargs])
    job = _JOB_MANAGER.start_subprocess_job(
        title="Virtual Layer Refresh",
        argv=argv,
        command_display=display,
        extra_env=extra_env,
    )
    return {"ok": True, **job.to_summary()}


def create_app() -> object:
    """Create the FastAPI app for the local daemon."""
    from fastapi import FastAPI
    from fastapi.responses import HTMLResponse, JSONResponse, Response, StreamingResponse

    app = FastAPI(title="KiCad Cruncher Daemon", version=__version__)

    @app.get("/health")
    def health() -> dict[str, object]:
        return daemon_health_payload()

    @app.get("/version")
    def version() -> dict[str, object]:
        return daemon_health_payload()

    @app.get("/icon.png")
    def icon_png() -> Response:
        path = _monkey_icon_path(light=False)
        if path.is_file():
            return Response(content=path.read_bytes(), media_type="image/png")
        return Response(status_code=404)

    @app.get("/icon-light.png")
    def icon_light_png() -> Response:
        path = _monkey_icon_path(light=True)
        if path.is_file():
            return Response(content=path.read_bytes(), media_type="image/png")
        return Response(status_code=404)

    @app.get("/fonts/{filename}")
    def font_asset(filename: str) -> Response:
        path = _daemon_font_path(filename)
        if path is not None:
            return Response(
                content=path.read_bytes(),
                media_type="font/woff2",
                headers={"Cache-Control": "public, max-age=86400"},
            )
        return Response(status_code=404)

    @app.get("/api/v1/commands")
    def commands() -> dict[str, object]:
        return daemon_command_inventory_payload()

    @app.get("/api/v1/kicad/session")
    def kicad_session() -> dict[str, object]:
        return daemon_kicad_session_payload()

    @app.post("/api/v1/kicad/session")
    def set_kicad_session(payload: dict[str, object]) -> dict[str, object]:
        return register_kicad_session(payload)

    @app.post("/api/v1/pcb/layer-cleanup")
    def pcb_layer_cleanup(payload: dict[str, object]) -> dict[str, object]:
        return daemon_pcb_layer_cleanup(payload)

    @app.get("/api/v1/jobs")
    def list_jobs() -> dict[str, object]:
        return {"ok": True, "jobs": _JOB_MANAGER.list_jobs()}

    @app.get("/api/v1/jobs/{job_id}")
    def get_job(job_id: str) -> Response:
        job = _JOB_MANAGER.get(job_id)
        if job is None:
            return JSONResponse(
                {"ok": False, "error": f"Unknown job id: {job_id}"},
                status_code=404,
            )
        return JSONResponse({"ok": True, **job.to_summary(), "result": job.result})

    @app.get("/api/v1/jobs/{job_id}/events")
    def stream_job_events(job_id: str, since: int = 0) -> StreamingResponse:
        return StreamingResponse(
            _JOB_MANAGER.iter_sse(job_id, start_seq=since),
            media_type="text/event-stream",
            headers={
                "Cache-Control": "no-cache",
                "Connection": "keep-alive",
                "X-Accel-Buffering": "no",
            },
        )

    @app.post("/api/v1/jobs/pcb-clean")
    def job_pcb_clean(payload: dict[str, object]) -> dict[str, object]:
        return start_pcb_clean_job(payload)

    @app.post("/api/v1/jobs/vdoc-refresh")
    def job_vdoc_refresh(payload: dict[str, object] | None = None) -> dict[str, object]:
        return start_vdoc_refresh_job(payload)

    @app.get("/")
    def root() -> HTMLResponse:
        return HTMLResponse(_tool_center_html())

    return app


def _payload_path(payload: dict[str, object], key: str) -> Path | None:
    value = payload.get(key)
    if value is None:
        return None
    text = str(value).strip()
    return Path(text).expanduser() if text else None


def _daemon_pcb_layer_cleanup_response(
    *,
    mode: str,
    applied: bool,
    result: dict[str, object],
    ok: bool = True,
    message: str | None = None,
) -> dict[str, object]:
    payload: dict[str, object] = {
        "schema": DAEMON_PCB_LAYER_CLEANUP_RESPONSE_SCHEMA,
        "ok": ok,
        "mode": mode,
        "applied": applied,
        "result": result,
    }
    if message:
        payload["message"] = message
    return payload


def _safe_distribution_version(distribution_name: str) -> str | None:
    try:
        return distribution_version(distribution_name)
    except Exception:
        return None

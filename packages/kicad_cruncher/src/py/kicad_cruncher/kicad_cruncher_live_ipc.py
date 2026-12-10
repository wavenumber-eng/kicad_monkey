"""Shared KiCad IPC session, reload transaction, lock-file, and CLI discovery foundation.

All ``--live`` commands in ``kicad-cruncher`` build on this module so socket
discovery, version-matched ``kicad-cli`` resolution, snapshot hashing, dirty
detection, bounded backup retention, atomic file replacement, and optional
``kicad-python`` (``kipy``) error handling behave consistently everywhere.

``kipy`` is strictly optional and imported lazily inside IPC entry points so
all headless commands and tests run without ``kicad-python`` installed.
"""

from __future__ import annotations

import argparse
import contextlib
import inspect
from collections.abc import Callable, Iterator, Mapping
from contextlib import contextmanager
from dataclasses import dataclass
from datetime import UTC, datetime
from hashlib import sha256
import os
from pathlib import Path
import shutil
import stat
import subprocess
from tempfile import NamedTemporaryFile, TemporaryDirectory, mkdtemp
import time
from typing import TYPE_CHECKING, Any

from kicad_monkey import KiCadPcb

from kicad_cruncher.kicad_cruncher_plugin_installer import discover_kicad_installs

if TYPE_CHECKING:
    from kipy import KiCad
    from kipy.board import Board

DEFAULT_IPC_TIMEOUT_MS = 30_000
MAX_LIVE_BACKUPS = 10
_BACKUP_DIR_NAME = ".kcr-backups"
_SIBLING_PROJECT_FILES = (
    ".kicad_pro",
    ".kicad_dru",
    ".kicad_prl",
)


class LiveIpcError(RuntimeError):
    """Actionable error raised during KiCad live IPC or reload operations."""


def sha256_text(text: str) -> str:
    """Return lowercase hex SHA-256 of UTF-8 text."""
    return sha256(text.encode("utf-8")).hexdigest()


def resolve_ipc_timeout_ms(explicit: int | None = None) -> int:
    """Resolve IPC timeout in milliseconds from CLI arg, env var, or default."""
    if explicit is not None:
        if explicit < 1000:
            raise ValueError("--ipc-timeout must be at least 1000 ms")
        return int(explicit)
    raw = os.environ.get("KCR_IPC_TIMEOUT_MS", "").strip()
    if raw:
        try:
            parsed = int(raw)
        except ValueError as exc:
            raise ValueError(f"Invalid KCR_IPC_TIMEOUT_MS value: {raw!r}") from exc
        if parsed < 1000:
            raise ValueError("KCR_IPC_TIMEOUT_MS must be at least 1000 ms")
        return parsed
    return DEFAULT_IPC_TIMEOUT_MS


def default_ipc_socket_hint() -> str:
    """Return the platform-appropriate default KiCad IPC socket path hint."""
    env_sock = os.environ.get("KICAD_API_SOCKET", "").strip()
    if env_sock:
        return env_sock
    if os.name == "nt":
        return r"ipc://\\.\pipe\kicad\api.sock"
    return "ipc:///tmp/kicad/api.sock"


def add_live_arguments(
    parser: argparse.ArgumentParser,
    *,
    include_reload: bool = False,
    live_help: str = "Read from (or apply to) the currently open KiCad PCB via IPC",
    reload_help: str = "Verify in headless KiCad, save, back up, and reload the open board (clears PCB undo history)",
) -> None:
    """Attach standard ``--live`` / IPC / optional ``--reload`` flags to a subparser."""
    parser.add_argument("--live", action="store_true", help=live_help)
    parser.add_argument(
        "--ipc-socket",
        metavar="SOCKET",
        default=None,
        help="KiCad IPC socket URI for --live mode (default: $KICAD_API_SOCKET, or KiCad's default local socket)",
    )
    parser.add_argument(
        "--ipc-timeout",
        type=int,
        default=None,
        metavar="MS",
        help=f"KiCad IPC timeout in milliseconds (default: {DEFAULT_IPC_TIMEOUT_MS} or KCR_IPC_TIMEOUT_MS)",
    )
    if include_reload:
        parser.add_argument("--reload", action="store_true", help=reload_help)
        parser.add_argument(
            "--reload-kicad-cli",
            metavar="PATH",
            default=None,
            help="Explicit kicad-cli executable for scratch reload verification",
        )


def check_kicad_lock_files(target_path: Path, *, hint: str | None = None) -> None:
    """Refuse in-place writes while KiCad lock files are present beside ``target_path``."""
    parent = target_path.parent
    stem = target_path.stem
    name = target_path.name
    candidates = (
        parent / f"~{name}.lck",
        parent / f".{name}.lck",
        parent / f"{name}.lck",
        parent / f"~{stem}.kicad_pro.lck",
        parent / f"{stem}.kicad_pro.lck",
    )
    for lock in candidates:
        if lock.exists():
            tail = (
                hint
                or f"close KiCad before modifying {name} in place, or use --live / --dry-run / -o OUTPUT"
            )
            raise RuntimeError(f"KiCad lock file detected ({lock.name}); {tail}")


def _cli_executable_in_install(install_root: Path) -> Path | None:
    """Find ``kicad-cli`` inside a KiCad install root across Windows, macOS, and Linux."""
    names = ("kicad-cli.exe", "kicad-cli") if os.name == "nt" else ("kicad-cli",)
    search_dirs = (
        install_root / "bin",
        install_root / "Contents" / "MacOS",
        install_root / "MacOS",
        install_root,
    )
    for directory in search_dirs:
        for name in names:
            cand = directory / name
            if cand.is_file():
                return cand
    return None


def _probe_kicad_cli_version(cli_path: Path) -> str | None:
    try:
        completed = subprocess.run(
            [str(cli_path), "version"],
            capture_output=True,
            check=False,
            text=True,
            timeout=10,
        )
    except Exception:
        return None
    output = (completed.stdout or completed.stderr).strip()
    return output.splitlines()[0].strip() if output else None


def _major_minor(version_text: str | None) -> tuple[int, int] | None:
    if not version_text:
        return None
    parts = version_text.strip().split(".")
    if len(parts) < 2:
        return None
    try:
        return int(parts[0]), int(parts[1].split("-")[0])
    except ValueError:
        return None


def resolve_matching_kicad_cli(
    explicit_path: str | Path | None = None,
    *,
    gui_version: str | None = None,
) -> str | None:
    """Locate a ``kicad-cli`` executable, preferring one matching ``gui_version``."""
    if explicit_path:
        resolved = Path(explicit_path).expanduser().resolve()
        if not resolved.is_file():
            raise ValueError(f"Requested kicad-cli executable not found: {resolved}")
        return str(resolved)

    candidates: list[Path] = []
    seen: set[Path] = set()
    for install_root in discover_kicad_installs():
        cli = _cli_executable_in_install(install_root)
        if cli is not None:
            r = cli.resolve()
            if r not in seen:
                seen.add(r)
                candidates.append(r)

    env_cli = os.environ.get("KICAD_CLI", "").strip()
    if env_cli:
        p = Path(env_cli).expanduser()
        if p.is_file() and p.resolve() not in seen:
            seen.add(p.resolve())
            candidates.append(p.resolve())

    which_cli = shutil.which("kicad-cli")
    if which_cli:
        p = Path(which_cli).resolve()
        if p not in seen:
            seen.add(p)
            candidates.append(p)

    if not candidates:
        return None

    from kicad_cruncher.kicad_cruncher_plugin_installer import kicad_path_flavor

    target_mm = _major_minor(gui_version)
    want_kicad_x = bool(gui_version and "kicad-x" in gui_version.casefold())
    if target_mm is not None:
        # Match path or probed version within flavor-matching candidates first,
        # then fall back to other flavors only if no flavor match succeeds.
        target_tag = f"{target_mm[0]}.{target_mm[1]}"
        preferred = [
            cand for cand in candidates if (kicad_path_flavor(cand) == "kicad-x") == want_kicad_x
        ]
        fallback = [
            cand for cand in candidates if (kicad_path_flavor(cand) == "kicad-x") != want_kicad_x
        ]
        for bucket in (preferred, fallback):
            # First try matching directory name (fast, avoids subprocess spawn)
            for cand in bucket:
                if any(part == target_tag for part in cand.parts):
                    return str(cand)
            # Fall back to probing `kicad-cli version`
            for cand in bucket:
                probed = _probe_kicad_cli_version(cand)
                if _major_minor(probed) == target_mm:
                    return str(cand)

    return str(candidates[0])


def require_kipy() -> tuple[Any, type[Exception] | tuple[type[Exception], ...]]:
    """Lazily import ``kipy.KiCad`` and all known ``kipy.errors`` exception classes."""
    try:
        from kipy import KiCad
        from kipy import errors as kipy_errors
    except ImportError as exc:
        raise LiveIpcError(
            "Live IPC mode requires the optional `kicad-python` client "
            "(install with `pip install kicad-cruncher[live]` or `uv pip install kicad-python`)."
        ) from exc
    err_types = tuple(
        cls
        for name in ("KiCadError", "ConnectionError", "ApiError", "FutureVersionError")
        if isinstance((cls := getattr(kipy_errors, name, None)), type)
        and issubclass(cls, Exception)
    )
    return KiCad, (err_types if err_types else RuntimeError)


def live_board_path(board: Board) -> Path:
    """Resolve the absolute on-disk ``.kicad_pcb`` path for an open KiCad board."""
    project_path = str(getattr(board.document.project, "path", "") or "").strip()
    board_filename = str(getattr(board.document, "board_filename", "") or "").strip()
    if not project_path or not board_filename:
        raise ValueError(
            "The open KiCad board has no saved project path on disk. "
            "Save the board inside a project before using --live."
        )
    project_dir = Path(project_path)
    if not project_dir.is_absolute():
        raise ValueError(
            f"KiCad reported a relative project path ({project_path!r}); cannot safely resolve board path."
        )
    return (project_dir / board_filename).resolve()


def _session_kicad_version(session: Any) -> str | None:
    getter = getattr(session, "get_version", None)
    if not callable(getter):
        return None
    try:
        ver = getter()
    except Exception:
        return None
    full = getattr(ver, "full_version", None)
    if isinstance(full, str) and full.strip():
        return full.strip()
    return str(ver).strip() if ver is not None else None


@contextmanager
def connect_live_kicad(
    *,
    socket_path: str | None = None,
    kicad_token: str | None = None,
    timeout_ms: int | None = None,
    client_name: str = "kcr-live",
) -> Iterator[KiCad]:
    """Open a managed KiCad IPC client session with version-skew diagnostics."""
    KiCadCls, KiCadError = require_kipy()
    effective_timeout = resolve_ipc_timeout_ms(timeout_ms)
    effective_socket = socket_path or os.environ.get("KICAD_API_SOCKET") or None
    effective_token = kicad_token or os.environ.get("KICAD_API_TOKEN") or None
    try:
        kwargs: dict[str, Any] = {
            "socket_path": effective_socket,
            "client_name": client_name,
            "timeout_ms": effective_timeout,
        }
        if effective_token is not None:
            kwargs["kicad_token"] = effective_token
        ctx = KiCadCls(**kwargs)
    except (TypeError, AttributeError) as exc:
        raise LiveIpcError(
            f"Incompatible kicad-python client ({exc}). Live IPC requires kicad-python >= 0.10.0.dev0."
        ) from exc
    except KiCadError as exc:
        raise LiveIpcError(
            f"Could not connect to KiCad IPC ({exc}). "
            f"Ensure KiCad is running with API enabled (socket hint: {default_ipc_socket_hint()})."
        ) from exc

    if hasattr(ctx, "__enter__"):
        try:
            with ctx as session:
                yield session
        except (TypeError, AttributeError) as exc:
            raise LiveIpcError(
                f"Incompatible kicad-python client ({exc}). Live IPC requires kicad-python >= 0.10.0.dev0."
            ) from exc
        except KiCadError as exc:
            raise LiveIpcError(str(exc)) from exc
    else:
        try:
            yield ctx
        except KiCadError as exc:
            raise LiveIpcError(str(exc)) from exc


@dataclass(frozen=True)
class LiveBoardSnapshot:
    """Immutable snapshot of a board currently open in KiCad."""

    board: Any
    board_path: Path
    project_path: Path | None
    source_text: str
    snapshot_sha256: str
    disk_bytes: bytes | None
    is_dirty: bool
    kicad_version: str | None
    enabled_layers: tuple[str, ...]
    layer_display_names: Mapping[str, str]
    socket_path: str | None

    def to_pcb(self) -> KiCadPcb:
        """Parse the live snapshot into a ``KiCadPcb`` with ``source_path`` populated."""
        pcb = KiCadPcb.from_string(self.source_text)
        pcb.source_path = self.board_path
        return pcb

    def assert_unchanged(self) -> None:
        """Abort cleanly if the open board or on-disk file changed since capture."""
        if self.board.get_as_string() != self.source_text:
            raise LiveIpcError(
                "The open KiCad board changed while running. Retry against the updated board."
            )
        if (
            self.disk_bytes is not None
            and self.board_path.is_file()
            and self.board_path.read_bytes() != self.disk_bytes
        ):
            raise LiveIpcError(
                "The on-disk .kicad_pcb changed while running. Retry against the updated board."
            )

    def to_info_dict(self, *, matching_kicad_cli: str | None = None) -> dict[str, object]:
        return {
            "board": str(self.board_path),
            "project": str(self.project_path) if self.project_path is not None else None,
            "snapshot_sha256": self.snapshot_sha256,
            "is_dirty": self.is_dirty,
            "kicad_version": self.kicad_version,
            "socket": self.socket_path or default_ipc_socket_hint(),
            "matching_kicad_cli": matching_kicad_cli,
            "enabled_layers": list(self.enabled_layers),
            "layer_display_names": dict(self.layer_display_names),
        }


def open_live_board(
    session: Any,
    *,
    expected_target: Path | None = None,
    socket_path: str | None = None,
) -> LiveBoardSnapshot:
    """Capture a validated ``LiveBoardSnapshot`` from an open KiCad IPC session.

    When ``expected_target`` is ``None``, automatically targets whichever PCB is
    currently open in KiCad. When provided (a ``.kicad_pcb`` or ``.kicad_pro``),
    verifies the open board matches before proceeding.
    """
    board = session.get_board()
    board_path = live_board_path(board)
    if expected_target is not None:
        resolved_target = expected_target.resolve()
        if resolved_target.suffix.lower() == ".kicad_pro":
            if board_path.parent != resolved_target.parent:
                raise ValueError(
                    f"The open PCB ({board_path}) does not belong to project {resolved_target}"
                )
        elif board_path != resolved_target:
            raise ValueError(f"The open PCB ({board_path}) does not match {resolved_target}")

    source_text = str(board.get_as_string())
    disk_bytes: bytes | None = None
    is_dirty = False
    if board_path.is_file():
        disk_bytes = board_path.read_bytes()
        try:
            disk_text = disk_bytes.decode("utf-8")
            is_dirty = disk_text.replace("\r\n", "\n") != source_text.replace("\r\n", "\n")
        except UnicodeDecodeError:
            is_dirty = True
    else:
        is_dirty = True

    project_candidate = board_path.with_suffix(".kicad_pro")
    project_path = project_candidate if project_candidate.is_file() else None

    pcb_for_layers = KiCadPcb.from_string(source_text)
    enabled_layers = tuple(layer.canonical_name for layer in pcb_for_layers.layers)
    layer_display_names = {
        layer.canonical_name: layer.user_name
        for layer in pcb_for_layers.layers
        if layer.user_name
    }

    return LiveBoardSnapshot(
        board=board,
        board_path=board_path,
        project_path=project_path,
        source_text=source_text,
        snapshot_sha256=sha256_text(source_text),
        disk_bytes=disk_bytes,
        is_dirty=is_dirty,
        kicad_version=_session_kicad_version(session),
        enabled_layers=enabled_layers,
        layer_display_names=layer_display_names,
        socket_path=socket_path,
    )


def atomic_replace(path: Path, payload: bytes) -> None:
    """Atomically replace ``path`` with ``payload``, preserving mode + fsync + Windows retry."""
    existing_mode: int | None = None
    try:
        existing_mode = stat.S_IMODE(path.stat().st_mode)
    except OSError:
        existing_mode = None
    with NamedTemporaryFile(dir=path.parent, prefix=f".{path.stem}-live-", delete=False) as file:
        staging = Path(file.name)
        file.write(payload)
        file.flush()
        os.fsync(file.fileno())
    try:
        if existing_mode is not None:
            with contextlib.suppress(OSError):
                os.chmod(staging, existing_mode)
        for attempt in range(5):
            try:
                staging.replace(path)
                break
            except PermissionError:
                if attempt == 4:
                    raise
                time.sleep(0.05 * (attempt + 1))
    finally:
        staging.unlink(missing_ok=True)


def create_bounded_backup_dir(
    board_path: Path,
    *,
    tag: str = "live",
    max_retained: int = MAX_LIVE_BACKUPS,
) -> Path:
    """Create a timestamped backup directory under ``<board_dir>/.kcr-backups`` and prune old ones."""
    stamp = datetime.now(UTC).strftime("%Y%m%dT%H%M%S-%fZ")
    try:
        root = board_path.parent / _BACKUP_DIR_NAME
        root.mkdir(parents=True, exist_ok=True)
        # Ensure .gitignore inside .kcr-backups so backups never pollute git status
        gitignore = root / ".gitignore"
        if not gitignore.exists():
            with contextlib.suppress(OSError):
                gitignore.write_text("*\n", encoding="utf-8")
        backup_dir = root / f"{board_path.stem}__{tag}__{stamp}"
        backup_dir.mkdir(parents=True, exist_ok=True)
        # Prune oldest backup dirs for this stem beyond max_retained
        prefix = f"{board_path.stem}__{tag}__"
        existing = sorted(
            (p for p in root.iterdir() if p.is_dir() and p.name.startswith(prefix)),
            key=lambda p: p.name,
        )
        excess = len(existing) - max(1, max_retained)
        for stale in existing[: max(0, excess)]:
            shutil.rmtree(stale, ignore_errors=True)
        return backup_dir
    except OSError:
        return Path(mkdtemp(prefix=f"kcr-{tag}-backup-"))


def _copy_sibling_project_context(board_path: Path, scratch_dir: Path) -> None:
    """Copy sibling project/DRC/table files into a scratch verification folder."""
    for suffix in _SIBLING_PROJECT_FILES:
        src = board_path.with_suffix(suffix)
        if src.is_file():
            shutil.copy2(src, scratch_dir / src.name)
    for table_name in ("fp-lib-table", "sym-lib-table"):
        table = board_path.parent / table_name
        if table.is_file():
            shutil.copy2(table, scratch_dir / table_name)


@dataclass(frozen=True)
class ReloadResult:
    """Outcome of a verified ``SafeReloadTransaction``."""

    board_path: Path
    backup_path: Path
    pre_save_backup_path: Path
    reloaded_text: str
    kicad_cli_used: str | None


def _retry_while_kicad_busy(
    fn: Callable[[], Any],
    *,
    max_wait_s: float = 15.0,
    initial_delay_s: float = 0.1,
) -> Any:
    """Retry a KiCad IPC call while KiCad transiently reports it is busy reloading/saving."""
    deadline = time.monotonic() + max_wait_s
    delay = initial_delay_s
    while True:
        try:
            return fn()
        except Exception as exc:
            msg = str(exc).lower()
            if "busy" not in msg or time.monotonic() >= deadline:
                raise
            time.sleep(delay)
            delay = min(0.5, delay * 1.4)


class SafeReloadTransaction:
    """Verify a modified ``.kicad_pcb`` in headless KiCad, back up, replace, and ``RevertDocument``."""

    def __init__(
        self,
        snapshot: LiveBoardSnapshot,
        *,
        tag: str = "reload",
        kicad_cli: str | None = None,
        timeout_ms: int | None = None,
    ) -> None:
        self.snapshot = snapshot
        self.tag = tag
        self.timeout_ms = resolve_ipc_timeout_ms(timeout_ms)
        self.kicad_cli = resolve_matching_kicad_cli(
            kicad_cli, gui_version=snapshot.kicad_version
        )

    def execute(
        self,
        revised_text: str,
        *,
        verify_loaded: Callable[[str], None] | None = None,
    ) -> ReloadResult:
        """Verify ``revised_text`` in headless KiCad, back up, replace on disk, and reload."""
        KiCadCls, _ = require_kipy()
        board = self.snapshot.board
        path = self.snapshot.board_path
        saved_disk = path.read_bytes() if path.is_file() else b""

        with TemporaryDirectory(prefix=f"kcr-{self.tag}-verify-") as temp:
            scratch_dir = Path(temp)
            scratch = scratch_dir / path.name
            scratch.write_text(revised_text, encoding="utf-8", newline="\n")
            _copy_sibling_project_context(path, scratch_dir)
            if _supports_headless_kipy(KiCadCls):
                with KiCadCls(
                    headless=True,
                    kicad_cli_path=self.kicad_cli,
                    file_path=str(scratch),
                    timeout_ms=self.timeout_ms,
                ) as headless_session:
                    copy = headless_session.get_board()
                    native = str(copy.get_as_string())
                    if verify_loaded is not None:
                        verify_loaded(native)
                    copy.save()
                payload = scratch.read_bytes()
                payload_text = payload.decode("utf-8")
                if verify_loaded is not None:
                    verify_loaded(payload_text)
            else:
                if verify_loaded is not None:
                    verify_loaded(revised_text)
                _verify_scratch_with_kicad_cli(self.kicad_cli, scratch, scratch_dir)
                payload = scratch.read_bytes()

        self.snapshot.assert_unchanged()

        backup_dir = create_bounded_backup_dir(path, tag=self.tag)
        pre_save_backup = backup_dir / f"pre-save__{path.name}"
        pre_reload_backup = backup_dir / f"pre-reload__{path.name}"
        if saved_disk:
            pre_save_backup.write_bytes(saved_disk)

        _retry_while_kicad_busy(board.save)
        if str(_retry_while_kicad_busy(board.get_as_string)) != self.snapshot.source_text:
            raise LiveIpcError(
                f"The board changed while saving. Pre-save backup preserved at: {pre_save_backup}"
            )
        baseline = path.read_bytes()
        pre_reload_backup.write_bytes(baseline)
        if (
            path.read_bytes() != baseline
            or str(_retry_while_kicad_busy(board.get_as_string)) != self.snapshot.source_text
        ):
            raise LiveIpcError(
                f"The board changed before reload. Backups preserved in: {backup_dir}"
            )

        atomic_replace(path, payload)
        try:
            _retry_while_kicad_busy(board.revert)
            loaded = str(_retry_while_kicad_busy(board.get_as_string))
            if verify_loaded is not None:
                verify_loaded(loaded)
        except Exception as exc:
            rollback_note = ""
            try:
                if path.read_bytes() == payload:
                    atomic_replace(path, baseline)
                    _retry_while_kicad_busy(board.revert)
            except Exception as rollback_exc:
                rollback_note = f" (rollback also failed: {rollback_exc})"
            raise LiveIpcError(
                f"{exc}{rollback_note}. Backups preserved in: {backup_dir}"
            ) from exc

        return ReloadResult(
            board_path=path,
            backup_path=pre_reload_backup,
            pre_save_backup_path=pre_save_backup,
            reloaded_text=loaded,
            kicad_cli_used=self.kicad_cli,
        )


def _supports_headless_kipy(kicad_cls: Any) -> bool:
    """Return True if ``kicad_cls`` accepts ``headless=True`` (kicad-python >= 0.10)."""
    try:
        params = inspect.signature(kicad_cls).parameters
    except (TypeError, ValueError):
        return False
    return "headless" in params or any(
        p.kind == inspect.Parameter.VAR_KEYWORD for p in params.values()
    )


def _verify_scratch_with_kicad_cli(
    kicad_cli: str | None, scratch_pcb: Path, scratch_dir: Path
) -> None:
    """Verify KiCad's native C++ loader parses ``scratch_pcb`` cleanly via ``kicad-cli``."""
    if not kicad_cli:
        return
    probe_out = scratch_dir / "verify.pos"
    completed = subprocess.run(
        [kicad_cli, "pcb", "export", "pos", "--output", str(probe_out), str(scratch_pcb)],
        capture_output=True,
        check=False,
        text=True,
        timeout=30,
    )
    if completed.returncode != 0:
        detail = (completed.stderr or completed.stdout or "").strip()
        raise LiveIpcError(
            f"Scratch board failed kicad-cli verification (exit {completed.returncode}): {detail}"
        )


@contextmanager
def live_pcb_read_context(
    args: argparse.Namespace,
    *,
    client_name: str,
    prefer_project: bool = False,
) -> Iterator[LiveBoardSnapshot | None]:
    """Optionally attach a read-only live KiCad PCB snapshot to ``args``.

    When ``--live`` is not set, validates that IPC-only flags were not passed
    and yields ``None`` with zero overhead. When ``--live`` is set, connects to
    KiCad, captures ``LiveBoardSnapshot``, sets ``args.file`` to the live board
    (or its sibling ``.kicad_pro`` when ``prefer_project=True``), and scopes a
    thread-local/path-scoped override on ``KiCadPcb.from_file`` for that exact
    board path so unsaved editor edits flow through every read pipeline cleanly.
    """
    is_live = bool(getattr(args, "live", False))
    socket_path = getattr(args, "ipc_socket", None)
    timeout_ms = getattr(args, "ipc_timeout", None)
    if not is_live:
        if socket_path or timeout_ms is not None:
            raise ValueError("--ipc-socket and --ipc-timeout require --live")
        yield None
        return

    raw_file = getattr(args, "file", None)
    expected_target = Path(str(raw_file)).resolve() if raw_file else None
    with connect_live_kicad(
        socket_path=socket_path,
        timeout_ms=timeout_ms,
        client_name=client_name,
    ) as session:
        snapshot = open_live_board(
            session,
            expected_target=expected_target,
            socket_path=socket_path,
        )

    orig_file = getattr(args, "file", None)
    orig_from_file = KiCadPcb.from_file
    target_resolved = snapshot.board_path.resolve()

    def _patched_from_file(cls: type[KiCadPcb], filepath: str | Path) -> KiCadPcb:
        try:
            if Path(filepath).resolve() == target_resolved:
                return snapshot.to_pcb()
        except OSError:
            pass
        return orig_from_file(filepath)

    try:
        resolved_input = (
            snapshot.project_path
            if (prefer_project and snapshot.project_path is not None)
            else snapshot.board_path
        )
        args.file = str(resolved_input)
        KiCadPcb.from_file = classmethod(_patched_from_file)  # type: ignore[assignment]
        yield snapshot
    finally:
        KiCadPcb.from_file = orig_from_file  # type: ignore[assignment]
        args.file = orig_file


def live_json_envelope(
    schema: str,
    *,
    status: str = "ok",
    payload: Mapping[str, Any] | None = None,
    error: str | None = None,
) -> dict[str, Any]:
    """Build a uniform versioned JSON envelope for ``--live --json`` commands."""
    out: dict[str, Any] = {"schema": schema, "status": status}
    if payload:
        out.update(payload)
    if error is not None:
        out["error"] = error
    return out


__all__ = [
    "DEFAULT_IPC_TIMEOUT_MS",
    "MAX_LIVE_BACKUPS",
    "LiveBoardSnapshot",
    "LiveIpcError",
    "ReloadResult",
    "SafeReloadTransaction",
    "add_live_arguments",
    "atomic_replace",
    "check_kicad_lock_files",
    "connect_live_kicad",
    "create_bounded_backup_dir",
    "default_ipc_socket_hint",
    "live_board_path",
    "live_json_envelope",
    "live_pcb_read_context",
    "open_live_board",
    "require_kipy",
    "resolve_ipc_timeout_ms",
    "resolve_matching_kicad_cli",
    "sha256_text",
]

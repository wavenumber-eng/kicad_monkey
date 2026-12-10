from __future__ import annotations

import json
import os
import shlex
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request
import webbrowser
from pathlib import Path
from urllib.parse import urlparse

DAEMON_STATE_ENV = "KICAD_CRUNCHER_DAEMON_STATE"
DAEMON_COMMAND_ENV = "KICAD_CRUNCHER_DAEMON_COMMAND"
DAEMON_URL_ENV = "KICAD_CRUNCHER_DAEMON_URL"
OPEN_TAB_ENV = "KICAD_CRUNCHER_OPEN_BROWSER_TAB"
WINDOW_SIZE_ENV = "KICAD_CRUNCHER_WINDOW_SIZE"
DEFAULT_DAEMON_URL = "http://127.0.0.1:8765"
DAEMON_START_TIMEOUT_SECONDS = 10.0
DEFAULT_WINDOW_SIZE = "480,880"


def main() -> int:
    daemon_url = _resolve_daemon_url()
    _append_launch_log(
        f"invoke url={daemon_url} sock={os.environ.get('KICAD_API_SOCKET', '')!r}"
    )
    if not _ensure_daemon_running(daemon_url):
        _append_launch_log(f"daemon_start_failed url={daemon_url}")
        return 1

    registered = _register_kicad_session(daemon_url)
    opened = _open_panel_window(daemon_url)
    _append_launch_log(
        f"done url={daemon_url} registered={registered} opened={opened}"
    )
    print(f"Opened KiCad Monkey Control Panel: {daemon_url}")
    return 0


def _register_kicad_session(daemon_url: str) -> bool:
    """Best-effort handoff of KiCad's injected IPC socket/token to the local daemon."""
    socket_path = os.environ.get("KICAD_API_SOCKET", "").strip()
    token = os.environ.get("KICAD_API_TOKEN", "").strip()
    if not socket_path and not token:
        return False

    payload = json.dumps(
        {
            "socket_path": socket_path or None,
            "kicad_token": token or None,
            "source": "kicad-ipc-plugin",
        }
    ).encode("utf-8")
    req = urllib.request.Request(
        f"{daemon_url.rstrip('/')}/api/v1/kicad/session",
        data=payload,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=2.0) as response:
            return response.status == 200
    except (OSError, urllib.error.URLError):
        return False


def _open_panel_window(daemon_url: str) -> bool:
    """Open the floating panel: Chromium --app -> Firefox --new-window -> default browser."""
    if os.environ.get(OPEN_TAB_ENV, "").strip() not in {"1", "true", "yes"}:
        if _launch_app_window(daemon_url):
            return True
        if _launch_firefox_window(daemon_url):
            return True
    return bool(webbrowser.open(daemon_url))


def _launch_app_window(daemon_url: str) -> bool:
    """Launch Edge/Chrome/Brave/Chromium/Vivaldi in chromeless --app window mode."""
    browser = _find_chromium_browser()
    if browser is None:
        return False
    window_size = os.environ.get(WINDOW_SIZE_ENV, "").strip() or DEFAULT_WINDOW_SIZE
    profile_dir = _daemon_state_path().with_name("panel-profile")
    command = [
        str(browser),
        f"--user-data-dir={profile_dir}",
        f"--app={daemon_url}",
        f"--window-size={window_size}",
        "--new-window",
    ]
    try:
        _start_detached_process(command, hidden=False)
        return True
    except OSError:
        return False


def _launch_firefox_window(daemon_url: str) -> bool:
    """Fallback for Firefox-only systems: open a dedicated standalone window."""
    firefox = _find_firefox_browser()
    if firefox is None:
        return False
    command = [str(firefox), "--new-window", daemon_url]
    try:
        _start_detached_process(command, hidden=False)
        return True
    except OSError:
        return False


def _find_chromium_browser() -> Path | None:
    if os.name == "nt":
        candidates: list[Path] = []
        for env_name in ("PROGRAMFILES(X86)", "PROGRAMFILES", "LOCALAPPDATA"):
            root = os.environ.get(env_name, "").strip()
            if not root:
                continue
            base = Path(root)
            candidates.extend(
                [
                    base / "Microsoft" / "Edge" / "Application" / "msedge.exe",
                    base / "Google" / "Chrome" / "Application" / "chrome.exe",
                    base / "BraveSoftware" / "Brave-Browser" / "Application" / "brave.exe",
                    base / "Vivaldi" / "Application" / "vivaldi.exe",
                ]
            )
        for cand in candidates:
            if cand.is_file():
                return cand
        for name in ("msedge.exe", "chrome.exe", "brave.exe", "vivaldi.exe"):
            found = shutil.which(name)
            if found:
                return Path(found)
        return None

    if sys.platform == "darwin":
        app_relatives = (
            "Google Chrome.app/Contents/MacOS/Google Chrome",
            "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "Brave Browser.app/Contents/MacOS/Brave Browser",
            "Chromium.app/Contents/MacOS/Chromium",
            "Vivaldi.app/Contents/MacOS/Vivaldi",
        )
        for root in (Path("/Applications"), Path.home() / "Applications"):
            for rel in app_relatives:
                app = root / rel
                if app.is_file():
                    return app
        return None

    linux_browsers = (
        "google-chrome-stable",
        "google-chrome",
        "chromium",
        "chromium-browser",
        "microsoft-edge",
        "microsoft-edge-stable",
        "brave-browser",
        "vivaldi",
        "vivaldi-stable",
    )
    for name in linux_browsers:
        found = shutil.which(name)
        if found:
            return Path(found)
    for fallback in (
        Path("/snap/bin/chromium"),
        Path("/var/lib/flatpak/exports/bin/com.google.Chrome"),
        Path("/var/lib/flatpak/exports/bin/org.chromium.Chromium"),
        Path("/var/lib/flatpak/exports/bin/com.microsoft.Edge"),
        Path("/var/lib/flatpak/exports/bin/com.brave.Browser"),
    ):
        if fallback.is_file():
            return fallback
    return None


def _find_firefox_browser() -> Path | None:
    if os.name == "nt":
        for env_name in ("PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"):
            root = os.environ.get(env_name, "").strip()
            if not root:
                continue
            cand = Path(root) / "Mozilla Firefox" / "firefox.exe"
            if cand.is_file():
                return cand
        found = shutil.which("firefox.exe")
        return Path(found) if found else None

    if sys.platform == "darwin":
        for root in (Path("/Applications"), Path.home() / "Applications"):
            cand = root / "Firefox.app" / "Contents" / "MacOS" / "firefox"
            if cand.is_file():
                return cand
        return None

    for name in ("firefox", "firefox-esr"):
        found = shutil.which(name)
        if found:
            return Path(found)
    return None


def _ensure_daemon_running(daemon_url: str) -> bool:
    if _daemon_is_healthy(daemon_url):
        return True

    started, message = _start_daemon_for_url(daemon_url)
    if not started:
        print("KiCad Cruncher daemon is not reachable and could not be started.", file=sys.stderr)
        print(f"Daemon URL: {daemon_url}", file=sys.stderr)
        print(message, file=sys.stderr)
        return False

    deadline = time.monotonic() + DAEMON_START_TIMEOUT_SECONDS
    while time.monotonic() < deadline:
        if _daemon_is_healthy(daemon_url, timeout=1):
            return True
        time.sleep(0.25)

    print("KiCad Cruncher daemon was started but did not become healthy.", file=sys.stderr)
    print(f"Daemon URL: {daemon_url}", file=sys.stderr)
    return False


def _daemon_is_healthy(daemon_url: str, *, timeout: float = 2.0) -> bool:
    health_url = f"{daemon_url.rstrip('/')}/health"
    try:
        with urllib.request.urlopen(health_url, timeout=timeout) as response:
            return response.status == 200
    except (OSError, urllib.error.URLError):
        return False


def _start_daemon_for_url(daemon_url: str) -> tuple[bool, str]:
    parsed = urlparse(daemon_url)
    host = parsed.hostname or ""
    if not _is_loopback_http_url(daemon_url):
        return False, "Refusing to auto-start a daemon for a non-loopback URL."

    port = parsed.port or (80 if parsed.scheme == "http" else 8765)
    errors: list[str] = []
    for command in _daemon_command_candidates():
        full_command = [*command, "--host", host, "--port", str(port)]
        try:
            _start_detached_process(full_command)
            return True, f"Started daemon with: {' '.join(full_command)}"
        except OSError as exc:
            errors.append(f"{' '.join(full_command)}: {exc}")
    return False, "No daemon command could be started. " + " | ".join(errors)


def _daemon_command_candidates() -> list[list[str]]:
    explicit = os.environ.get(DAEMON_COMMAND_ENV, "").strip()
    if explicit:
        return [_split_command(explicit)]

    candidates: list[list[str]] = []
    for name in ("kicad-cruncher", "kcr"):
        resolved = shutil.which(name)
        candidates.append([resolved or name, "daemon"])
    for path in _common_user_tool_paths():
        if path.exists():
            candidates.append([str(path), "daemon"])
    return _unique_commands(candidates)


def _split_command(command_text: str) -> list[str]:
    return shlex.split(command_text, posix=os.name != "nt")


def _common_user_tool_paths() -> tuple[Path, ...]:
    suffix = ".exe" if os.name == "nt" else ""
    roots = [Path.home() / ".local" / "bin"]
    names = (f"kicad-cruncher{suffix}", f"kcr{suffix}")
    return tuple(root / name for root in roots for name in names)


def _unique_commands(commands: list[list[str]]) -> list[list[str]]:
    unique: list[list[str]] = []
    seen: set[tuple[str, ...]] = set()
    for command in commands:
        key = tuple(command)
        if key in seen:
            continue
        seen.add(key)
        unique.append(command)
    return unique


def _start_detached_process(command: list[str], *, hidden: bool = True) -> None:
    creationflags = 0
    startupinfo = None
    if os.name == "nt":
        creationflags = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0) | getattr(
            subprocess, "DETACHED_PROCESS", 0
        )
        startupinfo = subprocess.STARTUPINFO()
        startupinfo.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        if hidden:
            creationflags |= getattr(subprocess, "CREATE_NO_WINDOW", 0)
            startupinfo.wShowWindow = 0  # SW_HIDE
        else:
            startupinfo.wShowWindow = 1  # SW_SHOWNORMAL
    subprocess.Popen(
        command,
        cwd=str(Path.home()),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        close_fds=True,
        creationflags=creationflags,
        startupinfo=startupinfo,
    )


def _append_launch_log(message: str) -> None:
    """Append a single diagnostic line to the local plugin launch log (best-effort)."""
    try:
        log_path = _daemon_state_path().with_name("plugin-launch.log")
        log_path.parent.mkdir(parents=True, exist_ok=True)
        stamp = time.strftime("%Y-%m-%dT%H:%M:%S")
        line = f"{stamp} pid={os.getpid()} {message}\n"
        existing = log_path.read_text(encoding="utf-8").splitlines() if log_path.is_file() else []
        trimmed = [*existing[-49:], line.rstrip("\n")]
        log_path.write_text("\n".join(trimmed) + "\n", encoding="utf-8")
    except OSError:
        return


def _load_json_object(path: Path) -> dict[str, object] | None:
    try:
        payload = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return None
    return payload if isinstance(payload, dict) else None


def _resolve_daemon_url() -> str:
    env_url = os.environ.get(DAEMON_URL_ENV, "").strip()
    if env_url:
        return env_url.rstrip("/")
    state_url = _read_daemon_state_url()
    return (state_url or DEFAULT_DAEMON_URL).rstrip("/")


def _read_daemon_state_url() -> str | None:
    payload = _load_json_object(_daemon_state_path())
    if payload is None:
        return None
    url = str(payload.get("url") or "").strip()
    return url if _is_loopback_http_url(url) else None


def _daemon_state_path() -> Path:
    override = os.environ.get(DAEMON_STATE_ENV)
    if override:
        return Path(override).expanduser()

    if os.name == "nt":
        root = Path(os.environ.get("LOCALAPPDATA") or Path.home() / "AppData" / "Local")
    elif sys.platform == "darwin":
        root = Path.home() / "Library" / "Application Support"
    else:
        root = Path(os.environ.get("XDG_STATE_HOME") or Path.home() / ".local" / "state")
    return root / "kicad-cruncher" / "daemon.json"


def _is_loopback_http_url(url: str) -> bool:
    parsed = urlparse(url)
    return parsed.scheme == "http" and parsed.hostname in {"127.0.0.1", "localhost", "::1"}


if __name__ == "__main__":
    raise SystemExit(main())

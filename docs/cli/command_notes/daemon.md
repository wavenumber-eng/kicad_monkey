## How It Works

`kcr daemon` runs the local FastAPI / Uvicorn server that powers the **KiCad Monkey Control Panel** UI and streams live ANSI job output to the floating panel over Server-Sent Events (SSE).

- **Auto-started by the plugin**: Normally you do not need to launch `kcr daemon` manually — clicking the monkey toolbar icon in KiCad checks `/health`, starts `kcr daemon` detached in the background if needed, registers KiCad's injected `KICAD_API_SOCKET` / `KICAD_API_TOKEN`, and opens the Control Panel window.
- **Loopback-only security by default**: Binds to `127.0.0.1:8765` and refuses non-loopback hosts unless `--allow-remote-host` is explicitly passed.
- **State file**: Writes the active URL and PID metadata to `daemon.json` in your OS user-state directory (`%LOCALAPPDATA%\kicad-cruncher\` on Windows, `~/Library/Application Support/kicad-cruncher/` on macOS, `${XDG_STATE_HOME:-~/.local/state}/kicad-cruncher/` on Linux).
- **`--health`**: Prints the daemon health & version JSON payload (`schema`, `ok`, `service`, `version`, and `controlled_dependencies`) and exits without binding a socket.

See the full [KiCad IPC Plugin & Control Panel Guide](../../plugin.md) for the complete HTTP/SSE API table, environment variables, and troubleshooting.

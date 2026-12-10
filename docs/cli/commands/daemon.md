# `kcr daemon`

Run the local loopback HTTP/SSE Control Panel daemon for the KiCad IPC plugin.

| Command | Aliases | Category | Runtime | Config | Guide |
| --- | --- | --- | --- | --- | --- |
| `kcr daemon` | — | KiCad Environment, Plugin & Utilities | Python `kcr` | None (CLI flags only) | [KiCad IPC Plugin & Control Panel](../../plugin.md) |

## Usage

```sh
kcr daemon [-h] [--host HOST] [--port PORT] [--reload]
    [--allow-remote-host] [--health]
```

## Options

| Flag | Description |
| --- | --- |
| `--host` `HOST` | Host address to bind (default: 127.0.0.1; loopback required unless --allow-remote-host) |
| `--port` `PORT` | TCP port to listen on (default: 8765) |
| `--reload` | Enable Uvicorn auto-reload for local plugin UI/API development |
| `--allow-remote-host` | Allow binding the daemon to a non-loopback host |
| `--health` | Print the daemon health payload and exit without starting a server |

## How It Works

`kcr daemon` runs the local FastAPI / Uvicorn server that powers the **KiCad Monkey Control Panel** UI and streams live ANSI job output to the floating panel over Server-Sent Events (SSE).

- **Auto-started by the plugin**: Normally you do not need to launch `kcr daemon` manually — clicking the monkey toolbar icon in KiCad checks `/health`, starts `kcr daemon` detached in the background if needed, registers KiCad's injected `KICAD_API_SOCKET` / `KICAD_API_TOKEN`, and opens the Control Panel window.
- **Loopback-only security by default**: Binds to `127.0.0.1:8765` and refuses non-loopback hosts unless `--allow-remote-host` is explicitly passed.
- **State file**: Writes the active URL and PID metadata to `daemon.json` in your OS user-state directory (`%LOCALAPPDATA%\kicad-cruncher\` on Windows, `~/Library/Application Support/kicad-cruncher/` on macOS, `${XDG_STATE_HOME:-~/.local/state}/kicad-cruncher/` on Linux).
- **`--health`**: Prints the daemon health & version JSON payload (`schema`, `ok`, `service`, `version`, and `controlled_dependencies`) and exits without binding a socket.

See the full [KiCad IPC Plugin & Control Panel Guide](../../plugin.md) for the complete HTTP/SSE API table, environment variables, and troubleshooting.

## Quick Examples

```sh
# Start the local loopback Control Panel daemon (http://127.0.0.1:8765)
kcr daemon
```

```sh
# Print the daemon health & version JSON without starting a server
kcr daemon --health
```

```sh
# Bind on a custom local port
kcr daemon --host 127.0.0.1 --port 8766
```

## Related

- [KiCad IPC Plugin & Control Panel](../../plugin.md)
- [kcr plugin](plugin.md)
- [kcr vdoc](vdoc.md)
- [kcr pcb](pcb.md)

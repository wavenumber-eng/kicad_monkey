# `kcr daemon`

usage: kcr daemon [-h] [--host HOST] [--port PORT] [--reload] [--allow-remote-host] [--health]

**Runtime:** Python `kcr`

> [!NOTE] Experimental local KiCad IPC daemon workflow; core headless CLI commands do not require running the daemon.

## Usage

```sh
kcr daemon [-h] [--host HOST] [--port PORT] [--reload]
                             [--allow-remote-host] [--health]
```

## Options

| Flag | Description |
| --- | --- |
| `--host` `HOST` |  |
| `--port` `PORT` |  |
| `--reload` |  |
| `--allow-remote-host` | Allow binding the daemon to a non-loopback host |
| `--health` | Print the daemon health payload and exit without starting a server |

## Examples

```sh
# Check local KiCad IPC daemon health
kcr daemon --health
```

## Related

- [kcr plugin](plugin.md)

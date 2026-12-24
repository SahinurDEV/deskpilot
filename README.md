# DeskPilot

A local MCP server that will let AI clients (Claude Desktop, Claude Code, Codex,
Cursor) see and operate a Windows PC. The client you already use does the
thinking; DeskPilot needs no API key and calls no cloud service.

**Status: phase 1 of 6.** The background process, its private pipe, the MCP
handshake and `doctor` work. It **cannot see the screen or control input yet**.

## Try it

```powershell
cargo build --release
.\target\release\deskpilot.exe doctor
.\target\release\deskpilot.exe stop            # end every AI session
.\target\release\deskpilot.exe stop --daemon   # and exit the background process
```

Register with Claude Code:

```powershell
claude mcp add --scope user deskpilot -- "<full path>\deskpilot.exe" mcp
```

The only tool so far is `session` (`status` or `stop`).

A running daemon locks `deskpilot.exe`. Run `stop --daemon` before rebuilding.

## How it fits together

```
AI client --stdio--> deskpilot mcp --named pipe--> deskpilot daemon
```

| Crate | Responsibility |
|---|---|
| `core` | Types, OS traits, settings, pipe protocol, product name |
| `platform-windows` | Windows code; the only crate with `unsafe` |
| `engine` | Platform-independent behaviour; for now, who may control input |
| `daemon` | Resident process, and the client that reaches or starts it |
| `mcp` | MCP server on stdio |
| `cli` | The `deskpilot` executable |

## Safety so far

- The pipe accepts only the current Windows user, refuses network clients and
  sandboxed low-integrity processes. Clients check that the pipe is owned by the
  same user. There are no network ports and no telemetry.
- One session can hold input control. Others get `busy`. Control ends when the
  client disconnects or crashes.
- `deskpilot stop` is final for connected sessions, and an AI session cannot
  restart a daemon you shut down. Reconnect the server in the AI client to begin
  a new session.
- This is not a sandbox. An AI client that can also run shell commands has your
  user rights regardless of DeskPilot.

## Settings

`%APPDATA%\DeskPilot\config.toml`, optional. Unknown keys are errors.

```toml
[daemon]
idle_exit_secs = 600   # exit after this long without connections; 0 = never

[log]
level = "info"         # error, warn, info, debug
```

Logs are in `%LOCALAPPDATA%\DeskPilot\logs`, kept for seven days.

## Development

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

To rename the product, change `crates/core/src/product.rs` and the `[[bin]]`
name in `crates/cli/Cargo.toml` (and the matching `CARGO_BIN_EXE_` in its tests).

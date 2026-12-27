# Connect DeskPilot to your AI client

DeskPilot is an MCP server. Your AI client starts `deskpilot mcp` itself and
talks to it; you only have to tell the client where the program is. One
command does that for each supported client.

## 1. Install

You need Windows 10 version 2004 or later, or Windows 11 (64-bit).

**From a release (no developer tools needed):** download
`deskpilot-windows-x64.zip` from the [Releases](../../../releases/latest)
page, extract it, open a terminal in the extracted folder and run

```powershell
powershell -ExecutionPolicy Bypass -File install.ps1
```

**From source:** install [Rust](https://rustup.rs), then

```powershell
cargo build --release
powershell -ExecutionPolicy Bypass -File scripts\install.ps1
```

Either way the script copies `deskpilot.exe` to
`%LOCALAPPDATA%\Programs\DeskPilot`, adds that folder to your PATH and runs
`deskpilot doctor`. Open a new terminal afterwards so that `deskpilot` is
found.

Check that everything works on your PC:

```
deskpilot doctor
```

Every line should say `ok` (or `note`). A `FAIL` line comes with its fix.

## 2. Connect

```
deskpilot connect
```

connects every AI app found on this PC. `deskpilot connect --list` shows
which were found. The tray menu has the same under **Connect an AI app**: a
click on an app connects it, and a tick marks a connected one.

To connect one app only, name it:

```
deskpilot connect claude-code
deskpilot connect claude-desktop
deskpilot connect cursor
deskpilot connect codex
deskpilot connect gemini
deskpilot connect vscode
```

What `connect` does:

1. makes a backup of the client's settings file next to it
   (`<file>.deskpilot-backup-<time>`),
2. adds one entry named `deskpilot` and leaves everything else as it was,
3. shows you the change.

Add `--print` to see the change without writing anything:

```
deskpilot connect cursor --print
```

**Restart the client afterwards.** It reads its MCP servers only at start.

| Client | Settings file |
| --- | --- |
| Claude Code | `%USERPROFILE%\.claude.json` |
| Claude Desktop | `%APPDATA%\Claude\claude_desktop_config.json` (the Store version keeps it under `%LOCALAPPDATA%\Packages\...`; `connect` finds it) |
| Cursor | `%USERPROFILE%\.cursor\mcp.json` |
| Codex | `%USERPROFILE%\.codex\config.toml` |
| Gemini CLI | `%USERPROFILE%\.gemini\settings.json` |
| VS Code (Copilot) | `%USERPROFILE%\.copilot\mcp-config.json`, which VS Code and the Copilot CLI both read |

## 3. Connect by hand (any MCP client)

Any client that can start a local (stdio) MCP server works. Use the full
path of the installed program.

JSON clients (Claude Desktop, Claude Code, Cursor and most others):

```json
{
  "mcpServers": {
    "deskpilot": {
      "command": "C:\\Users\\<you>\\AppData\\Local\\Programs\\DeskPilot\\deskpilot.exe",
      "args": ["mcp"]
    }
  }
}
```

Codex (`config.toml`):

```toml
[mcp_servers.deskpilot]
command = 'C:\Users\<you>\AppData\Local\Programs\DeskPilot\deskpilot.exe'
args = ["mcp"]
```

Claude Code also has its own command:

```
claude mcp add deskpilot -- "%LOCALAPPDATA%\Programs\DeskPilot\deskpilot.exe" mcp
```

## 4. Check the connection

- Claude Code: `claude mcp list` shows `deskpilot ... Connected`; inside a
  session `/mcp` lists its six tools.
- Claude Desktop, Cursor: the tools list in the chat shows `deskpilot` with
  `observe`, `act`, `annotate`, `clipboard`, `next_instruction`, `session`.
- Then ask: *"Use deskpilot to tell me which windows are open."* A teal
  border appears around the screen while the AI looks.

## Remove

```powershell
powershell -ExecutionPolicy Bypass -File scripts\uninstall.ps1
```

This removes the program and the PATH entry. The `deskpilot` entry in a
client's settings stays; delete it there, or restore the backup that
`connect` made. Settings are in `%APPDATA%\DeskPilot`, logs in
`%LOCALAPPDATA%\DeskPilot`.

## Not supported

ChatGPT and other web-only clients need a public HTTPS address with sign-in.
DeskPilot opens no network port, so they cannot reach it.

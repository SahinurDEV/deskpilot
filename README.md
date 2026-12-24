# DeskPilot

DeskPilot lets an AI client you already use (Claude Code, Claude Desktop,
Codex, Cursor) operate this Windows PC through MCP: it reads the screen,
clicks, types and points things out, while you watch and can take over at any
moment. It is one small program written in Rust. It needs no API key and
never calls a cloud AI service itself.

Windows 10 version 2004 or later, or Windows 11, 64-bit.

## Documentation

| | |
| --- | --- |
| [Connect](docs/CONNECT.md) | Install, connect Claude Code, Claude Desktop, Cursor, Codex or any MCP client, check the connection, remove. |
| [Use](docs/USAGE.md) | What to ask, what you see, working at the same time, stopping, approval questions, settings, privacy, the tools. |
| [Troubleshooting](docs/TROUBLESHOOTING.md) | Messages you may meet and what to do. |

## Install and connect

```powershell
cargo build --release
powershell -ExecutionPolicy Bypass -File scripts\install.ps1 -Connect claude-code
```

The script copies `deskpilot.exe` to `%LOCALAPPDATA%\Programs\DeskPilot`,
adds that folder to your PATH and runs `deskpilot doctor`. `-Connect` may be
`claude-desktop`, `claude-code`, `codex` or `cursor`; you can also run it
later:

```
deskpilot connect cursor --print    show the change, write nothing
deskpilot connect cursor            back up the file, add our entry, keep the rest
```

Restart the client afterwards. Then just ask it, by typing or with the
client's own voice input: "open Notepad and write a shopping list".

## Commands

| Command | What it does |
| --- | --- |
| `deskpilot mcp` | The MCP server on stdin/stdout. Clients run this. |
| `deskpilot daemon` | The background process. Starts by itself when needed. |
| `deskpilot connect <client> [--print]` | Registers DeskPilot with a client. |
| `deskpilot doctor` | Checks Windows, capture, UI Automation, hooks, monitors, the daemon and clients, with a fix for each failure. |
| `deskpilot pause` | Makes the AI wait. Only the panel's Resume button lets it go on. |
| `deskpilot stop [--daemon]` | Ends every AI session; with `--daemon` also the background process. |
| `deskpilot bench` | Measures speed on this PC (it clicks in a small window of its own). |

## While the AI works

- A teal border surrounds the screen and the AI works with **a pointer of
  its own**: a plump dark arrow with a white rim. Your mouse stays yours, and you
  can keep working in another window.
- Plain clicks on buttons, links, menus and the like go through Windows'
  accessibility interface. They need no real mouse and reach a window even
  when yours covers it.
- Some steps need the real mouse or keyboard: clicks at a position, drags,
  scrolling, typing and shortcuts, as in drawing programs. For those the AI
  waits until your hands rest for a moment, brings its window forward, does
  the step and puts your mouse back. **If you touch the mouse or a key during
  such a step, the AI pauses at once** and lets go of whatever it held. Only
  your own click on **Resume** in the panel lets it continue; no tool lets
  the AI resume or approve anything.
- With `work_alongside = false` in the settings, any touch of the mouse or
  keyboard pauses the AI, whatever it is doing.
- **Press Esc twice**, or **Stop** in the panel or tray menu, to end the
  session.
- `Ctrl+Alt+D` shows or hides the panel. Text you type there reaches the AI
  as your instruction.
- Before risky steps (sending, deleting, paying, installing or running
  software, changing system settings, typing in terminals, closing unsaved
  work, entering passwords) DeskPilot shows its own question with exactly
  what will happen. Only a real click approves it; clicks made by software
  are rejected. No answer within 60 seconds means no. `ask_before` in the
  settings chooses which kinds are asked; a kind you leave out is done
  without asking, so leave out only what you are willing to let the AI do.
- DeskPilot's own windows are hidden from screenshots, password fields are
  never read, and password managers and banking apps are blocked by default.

The tray icon has Start (allow the AI again after a stop), Pause, Stop,
Settings and Quit.

## Tools the AI gets

`observe` (element list, image, or only what changed), `act` (a batch of
steps: click, double_click, right_click, hover, drag, scroll, type, keys,
set_value, focus_window, open_app, open_url, wait_for, assert), `annotate`
(circles, boxes, arrows and labels, without clicking), `clipboard`,
`next_instruction` and `session` (status or stop).

`act` returns the new screen state, stops at the first step that fails and
says which and why, and looks a target up again right before using it: if it
moved, the new place is used; if it is gone, nothing is clicked.

## Settings

Tray menu, Settings; or edit `%APPDATA%\DeskPilot\config.toml`. The
file lists every setting with its default, among them:

```toml
[motion]
cursor_ms = 220        # time the pointer glides to a target; 0 = jump
key_delay_ms = 18      # pause after each typed character; 0 = at once

[safety]
work_alongside = true  # false: any touch of mouse or keyboard pauses the AI
ask_before = ["delete", "send", "pay", "run", "system", "terminal", "unsaved", "credentials", "files", "unsure"]
mouse_deadband = 12    # pixels the mouse may move without taking over

[privacy]
blocked_apps = ["keepassxc", "1password"]
```

Logs are in `%LOCALAPPDATA%\DeskPilot\logs`. The action log records which
steps ran and what you approved, never typed text or screenshots.

## Limits you should know

- **This is not a perfect sandbox.** Risk is judged locally from the name
  and kind of the thing being clicked, the app and the step. Such rules can
  miss things: a button with a vague name, a harmful text typed into an
  ordinary field, a web page that hides what a link does. Watch what the AI
  does, and do not leave it alone with accounts that matter.
- Text on the screen is passed to the AI marked as untrusted, and the server
  tells the AI never to treat it as your command. A model can still be
  fooled by it.
- Typing and shortcuts always go to the window in front. While the AI types,
  do not type yourself: Windows has one keyboard focus, and the AI pauses
  when it notices your keys.
- Windows running as administrator, UAC prompts and the lock screen are out
  of reach on purpose. The AI is told `needs_user`.
- DeskPilot does not solve CAPTCHAs or evade anti-cheat.
- Element lists come from UI Automation. Apps that expose little (games,
  some custom-drawn apps) must be handled from the image, which is slower
  and less exact.
- After `deskpilot stop --daemon` a connected client must reconnect (restart
  it or its MCP server).
- Voice: `Ctrl+Alt+V` or the panel's Speak button starts Windows' voice
  typing and sends what you said to the AI when you pause. DeskPilot has no
  speech recognition of its own; quality and languages are those of Windows.

## Speed on the development PC

i5-12400, two 1920x1080 monitors, release build, other apps in use:

| Measure | p50 | p95 | Target | |
| --- | --- | --- | --- | --- |
| Frame to 1280x720 JPEG (DXGI) | 16.4 ms | 25.6 ms | < 30 | ok |
| Frame to 1280x720 JPEG (WGC) | 18.3 ms | 34.3 ms | < 30 | missed |
| Element list, 36 to 94 elements | 30 to 36 ms | 36 to 55 ms | < 100 | ok |
| Element list, Chrome, 285 elements | 103 ms | 156 ms | < 100 | missed |
| Element list, Teams, 183 elements | 136 ms | 192 ms | < 100 | missed |
| Click: request to received by the app | 1.9 ms | 7.5 ms | < 10 | ok |
| Stop: hook to held button released | 0.3 ms | 1.0 ms | < 50 | ok |
| Idle daemon | 0.00 % of a core | | < 1 % | ok |
| Executable | 7.1 MB | | < 15 MB | ok |

Large element trees miss the target because each list is read afresh from
the app, and the time is spent inside the app answering. One app (WhatsApp)
did not answer within the time limit at all; DeskPilot then falls back to
the image. DXGI is the default capture method: it was the faster one here
and costs nothing while idle. The stop figure starts where the hook hands
over the event, because a program cannot produce a real key press to time.

## Development

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --workspace --lib --bins
cargo test -p dp-cli --test daemon
cargo test -p dp-cli --test desktop -- --test-threads=1
```

The last line moves the real mouse and types in a small test window. Keep
your hands off meanwhile: your input pauses the agent, as it should, and
those tests then fail.

Crates: `core` (types, settings, protocol), `platform-windows` (capture, UI
Automation, input, hooks, windows), `engine` (observe, act, control, risk),
`daemon`, `mcp`, `cli`. The MCP server talks to the daemon over a named pipe
that only your Windows account can open. There are no network ports and no
telemetry.

## Roadmap

- ChatGPT and other web clients need a public HTTPS address with OAuth.
  DeskPilot will not be exposed to a network without authentication, so this
  stays out until it can be done properly.
- Invalidate the element cache from UI Automation events instead of reading
  the list afresh.
- A click ripple and adjustable overlay colours.

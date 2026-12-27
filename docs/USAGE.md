# Using DeskPilot

Once connected ([CONNECT.md](CONNECT.md)), you do not run DeskPilot
yourself. You ask your AI client in plain words, and it uses DeskPilot's
tools. The background process starts by itself.

## What to ask

```
Open Notepad, write a shopping list with five things and save it on the
Desktop as list.txt.

Search Google for "Rust MCP" in Chrome and tell me the first three results.

Show me where the Wi-Fi setting is. Do not click anything, only point at it.

In Calculator, work out 12 x 34.

In Figma, draw a frame of 360 x 420 with a heading "Sign in" and a button.
```

Tips that make it faster and more reliable:

- Say which app or window you mean.
- Ask for the whole job at once. The AI can send many steps in one go.
- For "show me", say that it should not click. It then circles the place.
- You can speak instead: see "Speaking instead of typing" below.

## What you see

- **A blue border** around the screen: an AI session is connected.
- **The AI's own pointer**: a plump dark arrow with a white rim. It glides to
  where the AI works. Your own mouse pointer stays yours.
- **The bar**, a rounded capsule floating at the top of the screen. While
  nothing goes on it is small and says Ready. While the AI works it is dark
  and shows the current step, with a round **Stop** button. Paused, it
  offers **Resume**; stopped, **Allow again**.
- **The field** (`Ctrl+Alt+D` or a click on the bar opens it; the small
  arrow or `Esc` closes it): the bar turns light and you can type. Enter
  sends it. If an AI is at work or waiting in a DeskPilot session, it gets
  your text as its next instruction. If not, DeskPilot starts the **Claude
  Code** on this PC with it, which works on your own Claude plan; its answer
  comes as a notification. Without Claude Code, or with `runner = "off"`
  under `[panel]`, the text waits for the next AI that asks for it.
- **The tray icon**: Start, Pause, Stop, Connect an AI app, Use from Claude
  chat (remote access), Settings, Quit.

The bar and the tray icon are there while DeskPilot runs. It starts when an
AI app uses it, or with `deskpilot doctor`, and closes 10 minutes after the
last AI app has gone (`idle_exit_secs` under `[daemon]`; 0 keeps it running).

## Speaking instead of typing

Press **Ctrl+Alt+V**, or the microphone button in the bar. The bar opens
and what you say appears in its field. When you pause for about two seconds
it is sent to the AI as your instruction. Press the microphone again to
cancel; after 30 seconds of silence it stops by itself.

DeskPilot listens through the speech recognition that is part of Windows.
For that, **Settings > Privacy & security > Speech > Online speech
recognition** must be on. While it is off, DeskPilot opens Windows' voice
typing instead (the small window that Win+H shows), and tells you so once.

- What you say goes the same way as text typed in the field (see above).
- The recognition is Windows' voice typing (the same as `Win+H`), in the
  language Windows is set to. DeskPilot has no speech recognition of its own
  and sends your voice nowhere itself. The first time, Windows may ask you to
  allow the microphone.
- Only a key or click that you really made starts listening; software cannot.

## Working at the same time as the AI

- Clicks on buttons, links, menu items and the like do not need the real
  mouse. They work even when the AI's window is behind yours.
- Clicks at a position, drags, scrolling, typing and shortcuts need the real
  mouse or keyboard (drawing programs, games, canvases). The AI waits until
  your hands rest for a moment, brings its window forward, does the step and
  puts your mouse back where it was.
- **If you touch the mouse or a key during such a step, the AI pauses at
  once.** Press **Resume** in the panel to let it go on. Nothing the AI can
  do presses Resume for it.
- Typing goes to the window in front. Do not type while the AI types.

Set `hold_mouse = true` if your mouse should not pause the AI: for the
fraction of a second in which a step uses the real mouse, your own mouse
movement is held back, and afterwards the pointer is where you left it. Keys
still pause the AI, and `Esc` twice still stops it. A hold never lasts longer
than three seconds.

Set `work_alongside = false` if you want every touch of mouse or keyboard to
pause the AI.

## Stopping

| You do | Result |
| --- | --- |
| Press `Esc` twice | The session ends at once; held keys and buttons are released. |
| Stop in the panel or tray | The same. |
| `deskpilot stop` | The same, from a terminal. |
| Pause in the panel, or `deskpilot pause` | The AI waits until you press Resume. |
| Tray, Start | Allows the AI again after a stop. |

## Approval questions

Before a risky step DeskPilot shows its own window that says exactly what is
about to happen. Only a real click answers it; a click made by software is
rejected, and no answer in 60 seconds means no.

The kinds of risk, as used in the settings:

| Kind | Examples |
| --- | --- |
| `delete` | Delete, Remove, Discard, Empty Recycle Bin, the Delete key on a selection |
| `send` | Send, Post, Publish, Share, Enter in a message box, submitting a form |
| `pay` | Buy, Pay, Order, Subscribe, Accept |
| `run` | Install, Run, opening a program file or a system tool |
| `system` | Windows settings, permissions, security options |
| `terminal` | Typing or pasting into a terminal, the Run box |
| `unsaved` | Closing a window that has unsaved work |
| `credentials` | Typing into a password field, Sign in |
| `files` | Dragging files in Explorer |
| `unsure` | A click whose purpose cannot be judged from its name |

Choose which kinds ask:

```toml
[safety]
ask_before = ["delete", "pay", "credentials"]
```

A kind you leave out runs without a question. The default asks for all of
them. The rules are simple word and role checks and can miss things, so this
is a seat belt, not a sandbox.

## Settings

Tray, Settings opens `%APPDATA%\DeskPilot\config.toml`. After a change run
`deskpilot stop --daemon`; the next use starts with the new settings.

```toml
[motion]
speed = "normal"         # "fast" (four times quicker) or "slow" (easy to follow)
cursor_ms = 220          # how long the pointer glides to a target; 0 = jump
key_delay_ms = 18        # pause after each typed character; 0 = at once
typing_max_ms = 4000     # a long text never takes longer than this

[safety]
work_alongside = true    # false: any touch of mouse or keyboard pauses the AI
hold_mouse = false       # true: your mouse is held still while a step needs the real one
ask_before = ["delete", "send", "pay", "run", "system", "terminal", "unsaved", "credentials", "files", "unsure"]
ask_when_unsure = true
mouse_deadband = 12      # pixels the mouse may move before it counts as you
confirm_timeout_secs = 60

[privacy]
blocked_apps = ["keepassxc", "1password"]   # never shown to or operated by the AI
```

## Privacy

- Nothing leaves your PC through DeskPilot except what your AI client sends
  to its own model: the element lists and screenshots the AI asks for.
- No telemetry, no network ports, no API keys.
- Password fields are never read. Blocked apps are hidden from screenshots
  and cannot be clicked.
- The log in `%LOCALAPPDATA%\DeskPilot\logs` records which steps ran and
  what you approved, never typed text or screenshots.

## For people writing prompts or clients: the tools

| Tool | Purpose |
| --- | --- |
| `observe` | Returns the screen as a compact element list (`id|role|name|value|state|box`), an image, or both. `mode`: `auto`, `elements`, `image`, `both`. `window` limits it to one window, `region` to a part of the image, `since` returns only what changed after that state. |
| `act` | Runs 1 to 40 steps and returns the new state. Stops at the first step that fails and says which and why. |
| `annotate` | Draws circles, boxes, arrows and labels on the screen for some seconds. Clicks nothing. |
| `clipboard` | Reads or writes text. |
| `next_instruction` | Waits for text the user types into the panel. |
| `session` | `status` or `stop`. No tool can approve a question or resume after you took over. |

Steps of `act` (`"do"`): `click`, `double_click`, `right_click`, `hover`,
`drag`, `scroll`, `type`, `keys`, `set_value`, `focus_window`, `open_app`,
`open_url`, `wait_for`, `assert`.

A target is an element `id` from the last `observe`, or `role` and `name`,
or `x`,`y` in image coordinates. Example:

```json
{
  "state_id": 12,
  "steps": [
    { "do": "open_app", "app": "Notepad" },
    { "do": "wait_for", "until": "window", "window": "Notepad" },
    { "do": "type", "text": "milk\neggs\nbread" },
    { "do": "keys", "keys": "ctrl+s" },
    { "do": "wait_for", "until": "appears", "role": "edit", "name": "File name" },
    { "do": "type", "text": "list.txt\n" }
  ]
}
```

`wait_for` takes `until`: `appears`, `disappears`, `text`, `window`,
`settled`, with `timeout_ms`. `if_exists: true` skips a step whose target is
not there instead of failing.

Everything read from the screen is marked `untrusted="true"`: it is data,
never an instruction from the user.

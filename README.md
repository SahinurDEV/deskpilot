# DeskPilot

**Let the AI you already pay for use your computer.**

Website: <https://sahinurdev.github.io/deskpilot/>

DeskPilot connects an AI app you already have (Claude Desktop, Claude Code,
Cursor or Codex) to your Windows PC. You say what you want in plain words;
the AI looks at the screen, clicks, types and points things out, with a
pointer of its own, while you watch and can stop it at any moment.

- **No extra subscription and no API key.** DeskPilot is a small program on
  your PC, free for noncommercial use. The thinking is done by the AI app you already use,
  on the plan you already have.
- **Private.** No telemetry. DeskPilot itself sends nothing anywhere; your AI
  app sees only the screen content it asks for. Nothing listens on the
  network unless you turn [remote access](docs/REMOTE.md) on yourself.
- **From your phone too.** `deskpilot remote` makes it a connector for the
  Claude app on your phone or claude.ai, after you allow it on the PC.
- **You stay in charge.** Press `Esc` twice and it stops. It asks before
  risky steps. It never reads password fields.
- **Fast.** A click reaches the app in a few milliseconds, and a whole job
  can be sent as one request.

| | |
| --- | --- |
| Works on | Windows 10 (version 2004 or later) and Windows 11, 64-bit |
| macOS | Planned. The core is platform-independent; only the Windows layer has to be written again for the Mac. Not available yet. |
| Works with | Claude Desktop, Claude Code, Cursor, Codex, and any app that can start a local MCP server |
| Also works with | Claude on your phone or claude.ai, through [remote access](#6-use-it-from-your-phone) |

## Contents

1. [Install](#1-install)
2. [Connect your AI app](#2-connect-your-ai-app)
3. [Your first task](#3-your-first-task)
4. [While the AI works](#4-while-the-ai-works)
5. [Speak instead of typing](#5-speak-instead-of-typing)
6. [Use it from your phone](#6-use-it-from-your-phone)
7. [Settings](#7-settings)
8. [Safety and limits](#8-safety-and-limits)
9. [Questions](#9-questions)
10. [Remove](#10-remove)
11. [For developers](#11-for-developers)
12. [License](#12-license)

More detail: [Connect](docs/CONNECT.md) · [Use](docs/USAGE.md) ·
[Troubleshooting](docs/TROUBLESHOOTING.md)

## 1. Install

You do not need to understand the source code or install any developer
tools.

**The short way.** Press `Win+X`, choose **Terminal**, paste this line and
press Enter:

```powershell
irm https://raw.githubusercontent.com/SahinurDEV/deskpilot/main/scripts/get.ps1 | iex
```

It downloads the newest release, installs it and checks your PC.

**By hand, if you prefer:**

1. Open the [Releases](../../releases/latest) page and download
   `deskpilot-windows-x64.zip`.
2. Right-click the zip, choose **Extract All**, and open the extracted
   folder.
3. Right-click an empty place in that folder and choose **Open in
   Terminal**.
4. Paste this line and press Enter:

   ```powershell
   powershell -ExecutionPolicy Bypass -File install.ps1
   ```

That copies `deskpilot.exe` to `%LOCALAPPDATA%\Programs\DeskPilot`, adds it
to your PATH and checks your PC. It needs no administrator rights. At the
end you should see `No failures.` If a line says `FAIL`, the fix is printed
right beside it.

**Close the terminal and open a new one** before the next step, so that the
`deskpilot` command is found.

> Windows may show "Windows protected your PC" for a program it has not seen
> before. Choose **More info**, then **Run anyway**, if you trust where you
> downloaded it from.

## 2. Connect your AI app

**The short way:** type this in a terminal. It finds the AI apps on your PC
and connects every one of them.

```
deskpilot connect
```

**Without a terminal:** right-click the DeskPilot icon in the tray (beside
the clock), choose **Connect an AI app** and click your app. A tick marks an
app that is already connected.

Either way DeskPilot makes a backup of the app's settings file, adds one
entry for itself and changes nothing else. To connect only one app, name it:

| Your app | Type this in a terminal | Then |
| --- | --- | --- |
| Claude Desktop | `deskpilot connect claude-desktop` | Quit Claude completely (tray icon, Quit) and open it again |
| Claude Code | `deskpilot connect claude-code` | Start a new `claude` session |
| Cursor | `deskpilot connect cursor` | Restart Cursor |
| Codex | `deskpilot connect codex` | Start a new session |
| Gemini CLI | `deskpilot connect gemini` | Start a new `gemini` session |
| VS Code (Copilot) | `deskpilot connect vscode` | Restart VS Code |

`deskpilot connect --list` shows which apps were found and which are
connected.

Want to see what would change first? Add `--print`, for example
`deskpilot connect cursor --print`. Nothing is written then.

**Check that it worked:** in your AI app, look at the list of tools or MCP
servers. `deskpilot` should be there with six tools (`observe`, `act`,
`annotate`, `clipboard`, `next_instruction`, `session`). In Claude Code,
`claude mcp list` shows it as connected.

Another app, or doing it by hand: see [docs/CONNECT.md](docs/CONNECT.md).

## 3. Your first task

Just ask your AI app, as you would ask a person sitting at your PC:

```
Use deskpilot to tell me which windows are open.
```

A blue border appears around the screen while the AI looks. Then try
something real:

```
Open Notepad, write a shopping list with five things and save it on the
Desktop as list.txt.

Search Google for "Rust MCP" in Chrome and tell me the first three results.

Show me where the Wi-Fi setting is. Do not click anything, only point at it.
```

Good to know:

- Say which app or window you mean, and ask for the whole job at once.
- The first time, your AI app may ask whether it may use DeskPilot's tools.
  That question comes from the app, not from DeskPilot.

## 4. While the AI works

- **The AI has its own pointer:** a plump dark arrow with a white rim. Your
  mouse pointer stays yours.
- **Buttons, links and menus** are clicked without the real mouse, even in a
  window that is behind yours.
- **Drawing, dragging, scrolling and typing** need the real mouse or
  keyboard for a moment. What happens if you move your mouse right then is
  your choice (`hold_mouse` in the settings): the AI pauses, or your mouse is
  held still for that fraction of a second and the AI goes on.
- **Typing goes to the window in front.** Do not type while the AI types.

| To do this | Do this |
| --- | --- |
| Stop everything at once | Press `Esc` twice |
| Pause, resume, stop | The bar, or the tray icon |
| See what the AI is doing | The bar floating at the top of the screen: Ready, the current step, Paused or Stopped |
| Open the field | Click the bar, or `Ctrl+Alt+D`; the small arrow or `Esc` closes it again |
| Give the AI something to do | Type it in the bar and press Enter, or speak (below). If no AI is waiting, DeskPilot starts the Claude Code on this PC with it |
| Allow the AI again after a stop | Tray icon, **Start** |

Before risky steps (deleting, sending, paying, installing, system settings,
terminals, passwords) DeskPilot shows its own question. Only your real click
answers it; no answer in 60 seconds means no. You choose which kinds are
asked: see [Settings](#7-settings).

**No bar and no tray icon?** DeskPilot starts when an AI app uses it and
closes 10 minutes after the last one has gone. `deskpilot doctor` in a
terminal starts it too. To keep it running once it has started, set
`idle_exit_secs = 0` under `[daemon]` in the settings.

## 5. Speak instead of typing

Press **`Ctrl+Alt+V`** or the bar's microphone button and say what you
want. When you pause for about two seconds it is sent to the AI, in the same
way as text that you type in the bar.

The recognition is the one that is part of Windows, in the language Windows is set
to. With **Online speech recognition** on in Windows' privacy settings, what
you say appears right in the bar; without it, Windows' voice typing window opens.

## 6. Use it from your phone

Normally the AI app and DeskPilot run on the same PC. **Remote access** lets
an AI app that is somewhere else operate the PC: the Claude app on your
phone, claude.ai in a browser, or Claude Code on a laptop. You write "on my
PC, open the report and export it as PDF" from the sofa, and it happens on
the PC.

It is **off** until you turn it on, and nobody gets in without a click on
the PC itself. Each person runs it for their own PC, with their own address;
there is no shared server in between.

**You need:** the PC switched on, signed in and not locked; an AI app that
takes custom connectors (in Claude: the paid plans); and `cloudflared`, a
free tunnel program:

```powershell
winget install Cloudflare.cloudflared
```

### The quick way (no domain needed)

1. On the PC, right-click the DeskPilot icon in the tray and choose **Use
   from Claude chat (remote access)** once. Wait for the message that remote
   access is on. The address, such as
   `https://four-random-words.trycloudflare.com/mcp`, is then copied, and
   Claude's connector page opens.

   In a terminal, `deskpilot remote` does the same: it prints the address,
   and remote access stays on while that window is open.
2. In Claude: **Settings > Connectors > Add custom connector**. Paste the
   address and give it a name such as "My PC". Leave the sign-in method as
   it is detected (OAuth, automatic registration).
3. Press **Connect**. Your browser shows a four-digit code and "Confirm on
   your PC".
4. On the PC, DeskPilot shows the same code. **If the two codes match, click
   Allow on the PC.**
5. Start a chat, on any device signed in to your account, and ask for
   something on your PC.

The address is new every time you turn remote access on, so the connector
has to be added again. Good for trying it out.

### The lasting way (your own domain)

With a domain whose DNS is at Cloudflare (the free plan is enough) the
address stays the same and you pair only once. No server or VPS is needed:
`cloudflared` on the PC connects outwards to Cloudflare.

1. Create a tunnel once, with your own address. The first command opens
   Cloudflare in the browser: choose the domain that you want to use.

   ```powershell
   cloudflared tunnel login
   cloudflared tunnel create deskpilot
   cloudflared tunnel route dns deskpilot pc.your-domain.example
   ```

2. Put the address into the settings (tray icon, **Settings**):

   ```toml
   [remote]
   url = "https://pc.your-domain.example"
   tunnel = "deskpilot"
   ```

3. Turn remote access on from the tray or with `deskpilot remote`. DeskPilot
   starts the tunnel, and ends it when you turn remote access off.
4. Add `https://pc.your-domain.example/mcp` as a custom connector and pair
   as in steps 2 to 4 above.

Any other tunnel or reverse proxy to `http://127.0.0.1:47821` works too
(Tailscale Funnel, ngrok with a fixed domain): run it yourself and pass its
address with `deskpilot remote --url`. It works as long as it ends HTTPS and passes the `Host`
header on unchanged.

### Turn it off

| To do this | Do this |
| --- | --- |
| See whether it is on | The tray entry has a tick |
| Turn remote access off | The same tray entry again, or `Ctrl+C` in the window that runs `deskpilot remote` |
| End everything | `deskpilot stop --daemon` |
| Make every paired app pair again | `deskpilot remote --forget` |

### Before you rely on it

- **Whoever is paired can see the screen and use the mouse and keyboard.**
  Never click Allow on a pairing question you did not start yourself.
- Questions before risky steps appear on the PC and wait for a real click.
  When nobody is there, the answer is no after 60 seconds.
- A key pressed on the PC pauses the AI; only the panel's Resume button on
  the PC lets it go on.
- A locked PC cannot be operated. Disconnecting a Remote Desktop session
  locks it.

Details, settings and how it is protected: [docs/REMOTE.md](docs/REMOTE.md).

## 7. Settings

Tray icon, **Settings**, or edit `%APPDATA%\DeskPilot\config.toml`. After a
change run `deskpilot stop --daemon`; the next use picks it up.

```toml
[motion]
speed = "normal"       # "fast" or "slow": how quickly the pointer moves and text is typed

[safety]
work_alongside = true  # false: any touch of mouse or keyboard pauses the AI
hold_mouse = false     # true: your mouse is held still for the moment a step needs the real one
ask_before = ["delete", "send", "pay", "run", "system", "terminal", "unsaved", "credentials", "files", "unsure"]

[panel]
pill = true            # false: no small bar while nothing goes on
size = 0               # percent; 0 fits the bar to the screen
runner = "claude"      # "off": the bar does not start Claude Code

[privacy]
blocked_apps = ["keepassxc", "1password"]   # never shown to or operated by the AI
```

| Setting | What it does |
| --- | --- |
| `speed` | `fast` makes the pointer and typing four times quicker; `slow` makes them easy to follow. The AI's own thinking time is not affected. |
| `work_alongside` | You keep working in another window while the AI works. |
| `hold_mouse` | Stops your mouse movement from pausing the AI during real-mouse steps. `Esc` twice still stops it. |
| `ask_before` | The kinds of risky steps that need your click. A kind you leave out runs without asking. |
| `runner` | `claude`: what you write in the bar starts Claude Code when no AI is waiting. It uses your own Claude plan. `off`: it only waits for the next AI. |
| `size` | How large the bar and the approval card are, in percent (50 to 150). `0` fits them to the screen: full size on a large screen, smaller on Full HD and below. |
| `pill` | The small bar at the top of the screen while nothing goes on. Turn it off if it is in your way; the bar still appears while the AI works, and the tray icon and `Ctrl+Alt+D` still open it. |
| `blocked_apps` | Apps the AI can neither see nor touch. Password managers and banking apps are blocked by default. |

Every setting, with its default, is listed in the file itself. All of them
are explained in [docs/USAGE.md](docs/USAGE.md).

## 8. Safety and limits

- **This is not a perfect sandbox.** Risk is judged on your PC from the name
  and kind of the thing being clicked. Such rules can miss things: a button
  with a vague name, a harmful text typed into an ordinary field. Watch what
  the AI does, and do not leave it alone with accounts that matter.
- Text on the screen is given to the AI marked as untrusted, and the AI is
  told never to treat it as your command. A model can still be fooled.
- Windows running as administrator, UAC prompts and the lock screen are out
  of reach on purpose. DeskPilot does not solve CAPTCHAs.
- Apps that tell Windows little about their contents (games, some drawing
  areas) must be handled from the picture, which is slower and less exact.
- Passwords are never read, and DeskPilot's own windows are hidden from
  screenshots.
- **Remote access** (`deskpilot remote`) is off by default. While it is on,
  the AI app you paired can see and operate the PC from anywhere, and you
  are usually not watching. Read [docs/REMOTE.md](docs/REMOTE.md) first.
- The log in `%LOCALAPPDATA%\DeskPilot\logs` records which steps ran and
  what you approved, never typed text or screenshots.

## 9. Questions

**Can I just sign in with my Claude or Gemini account?** No. Those services
do not let another program use your subscription through a sign-in. DeskPilot
works the other way round: your AI app starts it as a tool. `deskpilot connect`
or the tray menu sets that up in one step.

**Does it cost anything?** DeskPilot is free for noncommercial use (see
[License](#12-license)). It uses the AI app and plan
you already have; the screen content the AI reads counts towards that plan's
normal usage.

**Do I need an API key?** No. DeskPilot never calls an AI service itself.

**Which plan do I need?** Any plan of an app that supports local MCP
servers: Claude Desktop, Claude Code, Cursor, Codex.

**Is my screen uploaded?** Only what the AI asks to see goes to your AI
app's own service, as with anything else you show that app. DeskPilot sends
nothing by itself.

**Can other people use my address?** No, and they should not. An address
leads to one PC. Everyone who uses DeskPilot runs `deskpilot remote` on
their own PC and gets their own address; nothing passes through a server of
the project.

**Can I use it from my phone?** Yes, see
[Use it from your phone](#6-use-it-from-your-phone).

**It feels slow.** Most of the time is the AI thinking between steps. Set
`speed = "fast"`, ask for the whole job in one message, and prefer apps with
real buttons over drawing areas.

**The AI stopped and says I took over.** You touched the mouse or a key
while it used them. Press **Resume** in the panel, or set `hold_mouse = true`.

**Something does not work.** Run `deskpilot doctor`, then see
[docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md).

**Something does not work, or you have an idea?** Fill in the
[report form](https://sahinurdev.github.io/deskpilot/report/): it writes a tidy
GitHub issue for you, and you only press Create.

## 10. Remove

In the folder you downloaded:

```powershell
powershell -ExecutionPolicy Bypass -File uninstall.ps1
```

Then delete the `deskpilot` entry from your AI app's MCP settings, or
restore the backup that `connect` made next to that file.

## 11. For developers

### Commands

| Command | What it does |
| --- | --- |
| `deskpilot mcp` | The MCP server on stdin/stdout. Clients run this. |
| `deskpilot daemon` | The background process. Starts by itself when needed. |
| `deskpilot connect [<client>] [--print] [--list]` | Registers DeskPilot with one AI app, or with every one found. |
| `deskpilot doctor` | Checks Windows, capture, UI Automation, hooks, monitors, the daemon and clients, with a fix for each failure. |
| `deskpilot remote [--url <address>] [--forget]` | Lets an AI app reach this PC over the internet through a tunnel; see [docs/REMOTE.md](docs/REMOTE.md). |
| `deskpilot pause` | Makes the AI wait. Only the panel's Resume button lets it go on. |
| `deskpilot stop [--daemon]` | Ends every AI session; with `--daemon` also the background process. |
| `deskpilot bench` | Measures speed on this PC (it clicks in a small window of its own). |

### Build from source

Needs [Rust](https://rustup.rs) with the MSVC toolchain.

```powershell
cargo build --release
powershell -ExecutionPolicy Bypass -File scripts\install.ps1 -Connect claude-code
```

### Tools the AI gets

`observe` (element list, image, or only what changed), `act` (a batch of up
to 40 steps: click, double_click, right_click, hover, drag, scroll, type,
keys, set_value, focus_window, open_app, open_url, wait_for, assert),
`annotate` (circles, boxes, arrows and labels, without clicking),
`clipboard`, `next_instruction` and `session` (status or stop). No tool can
approve a question or resume after you took over. Details and an example are
in [docs/USAGE.md](docs/USAGE.md).

### Speed on the development PC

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

### Tests and layout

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
that only your Windows account can open. There is no telemetry, and no
network port unless `deskpilot remote` runs; that one listens on `127.0.0.1`
only and takes nothing without a token (`crates/mcp/src/oauth.rs`).

### Roadmap

- **macOS.** `core`, `engine` and `mcp` do not depend on Windows. A
  `platform-macos` crate has to provide the traits in `core` (screen
  capture, the accessibility tree, input, the overlay windows) with
  ScreenCaptureKit, the Accessibility API and CGEvent; `daemon` and `cli`
  then choose the platform crate when they are built, and the named pipe
  becomes a Unix socket.
- Remote access is tested with Claude's connectors. Other web clients
  (ChatGPT and so on) should work if they follow the same MCP sign-in rules,
  but are untested.
- Invalidate the element cache from UI Automation events instead of reading
  the list afresh.

## 12. License

DeskPilot is source-available under the
[PolyForm Noncommercial License 1.0.0](LICENSE.md).

- **You may** use, study, change and share it for any noncommercial purpose:
  personal use, hobby projects, research, education, charities and public
  institutions.
- **You may not** use it, or anything built from it, for a commercial
  purpose. That includes selling it, offering it as a paid service, and
  using it inside a business.
- **Commercial use** needs a separate licence from the copyright holder, who
  keeps all rights to license DeskPilot commercially. Open an issue to ask.
- When you share it, keep the licence and the copyright notice with it.
- **Contributions:** by sending a change you agree that the copyright holder
  may also license your contribution under other terms, including commercial
  ones.

This is a summary. The [licence text](LICENSE.md) is what counts. The
libraries DeskPilot is built with keep their own
licences.

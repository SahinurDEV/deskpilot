"""Builds the DeskPilot website: plain HTML pages next to this file.

Run `python build.py` after changing a page. Nothing else is needed; the
pages have no build step of their own.
"""
import html
from pathlib import Path

REPO = "https://github.com/SahinurDEV/deskpilot"
ZIP = REPO + "/releases/latest/download/deskpilot-windows-x64.zip"
ONE_LINE = "irm https://raw.githubusercontent.com/SahinurDEV/deskpilot/main/scripts/get.ps1 | iex"
VERSION = "0.3.0"
CURSOR = "cursor://anysphere.cursor-deeplink/mcp/install?name=deskpilot&config=eyJjb21tYW5kIjoiY21kIiwiYXJncyI6WyIvYyIsIiVMT0NBTEFQUERBVEElXFxQcm9ncmFtc1xcRGVza1BpbG90XFxkZXNrcGlsb3QuZXhlIiwibWNwIl19"

LOGO = ('<svg viewBox="0 0 34 34" aria-hidden="true"><path d="M8 5.500 28.500 15.500 17 20 12 30.500Z" '
        'fill="#0b0b12" stroke="#fff" stroke-width="3.200" stroke-linejoin="round"/></svg>')
ARROW = ('<svg viewBox="0 0 60 60" aria-hidden="true"><path d="M13 9 51 27 30 35.500 21 54Z" '
         'fill="#0b0b12" stroke="#fff" stroke-width="5.500" stroke-linejoin="round"/></svg>')
MOUSE = ('<svg viewBox="0 0 44 44" aria-hidden="true"><path d="M8 4l26 20-12 1.500 7 13-5 2.500-7-13-9 8z" '
         'fill="#fff" stroke="#0a1550" stroke-width="2" stroke-linejoin="round"/></svg>')

NAV = [("features", "Features"), ("using", "Docs"), ("remote", "Remote access"),
       ("safety", "Safety"), ("help", "Help")]
DOCS = [("install", "Install"), ("using", "Using DeskPilot"), ("settings", "Settings and tools"),
        ("remote", "Remote access"), ("help", "Help")]
MENU = [("index", "Home"), ("features", "Features"), ("install", "Install"),
        ("using", "Using DeskPilot"), ("settings", "Settings and tools"),
        ("remote", "Remote access"), ("safety", "Safety"), ("help", "Help"),
        ("changelog", "Changelog"), ("license", "License")]


def e(text):
    return html.escape(text, quote=True)


def cmd(text):
    return (f'<div class="cmd"><code>{e(text)}</code>'
            f'<button class="copy" data-copy="{e(text)}">Copy</button></div>')


def rows(pairs, head=None):
    out = "<table>"
    if head:
        out += "<thead><tr>" + "".join(f"<th>{e(h)}</th>" for h in head) + "</tr></thead>"
    for name, text in pairs:
        out += f'<tr><td class="wrapok">{name}</td><td>{text}</td></tr>'
    return out + "</table>"


def card(title, body, extra=""):
    return f'<div class="glass card rise {extra}"><h3>{title}</h3>{body}</div>'


def docs(active, body):
    side = "".join(f'<a href="{p}.html"{" class=on" if p == active else ""}>{e(t)}</a>'
                   for p, t in DOCS)
    return (f'<section><div class="docs"><nav class="glass side rise">{side}</nav>'
            f'<div class="stack">{body}</div></div></section>')


def hero(title, lead, extra="", left=True):
    kind = "hero left" if left else "hero"
    return (f'<header class="{kind}"><h1 class="rise">{title}</h1>'
            f'<p class="lead rise">{lead}</p>{extra}</header>')


def page(name, title, description, active, body):
    links = "".join(f'<a href="{p}.html"{" class=on" if t == active else ""}>{e(t)}</a>'
                    for p, t in NAV)
    menu = "".join(f'<a href="{p}.html">{e(t)}</a>' for p, t in MENU)
    doc = f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{e(title)}</title>
<meta name="description" content="{e(description)}">
<meta property="og:title" content="{e(title)}">
<meta property="og:description" content="{e(description)}">
<meta name="theme-color" content="#050b33">
<link rel="icon" href="favicon.svg" type="image/svg+xml">
<link rel="preconnect" href="https://fonts.googleapis.com">
<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
<link href="https://fonts.googleapis.com/css2?family=Lexend:wght@400;500;600;700&display=swap" rel="stylesheet">
<link rel="stylesheet" href="style.css">
</head>
<body>
<div class="ribbons" aria-hidden="true"><i class="a"></i><i class="b"></i><i class="c"></i></div>
<div class="wrap">
<nav class="nav glass" aria-label="Main">
<a class="logo" href="index.html">{LOGO}DeskPilot</a>
<div class="links">{links}</div>
<a class="btn white" href="install.html">Download</a>
<button class="burger" aria-label="Open the menu" data-menu><span></span><span></span><span></span></button>
</nav>
<div class="menu" id="menu"><button class="x" aria-label="Close the menu" data-menu>&times;</button>{menu}
<a href="{REPO}">GitHub</a><a class="btn coral" href="install.html">Download for Windows</a></div>
<main>
{body}
</main>
</div>
<footer><div class="wrap"><div class="cols">
<div><a class="logo" href="index.html">{LOGO}DeskPilot</a>
<p>Free for noncommercial use.<br>Windows 10 and 11, 64-bit. macOS and Linux are planned.</p></div>
<div><h5>Product</h5><a href="features.html">Features</a><a href="remote.html">Remote access</a><a href="safety.html">Safety</a></div>
<div><h5>Docs</h5><a href="install.html">Install</a><a href="using.html">Using DeskPilot</a><a href="settings.html">Settings and tools</a><a href="help.html">Help</a></div>
<div><h5>Project</h5><a href="{REPO}">GitHub</a><a href="changelog.html">Changelog</a><a href="license.html">License</a></div>
</div><small>Version {VERSION}. Heuristic safety is a seat belt, not a sandbox.</small></div></footer>
<script src="app.js"></script>
</body>
</html>
"""
    Path(__file__).with_name(f"{name}.html").write_text(doc, encoding="utf-8", newline="\n")


# ---------------------------------------------------------------- home
DEMO = f"""
<div class="demo rise" id="demo" aria-label="A demonstration: the AI writes a list in one window while you work in another">
<div class="glass chat"><h4>Your AI</h4><div class="ask" id="ask"></div>
<div class="tick" data-t="1">Opened Notepad</div><div class="tick" data-t="2">Typed four items</div>
<div class="tick" data-t="3">Saved list.txt to the Desktop</div></div>
<div class="glass note"><h4>list.txt</h4><div class="paper" id="paper"><div>milk</div><div>eggs</div><div>bread</div><div>coffee</div></div></div>
<div class="glass sheet"><h4>Budget.xlsx</h4><div class="row"><span>Rent</span><span>1,200</span></div>
<div class="row"><span>Food</span><span>310</span></div></div>
<div class="ptr ai" id="ai" style="left:30%;top:60%">{ARROW}<b>Your AI</b></div>
<div class="ptr you" id="you" style="left:84%;top:88%">{MOUSE}<b>You</b></div>
</div>"""

page("index", "DeskPilot: a second pointer for your PC",
     "DeskPilot lets Claude, Cursor or Codex operate your Windows PC with a pointer of its own, while you keep working.",
     "", hero("Your PC just got<br>a second pointer.",
              "Claude, Cursor or Codex works in one window while you work in another.",
              f"""<div class="cta rise"><a class="btn coral" href="{ZIP}">Download for Windows</a>
<a class="btn ghost" href="features.html">See how it works</a></div>
<div class="os rise"><span><b>Windows 10 and 11</b></span><span>macOS <i class="soon">Coming soon</i></span><span>Linux <i class="soon">Coming soon</i></span></div>
{DEMO}""", left=False) + f"""
<section><h2 class="rise">It sees the screen, then does the job.</h2>
<div class="grid g32">
<div class="glass card rise"><div class="ink" style="padding:30px;margin-bottom:28px">
<span class="frame">File menu</span><div style="display:flex;gap:20px;align-items:flex-end;margin-top:22px;flex-wrap:wrap">
<span class="frame" style="flex:1;min-width:150px;padding:34px 22px">Text field</span><span class="frame">Save button</span></div></div>
<h3>Reads real buttons, menus and text</h3><p>It clicks the actual element, not a guess at pixels.</p></div>
<div class="grid">
<div class="glass card rise"><div class="big">Under 10 ms</div><p>For a click to reach the app, on our test PC.</p></div>
<div class="glass card rise"><h3>Whole jobs at once</h3><p>Up to 40 steps go in a single request, so it does not stop to think at each one.</p></div>
</div></div></section>

<section><h2 class="center rise">Your hand always wins.</h2>
<div class="glass card rise"><div class="grid g3 tri">
<div><div class="top"><span class="key">Esc</span><span class="key">Esc</span></div><h3>Press Esc twice</h3><p>The AI stops at once.</p></div>
<div><div class="top"><span class="chip"><i></i>Paused</span></div><h3>Touch the mouse</h3><p>If the AI was using it, the AI pauses.</p></div>
<div><div class="top"><span class="pillbtn btn quiet">Deny</span><span class="pillbtn btn teal">Allow once</span></div><h3>Risky step</h3><p>You are asked before it happens.</p></div>
</div></div></section>

<section><h2 class="rise">Running in three steps</h2>
<p class="lead rise" style="margin:-14px 0 30px">Works with the AI app and plan you already have. No API key.</p>
<div class="grid g3">
<div class="glass card rise"><div class="num">1</div><h3 style="margin-top:18px">Install</h3><p>Paste one line into a terminal.</p>{cmd(ONE_LINE)}</div>
<div class="glass card rise"><div class="num">2</div><h3 style="margin-top:18px">Connect</h3><p>One line connects every AI app it finds.</p>{cmd("deskpilot connect")}</div>
<div class="glass card rise"><div class="num">3</div><h3 style="margin-top:18px">Ask</h3><p>In plain words, in your AI app.</p>{cmd("Use deskpilot to tell me which windows are open.")}</div>
</div></section>

<section class="center"><h2 class="rise">Give your AI a pointer.</h2>
<p class="lead rise" style="margin:-14px auto 28px">Free for noncommercial use, on Windows 10 and 11.</p>
<div class="cta rise"><a class="btn coral" href="{ZIP}">Download for Windows</a><a class="btn ghost" href="install.html">How to install</a></div></section>
""")

# ---------------------------------------------------------------- features
page("features", "Features | DeskPilot",
     "What your AI can do on your PC with DeskPilot: read the screen, click with its own pointer, point things out and listen.",
     "Features", hero("What your AI can do<br>on your PC",
                      "You ask in plain words. It looks at the screen, clicks, types and points things out, and you can watch every move.") + f"""
<section><div class="grid g2">
<div class="glass card rise"><div class="ink" style="padding:8px 22px;margin-bottom:24px">{rows([("12", "button &nbsp; Save"), ("13", "edit &nbsp; File name"), ("14", "item &nbsp; list.txt"), ("15", "button &nbsp; Cancel")], ["Id", "Role and name"])}</div>
<h3>Reads the screen</h3><p>It works from a list of real buttons, fields and links, with a picture when an app says little about itself. After each job it gets back only what changed.</p></div>
<div class="glass card rise"><div class="ink" style="padding:30px;margin-bottom:24px;display:flex;justify-content:space-around;align-items:center;min-height:190px">
<span class="ptr ai" style="position:static">{ARROW}<b>Your AI</b></span><span class="ptr you" style="position:static">{MOUSE}<b>You</b></span></div>
<h3>Has a pointer of its own</h3><p>Buttons, links and menus are clicked without your mouse, even in a window behind yours. Dragging, scrolling and typing borrow the real mouse or keyboard for a moment, then put it back.</p></div>
<div class="glass card rise"><div class="ink" style="padding:22px 26px;margin-bottom:24px;min-height:190px">
<div class="row" style="background:none;padding:10px 0">Bluetooth</div>
<div class="row" style="background:none;padding:10px 14px;border:3px solid var(--teal);border-radius:999px;align-items:center">Wi-Fi <span class="chip" style="background:var(--teal);border:0;padding:3px 12px;font-size:13px">It is here</span></div>
<div class="row" style="background:none;padding:10px 0">Airplane mode</div></div>
<h3>Shows you where</h3><p>Ask where something is and tell it not to click. It draws circles, boxes, arrows and labels on your screen instead.</p></div>
<div class="glass card rise"><div class="ink" style="padding:20px;margin-bottom:24px;min-height:190px">
<p style="margin:0 0 10px;color:#fff;font-size:15px"><span class="chip" style="padding:0;border:0;background:none"><i style="background:var(--teal)"></i></span> Open Chrome and find a Rust MCP server</p>
<div style="background:rgba(255,255,255,.1);border-radius:999px;height:34px;margin-bottom:12px"></div>
<div style="display:flex;gap:6px;flex-wrap:wrap">{"".join(f'<span class="pillbtn" style="padding:6px 14px;font-size:13px;background:{c}">{t}</span>' for t, c in [("Send", "var(--teal)"), ("Pause", "rgba(255,255,255,.16)"), ("Stop", "var(--red)"), ("Speak", "rgba(255,255,255,.16)"), ("Hide", "rgba(255,255,255,.16)")])}</div></div>
<h3>Listens when you speak</h3><p>Press Ctrl+Alt+V and say what you want. When you pause, it is sent. It uses the voice typing built into Windows, in the language Windows is set to.</p></div>
</div></section>

<section><h2 class="rise">Works with the app you have</h2>
<div class="glass card rise">{rows([("Claude Desktop", "<code>deskpilot connect claude-desktop</code>"), ("Claude Code", "<code>deskpilot connect claude-code</code>"), ("Cursor", "<code>deskpilot connect cursor</code>"), ("Codex", "<code>deskpilot connect codex</code>"), ("Gemini CLI", "<code>deskpilot connect gemini</code>"), ("VS Code (Copilot)", "<code>deskpilot connect vscode</code>"), ("Claude on your phone, claude.ai", '<a href="remote.html">Remote access</a>'), ("Any other app that starts local MCP servers", f'<a href="{REPO}/blob/main/docs/CONNECT.md">Add it by hand</a>')])}</div></section>
""")

# ---------------------------------------------------------------- install
page("install", "Install | DeskPilot",
     "Install DeskPilot on Windows 10 or 11 with one line, or download the zip.",
     "Docs", hero("Install DeskPilot",
                  "One line and no developer tools. You need Windows 10 version 2004 or later, or Windows 11, 64-bit.") + docs("install", f"""
<div class="glass card rise"><h3>The short way</h3>
<p>Press <b>Win+X</b>, choose <b>Terminal</b>, paste this line and press Enter. It downloads the newest release, installs it and checks your PC. No administrator rights needed.</p>
{cmd(ONE_LINE)}
<p>At the end you should see <b>No failures.</b> A line that says FAIL has its fix beside it.</p></div>

<div class="glass card rise"><h3>Or download it</h3>
<p><a class="btn coral" href="{ZIP}" style="margin:8px 0 6px">Download for Windows</a></p>
<p>deskpilot-windows-x64.zip, from <a href="{REPO}/releases/latest">GitHub Releases</a>. macOS <i class="soon">Coming soon</i> Linux <i class="soon">Coming soon</i></p>
<div class="step" style="margin-top:22px"><div class="num">1</div><div><h3>Unpack the zip</h3><p>Right-click it and choose Extract All. In the new folder, right-click an empty place and choose Open in Terminal.</p>
<pre>deskpilot-windows-x64
  deskpilot.exe
  install.ps1
  uninstall.ps1
  LICENSE.md</pre></div></div>
<div class="step" style="margin-top:26px"><div class="num">2</div><div><h3>Run the installer</h3>{cmd("powershell -ExecutionPolicy Bypass -File install.ps1")}</div></div></div>

<div class="glass card rise"><h3>Then connect your AI app</h3>
<p>Close the terminal, open a new one and run this. It finds the AI apps on your PC (Claude Desktop, Claude Code, Cursor, Codex, Gemini CLI, VS Code) and connects each one. It backs up each app's settings and adds one entry.</p>
{cmd("deskpilot connect")}
<p><b style="color:#fff">Without a terminal:</b> right-click the DeskPilot icon in the tray, choose <b>Connect an AI app</b> and click your app. A tick marks an app that is already connected.</p>
<p>For one app only, name it, for example:</p>{cmd("deskpilot connect gemini")}
<p>In Cursor you can also add it with a click, once DeskPilot is installed:</p>
<p><a class="btn ghost" href="{CURSOR}">Add to Cursor</a></p>
<p>Restart the app and ask:</p>{cmd("Use deskpilot to tell me which windows are open.")}
<p>A small glass notch at the top edge of the screen says <b>Ready</b> once DeskPilot runs. While the AI works it says <b>Working</b>, and a thin teal border surrounds the screen.</p></div>

<div class="grid g2">
{card("If Windows warns you", "<p>Windows may show &quot;Windows protected your PC&quot; for a program it has not seen before. If you trust where you downloaded it, choose More info, then Run anyway.</p>")}
{card("To remove it", "<p>Run uninstall.ps1 from the unpacked folder, then delete the deskpilot entry from your AI app's MCP settings or restore the backup that connect made.</p>")}
</div>

<div class="glass card rise"><h3>The file connect changes</h3><p>Add <code>--print</code> to preview it first.</p>
{rows([("Claude Code", "<code>%USERPROFILE%\\.claude.json</code>"), ("Claude Desktop", "<code>%APPDATA%\\Claude\\claude_desktop_config.json</code>"), ("Cursor", "<code>%USERPROFILE%\\.cursor\\mcp.json</code>"), ("Codex", "<code>%USERPROFILE%\\.codex\\config.toml</code>"), ("Gemini CLI", "<code>%USERPROFILE%\\.gemini\\settings.json</code>"), ("VS Code (Copilot)", "<code>%USERPROFILE%\\.copilot\\mcp-config.json</code>")])}</div>
"""))

# ---------------------------------------------------------------- using
page("using", "Using DeskPilot",
     "How to ask your AI app to work on your PC, what you see on screen, and how to stop or pause it.",
     "Docs", hero("Using DeskPilot",
                  "You do not run it yourself. Ask your AI app in plain words and it starts by itself.") + docs("using", f"""
<div class="glass card rise"><h3>What to ask</h3>
{cmd("Open Notepad, write a shopping list with five things and save it on the Desktop.")}
{cmd('Search Google for "Rust MCP" in Chrome and tell me the first three results.')}
{cmd("Show me where the Wi-Fi setting is. Do not click anything, only point at it.")}
{cmd("In Calculator, work out 12 x 34.")}
<p>Say which app you mean, and ask for the whole job at once. It can send many steps in one go.</p></div>

<div class="glass card rise"><h3>What you see</h3>
{rows([("A small glass notch", "At the top edge of the screen: Ready, Working, Paused or Stopped. Click it to open the panel."), ("A teal border", "Around the screen while the AI is working."), ("A dark arrow with a white rim", "The AI's own pointer. Yours stays yours."), ("The panel", "What the AI is doing, with Pause, Resume and Stop. Text you type there is its next instruction."), ("The tray icon", "Start, Pause, Stop, Settings and Quit.")])}</div>

<div class="glass card rise"><h3>Stopping and pausing</h3>
{rows([("Press Esc twice", "The session ends at once. Held keys and buttons are released."), ("Stop in the panel or tray", "The same."), ("Pause in the panel", "The AI waits until you press Resume."), ("Start in the tray", "Allows the AI again after a stop.")])}</div>

<div class="glass card rise"><h3>Working at the same time</h3>
<p>Clicks on buttons, links and menus work even when the AI's window is behind yours. Drags, scrolling and typing need the real mouse or keyboard for a moment. If you touch them during such a step, the AI pauses; press Resume to let it go on.</p>
<p><b style="color:#fff">Typing goes to the window in front, so do not type while the AI types.</b></p></div>
"""))

# ---------------------------------------------------------------- settings
CONFIG = """[motion]
speed = "normal"

[safety]
work_alongside = true
hold_mouse = false
ask_before = ["delete", "send", "pay", "run", "system", "terminal",
              "unsaved", "credentials", "files", "unsure"]

[panel]
pill = true

[privacy]
blocked_apps = ["keepassxc", "1password"]   # an example; more are blocked by default"""

page("settings", "Settings and tools | DeskPilot",
     "Every DeskPilot setting, the six tools your AI gets, and the commands.",
     "Docs", hero("Settings and tools",
                  "Open settings from the tray icon. After a change, run deskpilot stop --daemon and the next use picks it up.") + docs("settings", f"""
<div class="glass card rise"><h3>%APPDATA%\\DeskPilot\\config.toml</h3><pre>{e(CONFIG)}</pre></div>
<div class="glass card rise"><h3>What each setting does</h3>
{rows([("speed", "&quot;fast&quot; makes the pointer and typing four times quicker. &quot;slow&quot; makes them easy to follow."), ("work_alongside", "You keep working in another window. Set it to false and any touch of yours pauses the AI."), ("hold_mouse", "Your mouse is held still for the moment a step needs the real one, so it does not pause the AI."), ("ask_before", "The kinds of risky steps that need your click. A kind you leave out runs without asking."), ("pill", "The small glass notch at the top edge of the screen."), ("blocked_apps", "Apps the AI can neither see nor touch. Password managers are blocked by default.")])}</div>
<div class="glass card rise"><h3>The six tools your AI gets</h3>
{rows([("observe", "Returns the screen as a list of elements, an image, or only what changed."), ("act", "Runs 1 to 40 steps and returns the new screen. It stops at the first step that fails and says why."), ("annotate", "Draws circles, boxes, arrows and labels. Clicks nothing."), ("clipboard", "Reads or writes text."), ("next_instruction", "Waits for what you type in the panel."), ("session", "Status or stop. No tool can approve a question or resume after you took over.")])}</div>
<div class="glass card rise"><h3>Commands</h3>
{rows([("<code>deskpilot connect</code>", "Connects every AI app found on this PC. Name one to connect only that app; <code>--list</code> shows what was found."), ("<code>deskpilot doctor</code>", "Checks this PC and prints a fix for each failure."), ("<code>deskpilot remote</code>", "Lets a paired AI app reach this PC."), ("<code>deskpilot pause</code>", "Makes the AI wait."), ("<code>deskpilot stop</code>", "Ends every AI session."), ("<code>deskpilot bench</code>", "Measures speed on this PC.")])}</div>
"""))

# ---------------------------------------------------------------- remote
page("remote", "Remote access | DeskPilot",
     "Use your PC from the Claude app on your phone: DeskPilot as a connector, paired with a click on the PC.",
     "Remote access", hero("Use your PC from<br>your phone",
                           "Turn on remote access and DeskPilot becomes a connector for the Claude app on your phone, or claude.ai in any browser.") + docs("remote", f"""
<div class="grid g2">
<div class="glass card rise"><h3>One command</h3>{cmd("deskpilot remote")}<p>Off unless you run this command. It needs <code>cloudflared</code>, a free tunnel program:</p>{cmd("winget install Cloudflare.cloudflared")}
<p>Each person runs it on their own PC and gets their own address. Nothing passes through a server of this project.</p></div>
<div class="rise"><div class="phone"><div class="scr"><div class="bub me">On my PC, open Notepad and write a shopping list.</div><div class="bub ai">Opening Notepad now.</div><div class="bub ai">Done. It is saved on the Desktop as list.txt.</div><div class="inp">Message</div></div></div></div>
</div>

<div class="glass card rise"><h3>Pair once, with a click on the PC</h3>
<div class="grid g2" style="margin:20px 0 26px">
<div class="ink center" style="padding:26px"><p>In the browser</p><div class="code4">48 21</div><p style="margin:0">Confirm on your PC</p></div>
<div class="ink center" style="padding:26px"><p>On your PC: Remote access</p><div class="code4">48 21</div><span class="pillbtn btn quiet" style="padding:9px 22px">Deny</span> <span class="pillbtn btn teal" style="padding:9px 22px">Allow</span></div>
</div>
<div class="step"><div class="num">1</div><div><h3>Start it</h3><p>Run deskpilot remote. It prints an address that ends in /mcp.</p></div></div>
<div class="step" style="margin-top:18px"><div class="num">2</div><div><h3>Add the address</h3><p>In Claude: Settings, Connectors, Add custom connector. Paste the address, then press Connect.</p></div></div>
<div class="step" style="margin-top:18px"><div class="num">3</div><div><h3>Compare the codes</h3><p>If both show the same four digits, click Allow on the PC. No program can click it for you.</p></div></div></div>

<div class="glass card rise"><h3>An address that stays</h3>
<p>The quick way gives a new address at every start. With a domain whose DNS is at Cloudflare (the free plan is enough), add a public hostname to a tunnel that points to <code>http://127.0.0.1:47821</code>, then run:</p>
{cmd("deskpilot remote --url https://pc.your-domain.example")}
<p>No server or VPS is needed, and you pair only once.</p></div>

<div class="glass card rise"><h3>What changes when you are away</h3>
{rows([("Questions wait for a click on the PC", "Nobody there means the answer is no after 60 seconds. Risky steps do not go through."), ("Any key pressed on the PC pauses the AI", "Only the panel on the PC can resume it."), ("The PC must be on, signed in and unlocked", "A locked screen cannot be seen or operated."), ("New apps can pair for 15 minutes", "After that, restart the command. A paired app stays paired for 30 days after its last use.")])}</div>

<div class="glass card warn rise"><h3>Know this before you turn it on</h3>
<p style="color:#fff">Whoever is paired can see your screen and use your mouse and keyboard. Protect that Claude account like the PC itself, and never click Allow on a question you did not start. Screenshots and screen text travel through the tunnel provider and to the AI provider.</p></div>

<div class="glass card rise"><h3>To turn it off</h3><p>Press Ctrl+C in that terminal. To make every app pair again, run:</p>{cmd("deskpilot remote --forget")}</div>
"""))

# ---------------------------------------------------------------- safety
KINDS = [("delete", "Delete, Discard, Empty Recycle Bin"), ("send", "Send, Post, Publish, Share"),
         ("pay", "Buy, Pay, Order, Subscribe"), ("run", "Install, Run, opening a program file"),
         ("system", "Windows settings and permissions"), ("terminal", "Typing into a terminal or the Run box"),
         ("unsaved", "Closing a window with unsaved work"), ("credentials", "A password field, Sign in"),
         ("files", "Moving files in Explorer"), ("unsure", "A click it cannot judge by name")]
page("safety", "Safety | DeskPilot",
     "DeskPilot asks before risky steps, never reads passwords, and stops when you press Esc twice. What it does and does not protect.",
     "Safety", hero("It asks first.<br>You decide.",
                    "Before a risky step DeskPilot shows its own question on your screen. Only your real click answers it, and no answer in 60 seconds means no.") + f"""
<section><div class="glass dialog rise"><h3><span class="chip" style="padding:0;border:0;background:none"><i></i></span> DeskPilot needs your approval</h3>
<p style="color:#fff;font-size:19px;margin-top:14px">Click &quot;Send&quot; in Gmail</p><p>No answer in 60 seconds means no.</p>
<div class="acts"><span class="pillbtn btn quiet">Deny</span><span class="pillbtn btn teal">Allow once</span></div></div></section>
<section><h2 class="rise">Ten kinds of step that ask</h2><div class="glass card rise">{rows(KINDS)}
<p style="margin-top:18px">You choose which kinds are asked with <a href="settings.html">ask_before</a>.</p></div></section>
<section><h2 class="rise">What it never does</h2><div class="grid g2">
{card("Read passwords", "<p>Password fields are never read, and password managers are blocked by default.</p>")}
{card("Get past Windows", "<p>UAC prompts, the lock screen and administrator windows are out of reach.</p>")}
{card("Solve CAPTCHAs", "<p>Those are for you. It stops and says so.</p>")}
{card("Send your data", "<p>No telemetry. The log keeps steps and answers, never typed text or screenshots.</p>")}
</div></section>
<section><div class="glass card warn rise"><h3>A seat belt, not a sandbox</h3>
<p style="color:#fff">Risk is judged by the name and kind of the thing being clicked. Rules like that can miss a vague button or harmful text in an ordinary field. A model can also be fooled by what it reads on screen. Watch what it does, and do not leave it alone with accounts that matter.</p></div></section>
""")

# ---------------------------------------------------------------- help
page("help", "Help | DeskPilot",
     "Fix common DeskPilot problems and find answers to common questions.",
     "Help", hero("Something not<br>working?",
                  "Run this first. It tries everything DeskPilot needs and prints a fix beside each failure.",
                  f'<div class="rise" style="max-width:420px;margin-top:22px">{cmd("deskpilot doctor")}</div>') + docs("help", f"""
<div class="glass card rise">{rows([
    ("The tools do not show in my AI app", "Restart the app after deskpilot connect. It reads its MCP servers only at start."),
    ("&quot;The user took over&quot;", "You touched the mouse or a key while the AI used them. Press Resume in the panel (Ctrl+Alt+D opens it)."),
    ("&quot;The user stopped this session&quot;", "Esc was pressed twice or Stop was used. Choose Start in the tray."),
    ("&quot;The target is covered by ...&quot;", "Another window lies over the place to click. Move it, or close the notification."),
    ("needs_user", "Only you can do that part: a UAC prompt, the lock screen or a CAPTCHA. Do it, then ask the AI to go on."),
    ("A changed setting has no effect", "Run deskpilot stop --daemon, then restart the AI app."),
    ("Text lands in the wrong window", "Typing goes to the window in front. Do not switch windows while the AI types."),
    ("It clicks beside the target in a drawing app", "Ask it to set exact numbers in the app's property fields."),
    ("The remote address stopped working", "A quick tunnel gets a new address at every start. Add the new one, or use a domain of your own."),
], ["What happens", "What to do"])}</div>
<div class="glass card rise"><h3>Questions</h3>{rows([
    ("Does it cost anything?", "It is free for noncommercial use. It runs on the AI app and plan you already have."),
    ("Do I need an API key?", "No. DeskPilot never calls an AI service itself."),
    ("Can I sign in with my Claude or Gemini account?", "No. Those services do not let another program use your subscription through a sign-in. Your AI app starts DeskPilot as a tool instead, and <code>deskpilot connect</code> or the tray menu sets that up in one step."),
    ("Which plan do I need?", "Any plan of an app that supports local MCP servers. Remote access needs one that takes custom connectors."),
    ("Is my screen uploaded?", "Only what the AI asks to see goes to your AI app's own service."),
    ("Why does it feel slow?", "Most of the time is the AI thinking. Set speed to &quot;fast&quot; and ask for the whole job in one message."),
    ("Is there a Mac or Linux version?", "Not yet. Both are planned."),
    ("Does it work with ChatGPT?", "Not tested. Through remote access it should work with any app that follows the same MCP sign-in rules."),
    ("Can others use my remote address?", "No. An address leads to one PC. Everyone runs remote access on their own PC."),
    ("Where are the logs?", "<code>%LOCALAPPDATA%\\DeskPilot\\logs</code>"),
])}</div>
<div class="glass card rise"><h3>Still stuck?</h3><p>Open an issue and paste what deskpilot doctor printed.</p><a class="btn coral" href="{REPO}/issues">Open an issue</a></div>
"""))

# ---------------------------------------------------------------- changelog
page("changelog", "Changelog | DeskPilot", "What is new in each DeskPilot version, and what comes next.",
     "", hero("Changelog", "What is new in each version, and what comes next.") + f"""
<section><div class="stack">
<div class="glass card rise"><h3>0.3.0 <span class="soon">27 December 2026</span></h3><p style="color:#fff">Connect with one click</p>
<ul><li>deskpilot connect, without a name, connects every AI app found on the PC.</li><li>The tray menu has Connect an AI app: a click connects, a tick marks a connected app.</li><li>Gemini CLI and VS Code (Copilot) are new.</li></ul></div>
<div class="glass card rise"><h3>0.2.1 <span class="soon">25 December 2026</span></h3><p style="color:#fff">A smaller panel and an easier install</p>
<ul><li>The panel is half the size and hangs from the top edge of the screen like a notch. Its buttons have smooth edges.</li><li>One line installs the newest release.</li><li>Installing over a copy that an AI app still uses now works.</li></ul></div>
<div class="glass card rise"><h3>0.2.0 <span class="soon">24 December 2026</span></h3><p style="color:#fff">Remote access</p>
<ul><li>deskpilot remote makes DeskPilot a connector for the Claude app on your phone or claude.ai, through a tunnel.</li><li>It is off unless you run it.</li><li>An AI app can pair only after you click Allow on the PC.</li></ul></div>
<div class="glass card rise"><h3>0.1.1 <span class="soon">24 December 2026</span></h3><p style="color:#fff">Status pill and license</p>
<ul><li>A setting to turn the status pill off.</li><li>The PolyForm Noncommercial license.</li></ul></div>
<div class="glass card rise"><h3>Coming next</h3>{rows([("macOS and Linux", "The core does not depend on Windows. Each system needs its own layer for screen capture, input and the overlay."), ("More web clients", "Remote access is tested with Claude. Others should work if they follow the same sign-in rules."), ("Faster lists", "Keep the list of elements up to date from Windows events instead of reading it afresh.")])}</div>
</div></section>
""")

# ---------------------------------------------------------------- license
page("license", "License | DeskPilot", "DeskPilot is source-available under the PolyForm Noncommercial License 1.0.0.",
     "", hero("Free for<br>noncommercial use",
              f'DeskPilot is source-available under the <a href="{REPO}/blob/main/LICENSE.md">PolyForm Noncommercial License 1.0.0</a>. This page is a summary; the license text is what counts.') + f"""
<section><div class="grid g2">
<div class="glass card rise"><h3>You may</h3><ul class="ok"><li>Use, study, change and share it</li><li>Run it for personal use, hobby projects, research and education</li><li>Use it in charities and public institutions</li></ul></div>
<div class="glass card rise"><h3>You may not</h3><ul class="no"><li>Sell it or offer it as a paid service</li><li>Use it inside a business</li><li>Build a commercial product from it</li></ul></div>
<div class="glass card rise"><h3>Commercial use</h3><p>You need a separate license from the copyright holder. Open an issue to ask.</p><a class="btn coral" href="{REPO}/issues">Ask about a license</a></div>
<div class="glass card rise"><h3>Sharing and contributing</h3><p>Keep the license and the copyright notice with it. If you send a change, you agree that it may also be licensed under other terms, including commercial ones.</p></div>
</div></section>
""")

# ---------------------------------------------------------------- 404
page("404", "Not found | DeskPilot", "This page does not exist.",
     "", f"""<header class="hero"><div class="rise" style="display:inline-flex" ><span class="ptr ai" style="position:static">{ARROW}<b>Your AI</b></span></div>
<h1 class="rise" style="margin-top:30px">Nothing to click here</h1><p class="lead rise">This page does not exist, or it has moved.</p>
<div class="cta rise"><a class="btn coral" href="index.html">Go to the home page</a></div></header>""")

Path(__file__).with_name("favicon.svg").write_text(
    LOGO.replace(' aria-hidden="true"', ' xmlns="http://www.w3.org/2000/svg"'), encoding="utf-8")
print("built")

# Troubleshooting

Start with:

```
deskpilot doctor
```

It tries capture, UI Automation, the input hooks, the monitors, the
background process and each AI client, and prints a fix beside every
failure.

| What happens | Why, and what to do |
| --- | --- |
| The client does not show DeskPilot's tools | Restart the client after `deskpilot connect`. Check the entry with `deskpilot connect <client> --print`; the path must point to an existing `deskpilot.exe`. |
| "the user took over. Only the user can resume, from the panel." | You touched the mouse or a key while the AI used them. Press **Resume** in the panel (`Ctrl+Alt+D`). |
| "The user stopped this session." | Esc was pressed twice or Stop was used. Tray, **Start** allows the AI again. |
| "the target is covered by ..." | Another window lies over the place to click. Bring the AI's window forward, or close the notification that covers it. |
| `needs_user` | Something only you may do: a UAC prompt, the lock screen, a window running as administrator, a CAPTCHA. Do it yourself, then ask the AI to continue. |
| A question window keeps appearing | It asks before risky steps. Choose the kinds with `ask_before` in the settings (see [USAGE.md](USAGE.md)). |
| The AI clicks beside the target in a drawing app | Screen pixels are not the app's own units, and images are scaled. Let the AI set exact numbers in the app's property fields instead of trusting a drag. |
| An app's elements are missing | The app exposes little to UI Automation (games, some custom-drawn apps). The AI must work from the image, which is slower and less exact. |
| A changed setting has no effect | Run `deskpilot stop --daemon`. The next use starts with the new settings. The client must reconnect (restart it or its MCP server). |
| Typed text lands in the wrong window | Typing goes to the window in front. Do not switch windows or type while the AI types. |
| The panel or pointer shows up in screenshots | They are hidden from capture on Windows 10 2004 and later. On older builds this is not possible. |

Logs are in `%LOCALAPPDATA%\DeskPilot\logs`. They hold which steps ran and
what you answered, never typed text or screenshots.

## What DeskPilot will not do

- Bypass UAC, the lock screen or windows running as administrator.
- Solve CAPTCHAs or evade anti-cheat.
- Read password fields.
- Open a network port or call a cloud AI service.

## Remote access

| What you see | What to do |
| --- | --- |
| `no tunnel program found` | Install it: `winget install Cloudflare.cloudflared`, then run `deskpilot remote` again. |
| `port 47821 on this PC is in use` | `deskpilot remote` already runs in another window. Otherwise set another `port` under `[remote]` in the settings. |
| The AI app cannot connect, or says the server is unreachable | The window that runs `deskpilot remote` was closed, or the address is an old one. A quick tunnel gets a new address at every start: add the new one. |
| "Pairing is closed" in the browser | New apps can pair only for 15 minutes after the start (`pair_minutes`). Run `deskpilot remote` again. |
| "Too many requests were refused" | Five pairing questions in a row were denied or not answered. Run `deskpilot remote` again. |
| "Another request is waiting" | A pairing question is still open on the PC. Answer it, or wait a minute. |
| No question appears on the PC | The PC is locked, or the question is on another monitor. Unlock the PC and try again. |
| Tools fail with "the user took over" or time out | Somebody pressed a key on the PC, or a risky step waits for a click there. Only the PC's panel can resume or allow. |
| `Wrong address` (error 421) | The tunnel changes the `Host` header. Make it pass the public host name on unchanged. |

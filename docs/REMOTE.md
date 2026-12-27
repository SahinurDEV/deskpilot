# Remote access: use your PC from your phone

`deskpilot remote` lets an AI app that is not on this PC operate it: the
Claude app on your phone, claude.ai in a browser, or Claude Code on a laptop.
It is **off** unless you run that command, and it is the most powerful thing
DeskPilot can do, so read the last section before you use it.

## What you need

- DeskPilot installed on the PC, and the PC switched on, signed in and **not
  locked**. A locked screen cannot be seen or operated by anyone.
- An AI app that takes custom connectors (remote MCP servers). In Claude that
  is part of the paid plans.
- A tunnel program that gives the PC a public HTTPS address. The simplest is
  Cloudflare's free `cloudflared`:

  ```powershell
  winget install Cloudflare.cloudflared
  ```

## Turn it on

In a terminal on the PC:

```powershell
deskpilot remote
```

It prints an address like `https://four-random-words.trycloudflare.com/mcp`
and stays open. The bar at the top of the screen shows an amber dot and says
**Remote on**.

Without a terminal: right-click the DeskPilot icon in the tray and choose
**Use from Claude chat (remote access)**. It turns remote access on, copies
the address and opens Claude's connector page. The same entry, now with a
tick, turns it off.

## Pair your AI app (once per address)

1. In Claude open **Settings > Connectors > Add custom connector**, give it a
   name such as "My PC" and paste the address.
2. Claude opens a page that shows a four-digit code and says "Confirm on your
   PC".
3. On the PC, DeskPilot asks "Remote access" with a code. **If both codes are
   the same, click Allow on the PC.** Only a real click on the PC works; no
   program and no AI can answer for you.
4. The connector is ready. Its tools are the same six as everywhere else.

Now write to Claude from any device signed in to your account: "On my PC,
open Notepad and write a shopping list."

New apps can pair only in the first 15 minutes after `deskpilot remote`
starts (`pair_minutes`). A paired app stays paired for 30 days after its last
use (`token_days`).

## Turn it off

- The tray entry again, if you turned it on there.
- `Ctrl+C` in the terminal that runs `deskpilot remote`, or close it.
- `deskpilot stop --daemon` ends everything, remote access included.
- `deskpilot remote --forget` makes every paired app pair again.

## An address that stays

A quick tunnel gets a new address at every start, and the connector has to be
added again. For an address that stays, run a tunnel of your own to
`http://127.0.0.1:47821` and tell DeskPilot its public address:

```powershell
deskpilot remote --url https://pc.your-domain.example
```

To have it every time, put it into the settings. With `tunnel`, DeskPilot also
starts and ends that cloudflared tunnel for you:

```toml
[remote]
url = "https://pc.your-domain.example"
tunnel = "deskpilot"
```

A tunnel for this is made once, with a domain whose DNS is at Cloudflare:

```powershell
cloudflared tunnel login
cloudflared tunnel create deskpilot
cloudflared tunnel route dns deskpilot pc.your-domain.example
```

`--url` works with a named Cloudflare tunnel on a domain of yours, Tailscale
Funnel, ngrok with a fixed domain, or any reverse proxy that ends HTTPS and
passes the `Host` header on unchanged.

## What is different when you are not at the PC

- **Questions wait for a click on the PC.** With the default settings the AI
  must ask before risky steps (deleting, sending, paying, running programs).
  Nobody is there to click, so after 60 seconds the answer is no. That is
  intended. `ask_before` in the settings decides which kinds are asked.
- **Any key pressed on the PC pauses the AI**, and only the panel's Resume
  button lets it go on. From far away you cannot resume it.
- **A call may take at most about four minutes** in Claude's apps. Long jobs
  are done in several steps anyway.
- You do not see the screen yourself; you see what the AI reports. Ask it to
  describe what it sees when in doubt.

## How it is protected, and what that does not cover

- DeskPilot listens only on the PC itself (`127.0.0.1`). The tunnel program
  is what makes it reachable, and it ends together with `deskpilot remote`.
- Every request needs a token. A token exists only after a pairing that you
  allowed with a real click on the PC (OAuth 2.1 with PKCE). Tokens are kept
  as hashes; `remote.json` in the settings folder holds no secret.
- An app may receive its sign-in answer only at Claude's own address or on
  the computer the browser runs on (`redirects` in the settings).
- After five refused or unanswered pairing requests in a row, and after the
  pairing time, nobody can ask again until you restart it.

What you should know:

- **Whoever is paired can see your screen and use your mouse and keyboard.**
  That is the Claude account you paired, on every device signed in to it.
  Protect that account like the PC itself.
- **Never click Allow on a pairing question you did not start yourself.**
  Someone who learned the address could ask to pair their own app; the code
  on *your* browser page is what tells your request from theirs.
- Screenshots and screen text travel through the tunnel provider and to the
  AI provider. With a quick tunnel that is Cloudflare, under its terms.
- The usual limits still apply: risk detection is a set of rules and can miss
  things. This is not a perfect sandbox, and from far away you are not
  watching. Do not leave banking, mail or admin tools open on the PC.

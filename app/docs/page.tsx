import { Card, PageHead, Rows } from "@/components/Bits";
import { Cmd } from "@/components/Cmd";
import { meta } from "@/lib/site";

export const metadata = meta(
  "/docs/",
  "Using DeskPilot",
  "How to ask your AI app to work on your PC, what you see on screen, how to stop or pause it, every setting, and the six MCP tools.",
);

const CONFIG = `[motion]
speed = "normal"

[safety]
work_alongside = true
hold_mouse = false
ask_before = ["delete", "send", "pay", "run", "system", "terminal",
              "unsaved", "credentials", "files", "unsure"]

[panel]
pill = true
size = 0

[privacy]
blocked_apps = ["keepassxc", "1password"]   # an example; more are blocked by default`;

export default function Docs() {
  return (
    <>
      <PageHead title="Using DeskPilot" lead="You do not run it yourself. Ask your AI app in plain words and it starts by itself." />
      <div className="doc">
        <Card title="What to ask">
          <Cmd>Open Notepad, write a shopping list with five things and save it on the Desktop.</Cmd>
          <Cmd>Search Google for &quot;Rust MCP&quot; in Chrome and tell me the first three results.</Cmd>
          <Cmd>Show me where the Wi-Fi setting is. Do not click anything, only point at it.</Cmd>
          <p>Say which app you mean, and ask for the whole job at once. It can send many steps in one go.</p>
        </Card>
        <Card title="What you see">
          <Rows
            rows={[
              ["The bar", "A rounded capsule floating at the top of the screen. Small and saying Ready while nothing goes on; dark with the current step and a round Stop button while the AI works."],
              ["The field", "Click the bar or press Ctrl+Alt+D and it opens for typing. Enter sends your words to the AI that is at work. If there is none, DeskPilot starts the Claude Code on this PC with them, on your own plan. Esc closes the field."],
              ["A blue border", "Around the screen while the AI is working."],
              ["A dark pointer with a white rim", "The AI's own pointer. Yours stays yours."],
              ["The approval card", "Drops under the bar before a risky step. Only your real click answers it."],
              ["The tray icon", "Start, Pause, Stop, Connect an AI app, Use from Claude chat, Settings, Quit. The bar and the icon are there while DeskPilot runs: from when an AI app uses it until 10 minutes after the last one has gone."],
            ]}
          />
        </Card>
        <Card title="Speaking instead of typing">
          <p>
            Press <b>Ctrl+Alt+V</b> or the microphone button in the bar and say what you want. When you pause for about two seconds it is sent,
            in the same way as text that you type.
          </p>
          <p>
            DeskPilot listens through the speech recognition that is part of Windows. With <b>Settings &gt; Privacy &amp; security &gt; Speech &gt;
            Online speech recognition</b> turned on, your words appear right in the bar. While it is off, Windows&apos; voice typing window opens
            instead.
          </p>
        </Card>
        <Card title="Stopping and pausing">
          <Rows
            rows={[
              ["Press Esc twice", "The session ends at once. Held keys and buttons are released."],
              ["Stop in the bar or tray", "The same."],
              ["Pause in the tray", "The AI waits until you press Resume."],
              ["Allow again in the bar", "Allows the AI again after a stop."],
            ]}
          />
        </Card>
        <Card title="Working at the same time">
          <p>
            Clicks on buttons, links and menus work even when the AI&apos;s window is behind yours. Drags, scrolling and typing need the real mouse
            or keyboard for a moment. If you touch them during such a step, the AI pauses; press Resume to let it go on.
          </p>
          <p>
            <b>Typing goes to the window in front, so do not type while the AI types.</b>
          </p>
        </Card>

        <h2 id="settings">Settings</h2>
        <Card title="%APPDATA%\DeskPilot\config.toml">
          <p>
            Open it from the tray icon. After a change, run <code>deskpilot stop --daemon</code> and the next use picks it up.
          </p>
          <pre>{CONFIG}</pre>
          <Rows
            rows={[
              ["speed", "\"fast\" makes the pointer and typing four times quicker. \"slow\" makes them easy to follow."],
              ["work_alongside", "You keep working in another window. Set it to false and any touch of yours pauses the AI."],
              ["hold_mouse", "true: moving your mouse never pauses the AI, also not during a drag."],
              ["ask_before", "The kinds of step that ask first: delete, send, pay, run, system, terminal, unsaved, credentials, files, unsure."],
              ["pill", "The small bar while nothing goes on. Turn it off if it is in your way."],
              ["size", "How large the bar and the approval card are, in percent. 0 fits them to the screen."],
              ["runner", "\"claude\": text in the bar starts Claude Code when no AI is waiting. \"off\": it waits for the next AI."],
              ["blocked_apps", "Apps the AI may neither see nor use. Password managers and banking apps are blocked by default."],
            ]}
          />
        </Card>

        <h2 id="tools">Tools and commands</h2>
        <Card title="The six tools your AI gets">
          <Rows
            rows={[
              ["observe", "Returns the screen as a list of elements, an image, or only what changed."],
              ["act", "Runs 1 to 40 steps and returns the new screen. It stops at the first step that fails and says why."],
              ["annotate", "Draws circles, boxes, arrows and labels on your screen."],
              ["next_instruction", "Waits for text you type or speak into the bar."],
              ["session", "Reports the state or stops. No tool can approve a question or resume after you took over."],
              ["clipboard", "Reads or sets the clipboard text."],
            ]}
          />
        </Card>
        <Card title="Commands">
          <Rows
            rows={[
              [<code key="a">deskpilot connect</code>, "Connects every AI app found on this PC. Name one to connect only that app; --list shows what was found."],
              [<code key="b">deskpilot doctor</code>, "Checks this PC and prints a fix for each failure."],
              [<code key="c">deskpilot pause</code>, "Makes the AI wait. Only the Resume button lets it go on."],
              [<code key="d">deskpilot stop</code>, "Ends the AI's session. With --daemon it also closes DeskPilot."],
              [<code key="e">deskpilot remote</code>, "Turns on remote access until you press Ctrl+C. The tray menu does the same without a terminal."],
            ]}
          />
        </Card>
      </div>
    </>
  );
}

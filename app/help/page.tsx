import Link from "next/link";
import { Card, PageHead, Rows } from "@/components/Bits";
import { Cmd } from "@/components/Cmd";
import { meta } from "@/lib/site";

export const metadata = meta("/help/", "Help", "Fix common DeskPilot problems and find answers to common questions.");

export default function Help() {
  return (
    <>
      <PageHead
        title={
          <>
            Something not
            <br />
            working?
          </>
        }
        lead="Run this first. It tries everything DeskPilot needs and prints a fix beside each failure."
      >
        <div className="head-cmd">
          <Cmd>deskpilot doctor</Cmd>
        </div>
      </PageHead>
      <div className="doc">
        <Card>
          <Rows
            head={["What happens", "What to do"]}
            rows={[
              ["The tools do not show in my AI app", "Restart the app after deskpilot connect. It reads its MCP servers only at start."],
              ["\"The user took over\"", "You touched the mouse or a key while the AI used them. Press Resume in the bar."],
              ["\"The user stopped this session\"", "Esc was pressed twice or Stop was used. Press Allow again in the bar, or Start in the tray."],
              ["\"The target is covered by ...\"", "Another window lies over the place to click. Move it, or close the notification."],
              ["needs_user", "Only you can do that part: a UAC prompt, the lock screen or a CAPTCHA. Do it, then ask the AI to go on."],
              ["A changed setting has no effect", "Run deskpilot stop --daemon, then restart the AI app."],
              ["The microphone opens a separate window", "Turn on Settings > Privacy & security > Speech > Online speech recognition in Windows. Then your words appear in the bar."],
              ["There is no bar and no tray icon", "DeskPilot closes 10 minutes after the last AI app has gone. Use it from your AI app, or run deskpilot doctor, and it is back. idle_exit_secs = 0 under [daemon] keeps it running."],
              ["Claude says it could not register or connect", "Remote access was off. Turn it on in the tray menu, wait for the message that it is on, and connect again."],
              ["The bar is too large or too small", "Set size under [panel] in the settings, in percent."],
              ["Text lands in the wrong window", "Typing goes to the window in front. Do not switch windows while the AI types."],
              ["The remote address stopped working", "A quick tunnel gets a new address at every start. Add the new one, or use a domain of your own."],
            ]}
          />
        </Card>
        <Card title="Questions">
          <Rows
            rows={[
              ["Does it cost anything?", "It is free for noncommercial use. It runs on the AI app and plan you already have."],
              ["Do I need an API key?", "No. DeskPilot never calls an AI service itself."],
              ["Can I sign in with my Claude or Gemini account?", "No. Those services do not let another program use your subscription through a sign-in. Your AI app starts DeskPilot as a tool instead, and deskpilot connect or the tray menu sets that up in one step."],
              ["Which plan do I need?", "Any plan of an app that supports local MCP servers. Remote access needs one that takes custom connectors."],
              ["Is my screen uploaded?", "Only what the AI asks to see goes to your AI app's own service."],
              ["Why does it feel slow?", "Most of the time is the AI thinking. Set speed to \"fast\" and ask for the whole job in one message."],
              ["Is there a Mac or Linux version?", "Not yet. Both are planned."],
              ["Where are the logs?", <code key="l">%LOCALAPPDATA%\DeskPilot\logs</code>],
            ]}
          />
        </Card>
        <Card title="Still stuck?">
          <p>Tell us what happened. The form writes a tidy GitHub issue for you.</p>
          <p>
            <Link className="btn dark" href="/report/">
              Report a problem
            </Link>
          </p>
        </Card>
      </div>
    </>
  );
}

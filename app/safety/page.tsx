import Link from "next/link";
import { Card, PageHead, Rows } from "@/components/Bits";
import { meta } from "@/lib/site";

export const metadata = meta(
  "/safety/",
  "Safety",
  "DeskPilot asks before risky steps, never reads passwords, and stops when you press Esc twice. What it does and does not protect.",
);

export default function Safety() {
  return (
    <>
      <PageHead
        title={
          <>
            It asks first.
            <br />
            You decide.
          </>
        }
        lead="Before a risky step DeskPilot shows its own question on your screen. Only your real click answers it, and no answer in 60 seconds means no."
      />
      <div className="doc">
        <Card title="Ten kinds of step that can ask">
          <Rows
            rows={[
              ["delete", "Delete, Discard, Empty Recycle Bin"],
              ["send", "Send, Post, Publish, Share"],
              ["pay", "Buy, Pay, Order, Subscribe"],
              ["run", "Install, Run, opening a program file"],
              ["system", "Windows settings and permissions"],
              ["terminal", "Typing into a terminal or the Run box"],
              ["unsaved", "Closing a window with unsaved work"],
              ["credentials", "A password field, Sign in"],
              ["files", "Moving files in Explorer"],
              ["unsure", "A click it cannot judge by name"],
            ]}
          />
          <p>
            You choose which kinds are asked with <Link href="/docs/#settings">ask_before</Link>.
          </p>
        </Card>
        <div className="grid g2">
          <Card title="You can always stop it">
            <p>Press Esc twice, or the round button in the bar. Held keys and mouse buttons are released at once.</p>
          </Card>
          <Card title="It never reads passwords">
            <p>Password fields are never read, and password managers and banking apps are blocked by default.</p>
          </Card>
          <Card title="It does not get past Windows">
            <p>UAC prompts, the lock screen and administrator windows are out of reach. It stops and says that only you can do that part.</p>
          </Card>
          <Card title="It does not solve CAPTCHAs">
            <p>Those are for you. It stops and says so.</p>
          </Card>
          <Card title="It does not send your data">
            <p>No telemetry. The log keeps steps and answers, never typed text or screenshots.</p>
          </Card>
          <Card title="The screen is not a command">
            <p>Text on the screen may be written to trick an AI. DeskPilot marks everything it reads from the screen as untrusted.</p>
          </Card>
        </div>
        <Card title="A seat belt, not a sandbox" tone="warn">
          <p>
            Risk is judged by the name and kind of the thing being clicked. Rules like that can miss a vague button or harmful text in an ordinary
            field. A model can also be fooled by what it reads on screen. Watch what it does, and do not leave it alone with things you cannot
            afford to lose.
          </p>
        </Card>
      </div>
    </>
  );
}

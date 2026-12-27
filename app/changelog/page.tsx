import { Card, PageHead } from "@/components/Bits";
import { meta } from "@/lib/site";

export const metadata = meta("/changelog/", "Changelog", "What is new in each DeskPilot version, and what comes next.");

const VERSIONS: [string, string, string, string[]][] = [
  ["0.5.0", "27 December 2026", "Write in the bar, use it from any chat", [
    "Text in the bar starts the Claude Code on your PC when no AI is waiting for it. The answer comes as a notification.",
    "Remote access is one entry in the tray menu: it copies the address and opens Claude's connector page.",
    "An address of your own can be kept in the settings, and DeskPilot starts and ends its cloudflared tunnel.",
    "Text typed fast into Notepad on Windows 11 and similar programs comes out right far more often.",
  ]],
  ["0.4.3", "27 December 2026", "A new look", [
    "The pill and the panel are now one rounded bar floating at the top of the screen.",
    "The approval question is a dark card under the bar, with a countdown.",
    "The microphone button listens through Windows' own speech recognition, so your words appear in the bar.",
    "The bar and the card fit the size of the screen; a new setting, size, fixes it by hand.",
    "A new icon.",
  ]],
  ["0.3.1", "27 December 2026", "Connect with one click", [
    "deskpilot connect, without a name, connects every AI app found on the PC.",
    "The tray menu has Connect an AI app: a click connects, a tick marks a connected app.",
    "Gemini CLI and VS Code (Copilot) are new.",
  ]],
  ["0.2.1", "25 December 2026", "An easier install", ["One line installs the newest release.", "Installing over a copy that an AI app still uses now works."]],
  ["0.2.0", "24 December 2026", "Remote access", [
    "deskpilot remote makes DeskPilot a connector for the Claude app on your phone or claude.ai, through a tunnel.",
    "It is off unless you run it.",
    "An AI app can pair only after you click Allow on the PC.",
  ]],
  ["0.1.1", "24 December 2026", "First public release", ["The PolyForm Noncommercial license.", "A setting to turn the status sign off."]],
];

export default function Changelog() {
  return (
    <>
      <PageHead title="Changelog" lead="What is new in each version, and what comes next." />
      <div className="doc">
        {VERSIONS.map(([version, date, title, items]) => (
          <Card key={version} title={<>{version} <small>{date}</small></>}>
            <p>
              <b>{title}</b>
            </p>
            <ul>
              {items.map((item) => (
                <li key={item}>{item}</li>
              ))}
            </ul>
          </Card>
        ))}
        <Card title="Coming next">
          <ul>
            <li>macOS and Linux. The core does not depend on Windows; each system needs its own layer for screen capture, input and the bar.</li>
            <li>A line of text on the screen that says what the AI is about to do.</li>
          </ul>
        </Card>
      </div>
    </>
  );
}

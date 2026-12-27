import Link from "next/link";
import { Card } from "@/components/Bits";
import { Cmd } from "@/components/Cmd";
import { Hero } from "@/components/Hero";
import { Mic, Pointer, Wave } from "@/components/Mark";
import { ONE_LINE, REPO, SITE, VERSION, ZIP, meta } from "@/lib/site";

export const metadata = {
  ...meta(
    "/",
    "DeskPilot: let your AI app work on your Windows PC",
    "DeskPilot lets Claude, Cursor, Codex, Gemini CLI and VS Code see and use your Windows PC through MCP. It has its own pointer, asks before deleting, and needs no API key.",
  ),
  title: { absolute: "DeskPilot: let your AI app work on your Windows PC" },
};

const APPS = ["Claude Desktop", "Claude Code", "Cursor", "Codex", "Gemini CLI", "VS Code (Copilot)"];

const FAQ: [string, string][] = [
  ["Does it cost anything?", "It is free for noncommercial use. It runs on the AI app and plan you already have."],
  ["Do I need an API key?", "No. DeskPilot never calls an AI service itself. Your AI app starts it as a tool."],
  ["Is my screen uploaded?", "Only what the AI asks to see goes to your AI app's own service. DeskPilot has no telemetry."],
  ["Can I keep working while the AI works?", "Yes. The AI has its own pointer and clicks buttons, links and menus without taking your mouse."],
  ["Is there a Mac or Linux version?", "Not yet. Both are planned."],
];

const jsonLd = [
  {
    "@context": "https://schema.org",
    "@type": "SoftwareApplication",
    name: "DeskPilot",
    operatingSystem: "Windows 10, Windows 11",
    applicationCategory: "UtilitiesApplication",
    softwareVersion: VERSION,
    description:
      "A local MCP server that lets AI apps such as Claude, Cursor, Codex and Gemini CLI see and use a Windows PC, with the user's approval before risky steps.",
    url: `${SITE}/`,
    downloadUrl: ZIP,
    offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
  },
  {
    "@context": "https://schema.org",
    "@type": "FAQPage",
    mainEntity: FAQ.map(([q, a]) => ({
      "@type": "Question",
      name: q,
      acceptedAnswer: { "@type": "Answer", text: a },
    })),
  },
];

export default function Home() {
  return (
    <>
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: JSON.stringify(jsonLd) }} />

      <section className="hero">
        <p className="eyebrow">
          <i /> Version {VERSION} for Windows 10 and 11
        </p>
        <h1>
          Your AI app,
          <br />
          working on your PC.
        </h1>
        <p className="lead">
          DeskPilot gives Claude, Cursor, Codex and other AI apps eyes and hands on Windows. You say what you want, watch it happen, and stay in
          charge.
        </p>
        <p className="cta">
          <a className="btn dark" href={ZIP}>
            Download for Windows
          </a>
          <Link className="btn glass" href="/docs/">
            See how it works
          </Link>
        </p>
        <p className="under">Free for noncommercial use. No API key. No account.</p>
        <Hero />
      </section>

      <section className="strip" aria-label="Works with">
        <p>Works with the AI app you already have</p>
        <ul>
          {APPS.map((app) => (
            <li key={app}>{app}</li>
          ))}
        </ul>
      </section>

      <section className="band">
        <h2>One small bar. That is the whole interface.</h2>
        <p className="sub">It floats at the top of your screen, shows what the AI is doing, and takes your next instruction.</p>
        <div className="grid g3">
          <Card title="Type or speak">
            <div className="demo sky">
              <div className="bar light mini">
                <span className="bar-text">Listening…</span>
                <Wave bars={[8, 16, 22, 14, 20, 10, 6]} />
                <span className="mic on">
                  <Mic />
                </span>
              </div>
            </div>
            <p>Click the bar and type, or press Ctrl+Alt+V and say it. If no AI is waiting, DeskPilot starts the Claude Code on your PC with it.</p>
          </Card>
          <Card title="See every step">
            <div className="demo sky">
              <div className="bar dark mini">
                <span className="bar-text">Saving report.pdf</span>
                <Wave />
                <span className="stop">
                  <i />
                </span>
              </div>
            </div>
            <p>While the AI works the bar names the current step. The round button, or Esc twice, stops it at once.</p>
          </Card>
          <Card title="Take over any time">
            <div className="demo sky">
              <div className="bar dark mini">
                <span className="dot amber" />
                <span className="bar-text">Paused by you</span>
                <span className="chip-btn">Resume</span>
              </div>
            </div>
            <p>Pause it, do something yourself, and let it go on with Resume. Only your own click resumes it.</p>
          </Card>
        </div>
      </section>

      <section className="band">
        <h2>Built to work beside you</h2>
        <div className="grid g3">
          <Card title="Its own pointer">
            <div className="demo sky center">
              <span className="glow">
                <Pointer size={44} />
              </span>
            </div>
            <p>The AI moves a pointer of its own, so you always see where it is. Your mouse stays yours and you can keep working.</p>
          </Card>
          <Card title="Shows you where">
            <div className="demo sky center">
              <span className="circled">Wi-Fi</span>
              <span className="note">It is here</span>
            </div>
            <p>Ask where a setting is and tell it not to click. It circles the place on your screen and labels it.</p>
          </Card>
          <Card title="From your phone">
            <div className="demo sky center">
              <div className="bubbles">
                <span className="me">On my PC, export the report as PDF.</span>
                <span>Done. It is on the Desktop.</span>
              </div>
            </div>
            <p>
              Turn on <Link href="/remote/">remote access</Link> and use your PC from the Claude app on your phone. Pairing needs a click on the
              PC.
            </p>
          </Card>
        </div>
      </section>

      <section className="night">
        <div className="night-in">
          <div>
            <h2>It asks first. You decide.</h2>
            <p>
              Before a risky step, such as deleting or sending, DeskPilot shows its own question on your screen. Only your real click answers it, and no answer in 60
              seconds means no.
            </p>
            <ul className="ticks">
              <li>The AI cannot press Allow. Injected clicks are rejected.</li>
              <li>Password fields are never read, and password managers are blocked.</li>
              <li>No telemetry. Nothing leaves your PC except what your AI app asks to see.</li>
              <li>You choose which kinds of step ask: sending, paying, installing and more.</li>
            </ul>
            <p className="quiet">
              It is a seat belt, not a sandbox: risk is judged by rules that can miss things. <Link href="/safety/">Read what it does and does not protect.</Link>
            </p>
          </div>
          <div className="ask-card show">
            <div className="ask-head">
              <span className="badge">
                <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round">
                  <path d="M4 7h16M10 4h4M6.5 7l.900 12.500h9.200L17.5 7M10 11v5M14 11v5" />
                </svg>
              </span>
              <span>
                <b>Delete 3 files?</b>
                <small>Claude · File Explorer</small>
              </span>
              <span className="ring">42</span>
            </div>
            <div className="ask-box">
              <b>Move to the Recycle Bin</b>
              <span>Q3-report-old.docx</span>
              <span>notes-draft.txt</span>
              <span>screenshot-12.png</span>
            </div>
            <div className="ask-acts">
              <span>Deny</span>
              <span className="yes">Allow once</span>
            </div>
            <small className="ask-note">No answer in 60 seconds means Deny. The AI cannot press these.</small>
          </div>
        </div>
      </section>

      <section className="band" id="start">
        <h2>Ready in three steps</h2>
        <div className="grid g3 steps">
          <Card title="1. Install">
            <p>Paste one line into a terminal. No administrator rights and no developer tools.</p>
            <Cmd>{ONE_LINE}</Cmd>
          </Card>
          <Card title="2. Connect">
            <p>One command finds the AI apps on your PC and connects each one. Or use the tray menu.</p>
            <Cmd>deskpilot connect</Cmd>
          </Card>
          <Card title="3. Ask">
            <p>Restart your AI app and say what you want, in plain words.</p>
            <Cmd>Open Notepad and write a shopping list.</Cmd>
          </Card>
        </div>
        <p className="cta center">
          <Link className="btn dark" href="/install/">
            Full install guide
          </Link>
        </p>
      </section>

      <section className="band narrow">
        <h2>Questions</h2>
        <div className="faq">
          {FAQ.map(([q, a]) => (
            <details key={q}>
              <summary>{q}</summary>
              <p>{a}</p>
            </details>
          ))}
        </div>
        <p className="center">
          <Link href="/help/">More questions and fixes</Link>
        </p>
      </section>

      <section className="final">
        <h2>Give your AI a desk to work at.</h2>
        <p className="cta center">
          <a className="btn dark" href={ZIP}>
            Download for Windows
          </a>
          <a className="btn glass" href={REPO}>
            View on GitHub
          </a>
        </p>
        <p className="under">macOS and Linux are planned.</p>
      </section>
    </>
  );
}

import Link from "next/link";
import { REPO } from "@/lib/site";
import { Mark } from "./Mark";

export function Footer() {
  return (
    <footer className="foot">
      <div className="foot-in">
        <div>
          <Link href="/" className="brand">
            <Mark size={24} /> <span>DeskPilot</span>
          </Link>
          <p>Lets the AI app you already use work on your Windows PC, while you watch and stay in charge.</p>
        </div>
        <nav aria-label="Product">
          <b>Product</b>
          <Link href="/install/">Install</Link>
          <Link href="/remote/">Remote access</Link>
          <Link href="/safety/">Safety</Link>
          <Link href="/changelog/">Changelog</Link>
        </nav>
        <nav aria-label="Help">
          <b>Help</b>
          <Link href="/docs/">Docs</Link>
          <Link href="/help/">Troubleshooting</Link>
          <a href={`${REPO}/issues`}>Report a problem</a>
        </nav>
        <nav aria-label="Project">
          <b>Project</b>
          <a href={REPO}>GitHub</a>
          <Link href="/license/">License</Link>
        </nav>
      </div>
      <p className="fine">Free for noncommercial use. DeskPilot is not affiliated with Anthropic, OpenAI, Google, Microsoft or Cursor.</p>
    </footer>
  );
}

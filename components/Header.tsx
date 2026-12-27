import Link from "next/link";
import { NAV, REPO } from "@/lib/site";
import { Mark } from "./Mark";

export function Header() {
  return (
    <header className="top">
      <div className="top-in">
        <Link href="/" className="brand" aria-label="DeskPilot, home">
          <Mark /> <span>DeskPilot</span>
        </Link>
        <nav className="nav" aria-label="Main">
          {NAV.map((item) => (
            <Link key={item.href} href={item.href}>
              {item.label}
            </Link>
          ))}
        </nav>
        <div className="top-end">
          <a className="ghost-link" href={REPO}>
            GitHub
          </a>
          <Link className="btn dark small" href="/install/">
            Download
          </Link>
        </div>
        <details className="menu">
          <summary aria-label="Menu">
            <span />
            <span />
          </summary>
          <div className="menu-list">
            {NAV.map((item) => (
              <Link key={item.href} href={item.href}>
                {item.label}
              </Link>
            ))}
            <Link href="/changelog/">Changelog</Link>
            <a href={REPO}>GitHub</a>
          </div>
        </details>
      </div>
    </header>
  );
}

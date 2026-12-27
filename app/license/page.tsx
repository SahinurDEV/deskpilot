import { Card, PageHead } from "@/components/Bits";
import { REPO, meta } from "@/lib/site";

export const metadata = meta("/license/", "License", "DeskPilot is source-available under the PolyForm Noncommercial License 1.0.0.");

export default function License() {
  return (
    <>
      <PageHead
        title={
          <>
            Free for
            <br />
            noncommercial use
          </>
        }
        lead={
          <>
            DeskPilot is source-available under the <a href={`${REPO}/blob/main/LICENSE.md`}>PolyForm Noncommercial License 1.0.0</a>. This page
            is a summary; the license text is what counts.
          </>
        }
      />
      <div className="doc">
        <div className="grid g2">
          <Card title="You may">
            <ul>
              <li>Use, study, change and share it</li>
              <li>Run it for personal use, hobby projects, research and education</li>
              <li>Use it in charities and public institutions</li>
            </ul>
          </Card>
          <Card title="You may not">
            <ul>
              <li>Sell it or offer it as a paid service</li>
              <li>Use it inside a business</li>
              <li>Build a commercial product from it</li>
            </ul>
          </Card>
          <Card title="Commercial use">
            <p>You need a separate license from the copyright holder. Open an issue to ask.</p>
            <p>
              <a className="btn dark" href={`${REPO}/issues`}>
                Ask about a license
              </a>
            </p>
          </Card>
          <Card title="Sharing and contributing">
            <p>Keep the license and the copyright notice with it. If you send a change, you agree that it may also be licensed under other terms, including commercial ones.</p>
          </Card>
        </div>
      </div>
    </>
  );
}

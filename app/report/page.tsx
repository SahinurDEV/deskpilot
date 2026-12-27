import Link from "next/link";
import { Card, PageHead } from "@/components/Bits";
import { ReportForm } from "@/components/ReportForm";
import { REPO, meta } from "@/lib/site";

export const metadata = meta("/report/", "Report a problem", "Tell us what does not work in DeskPilot, or what it should do. The form writes a tidy GitHub issue for you.");

export default function Report() {
  return (
    <>
      <PageHead
        title="Report a problem"
        lead="Fill this in and GitHub opens with a tidy issue, ready to send. You look it over there and press Create."
      />
      <div className="doc">
        <Card>
          <ReportForm />
        </Card>
        <Card title="Issues are public" tone="warn">
          <p>
            Anyone can read them. Leave out passwords, names and anything private on your screen. User names in Windows paths and email
            addresses are taken out for you, but look once more before you press Create. This site stores nothing.
          </p>
        </Card>
        <Card title="Good to know">
          <p>
            You need a free GitHub account; answers come there. Many problems are solved on the <Link href="/help/">help page</Link>, and
            someone may have reported yours <a href={`${REPO}/issues`}>already</a>.
          </p>
        </Card>
      </div>
    </>
  );
}

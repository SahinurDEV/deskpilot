import { Card, PageHead, Rows, Step } from "@/components/Bits";
import { Cmd } from "@/components/Cmd";
import { meta } from "@/lib/site";

export const metadata = meta(
  "/remote/",
  "Remote access",
  "Use your PC from the Claude app on your phone: DeskPilot as a custom connector, paired with a click on the PC.",
);

export default function Remote() {
  return (
    <>
      <PageHead
        title={
          <>
            Use your PC
            <br />
            from your phone
          </>
        }
        lead="Turn on remote access and DeskPilot becomes a connector for the Claude app on your phone, or claude.ai in any browser."
      />
      <div className="doc">
        <Card title="One command">
          <Cmd>deskpilot remote</Cmd>
          <p>
            Off unless you run this command. It needs <code>cloudflared</code>, a free tunnel program:
          </p>
          <Cmd>winget install Cloudflare.cloudflared</Cmd>
          <p>Each person runs it on their own PC and gets their own address. Nothing passes through a server of this project.</p>
        </Card>
        <Card title="Pair once, with a click on the PC">
          <Step n={1} title="Start it">
            <p>Run deskpilot remote. It prints an address that ends in /mcp. The bar shows an amber dot: Remote on.</p>
          </Step>
          <Step n={2} title="Add the address">
            <p>In Claude: Settings, Connectors, Add custom connector. Paste the address, then press Connect.</p>
          </Step>
          <Step n={3} title="Compare the codes">
            <p>The browser and the PC each show four digits. If they are the same, click Allow on the PC. No program can click it for you.</p>
          </Step>
        </Card>
        <Card title="An address that stays">
          <p>
            The quick way gives a new address at every start. With a domain whose DNS is at Cloudflare (the free plan is enough), add a public
            hostname to a tunnel that points to <code>http://127.0.0.1:47821</code>, then run:
          </p>
          <Cmd>deskpilot remote --url https://pc.your-domain.example</Cmd>
          <p>No server or VPS is needed, and you pair only once.</p>
        </Card>
        <Card title="What changes when you are away">
          <Rows
            rows={[
              ["Questions wait for a click on the PC", "Nobody there means the answer is no after 60 seconds. Risky steps do not go through."],
              ["Any key pressed on the PC pauses the AI", "Only the bar on the PC can resume it."],
              ["The PC must be on, signed in and unlocked", "DeskPilot cannot get past the lock screen."],
            ]}
          />
        </Card>
        <Card title="Know this before you turn it on" tone="warn">
          <p>
            Whoever is paired can see your screen and use your mouse and keyboard. Protect that Claude account like the PC itself, and never click
            Allow on a question you did not start. Screenshots and screen text travel through the tunnel provider and your AI app&apos;s service.
          </p>
        </Card>
        <Card title="To turn it off">
          <p>Press Ctrl+C in that terminal. To make every app pair again, run:</p>
          <Cmd>deskpilot remote --forget</Cmd>
        </Card>
      </div>
    </>
  );
}

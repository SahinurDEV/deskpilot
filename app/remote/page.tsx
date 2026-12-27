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
        <Card title="One click in the tray">
          <p>
            Remote access needs <code>cloudflared</code>, a free tunnel program. Install it once:
          </p>
          <Cmd>winget install Cloudflare.cloudflared</Cmd>
          <p>
            Then right-click the DeskPilot icon in the tray and choose <b>Use from Claude chat (remote access)</b>. The same entry, now with a
            tick, turns it off. You need no domain and no Cloudflare account.
          </p>
          <p>In a terminal, this does the same:</p>
          <Cmd>deskpilot remote</Cmd>
          <p>Each person runs it on their own PC and gets their own address. Nothing passes through a server of this project.</p>
        </Card>
        <Card title="Pair once, with a click on the PC">
          <Step n={1} title="Turn it on">
            <p>Wait for the message that remote access is on. The address, which ends in /mcp, is copied and Claude&apos;s connector page opens.</p>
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
            The quick way gives a new address at every start, and the connector has to be added again. With a domain whose DNS is at Cloudflare
            (the free plan is enough) you pair only once. Make a tunnel, with your own address:
          </p>
          <Cmd>cloudflared tunnel login</Cmd>
          <Cmd>cloudflared tunnel create deskpilot</Cmd>
          <Cmd>cloudflared tunnel route dns deskpilot pc.your-domain.example</Cmd>
          <p>Then put it into the settings (tray icon, Settings). DeskPilot starts and ends the tunnel for you:</p>
          <pre>{'[remote]\nurl = "https://pc.your-domain.example"\ntunnel = "deskpilot"'}</pre>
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
          <p>Choose the tray entry again, or press Ctrl+C in the terminal that runs it. To make every app pair again, run:</p>
          <Cmd>deskpilot remote --forget</Cmd>
        </Card>
      </div>
    </>
  );
}

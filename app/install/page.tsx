import { Card, PageHead, Rows, Step } from "@/components/Bits";
import { Cmd } from "@/components/Cmd";
import { CURSOR, ONE_LINE, REPO, ZIP, meta } from "@/lib/site";

export const metadata = meta("/install/", "Install", "Install DeskPilot on Windows 10 or 11 with one line, or download the zip, then connect your AI app.");

export default function Install() {
  return (
    <>
      <PageHead title="Install DeskPilot" lead="One line and no developer tools. You need Windows 10 version 2004 or later, or Windows 11, 64-bit." />
      <div className="doc">
        <Card title="The short way">
          <p>
            Press <b>Win+X</b>, choose <b>Terminal</b>, paste this line and press Enter. It downloads the newest release, installs it and checks
            your PC. No administrator rights needed.
          </p>
          <Cmd>{ONE_LINE}</Cmd>
          <p>
            At the end you should see <b>No failures.</b> A line that says FAIL has its fix beside it.
          </p>
        </Card>
        <Card title="Or download it">
          <p>
            <a className="btn dark" href={ZIP}>
              Download for Windows
            </a>
          </p>
          <p>
            deskpilot-windows-x64.zip, from <a href={`${REPO}/releases/latest`}>GitHub Releases</a>. macOS and Linux are coming.
          </p>
          <Step n={1} title="Unpack the zip">
            <p>Right-click it and choose Extract All. In the new folder, right-click an empty place and choose Open in Terminal.</p>
          </Step>
          <Step n={2} title="Run the installer">
            <Cmd>powershell -ExecutionPolicy Bypass -File install.ps1</Cmd>
          </Step>
        </Card>
        <Card title="Then connect your AI app">
          <p>
            Close the terminal, open a new one and run this. It finds the AI apps on your PC (Claude Desktop, Claude Code, Cursor, Codex, Gemini
            CLI, VS Code) and connects each one. It backs up each app&apos;s settings and adds one entry.
          </p>
          <Cmd>deskpilot connect</Cmd>
          <p>
            <b>Without a terminal:</b> right-click the DeskPilot icon in the tray, choose <b>Connect an AI app</b> and click your app. A tick marks
            an app that is already connected.
          </p>
          <p>In Cursor you can also add it with a click, once DeskPilot is installed:</p>
          <p>
            <a className="btn line" href={CURSOR}>
              Add to Cursor
            </a>
          </p>
          <p>Restart the app and ask:</p>
          <Cmd>Use deskpilot to tell me which windows are open.</Cmd>
          <p>
            A small bar at the top of the screen says <b>Ready</b> once DeskPilot runs. While the AI works, the bar turns dark and names the
            current step, and a thin blue border surrounds the screen.
          </p>
        </Card>
        <div className="grid g2">
          <Card title="If Windows warns you">
            <p>
              Windows may show &quot;Windows protected your PC&quot; for a program it has not seen before. If you trust where you downloaded it,
              choose More info, then Run anyway.
            </p>
          </Card>
          <Card title="To remove it">
            <p>
              Run uninstall.ps1 from the unpacked folder, then delete the deskpilot entry from your AI app&apos;s MCP settings or restore the
              backup that connect made.
            </p>
          </Card>
        </div>
        <Card title="The file connect changes">
          <p>
            Add <code>--print</code> to preview it first.
          </p>
          <Rows
            rows={[
              ["Claude Code", <code key="a">%USERPROFILE%\.claude.json</code>],
              ["Claude Desktop", <code key="b">%APPDATA%\Claude\claude_desktop_config.json</code>],
              ["Cursor", <code key="c">%USERPROFILE%\.cursor\mcp.json</code>],
              ["Codex", <code key="d">%USERPROFILE%\.codex\config.toml</code>],
              ["Gemini CLI", <code key="e">%USERPROFILE%\.gemini\settings.json</code>],
              ["VS Code (Copilot)", <code key="f">%USERPROFILE%\.copilot\mcp-config.json</code>],
            ]}
          />
        </Card>
      </div>
    </>
  );
}

"use client";

import { type FormEvent, useState } from "react";
import { REPO, VERSION } from "@/lib/site";

const APPS = ["Claude Code", "Claude Desktop", "Claude chat (remote access)", "Cursor", "Codex", "Gemini CLI", "VS Code (Copilot)", "Another app"];
/** GitHub refuses longer addresses. */
const LONGEST = 7000;

/** Issues are public, so user names in paths and email addresses go. */
function mask(text: string): string {
  return text
    .replace(/([a-z]:[\\/]+users[\\/]+)[^\\/\r\n"'<>|]+/gi, "$1<user>")
    .replace(/[\w.+-]+@[\w-]+(\.[\w-]+)+/g, "<email>")
    .trim();
}

function address(kind: "problem" | "idea", fields: Record<string, string>): string {
  const query = new URLSearchParams({ template: `${kind}.yml` });
  for (const [name, value] of Object.entries(fields)) {
    if (value) query.set(name, value);
  }
  return `${REPO}/issues/new?${query}`;
}

export function ReportForm() {
  const [kind, setKind] = useState<"problem" | "idea">("problem");
  const [tooLong, setTooLong] = useState(false);
  const problem = kind === "problem";

  function send(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const fields: Record<string, string> = {};
    for (const [name, value] of data) {
      if (name !== "kind") fields[name] = mask(String(value));
    }
    fields.title = `[${problem ? "Problem" : "Idea"}] ${fields.title}`;
    let url = address(kind, fields);
    // The end of the check's output is the part that can best be missed.
    while (url.length > LONGEST && fields.doctor) {
      const kept = [...fields.doctor].slice(0, -200).join("").trimEnd();
      fields.doctor = kept;
      url = address(kind, fields);
    }
    setTooLong(url.length > LONGEST);
    if (url.length <= LONGEST) window.open(url, "_blank", "noopener");
  }

  return (
    <form className="report" onSubmit={send}>
      <fieldset>
        <legend>What is it?</legend>
        <div className="kinds">
          <label>
            <input type="radio" name="kind" checked={problem} onChange={() => setKind("problem")} /> A problem
          </label>
          <label>
            <input type="radio" name="kind" checked={!problem} onChange={() => setKind("idea")} /> An idea
          </label>
        </div>
      </fieldset>
      <label>
        In one line
        <input name="title" required maxLength={110} placeholder={problem ? "Letters go missing in Notepad" : "Let me pick the pointer's colour"} />
      </label>
      <label>
        {problem ? "What happened?" : "What should DeskPilot do?"}
        <textarea name="what" required rows={4} maxLength={1500} />
      </label>
      {problem ? (
        <>
          <label>
            <span>
              What did you expect? <i>optional</i>
            </span>
            <textarea name="expected" rows={2} maxLength={800} />
          </label>
          <label>
            <span>
              What did you ask the AI, and in which program? <i>optional</i>
            </span>
            <textarea name="steps" rows={3} maxLength={1000} />
          </label>
          <div className="three">
            <label>
              DeskPilot version
              <input name="version" required maxLength={30} defaultValue={VERSION} />
            </label>
            <label>
              Windows
              <select name="windows" defaultValue="Windows 11">
                <option>Windows 11</option>
                <option>Windows 10</option>
              </select>
            </label>
            <label>
              AI app
              <select name="app" defaultValue={APPS[0]}>
                {APPS.map((app) => (
                  <option key={app}>{app}</option>
                ))}
              </select>
            </label>
          </div>
          <label>
            <span>
              What <code>deskpilot doctor</code> printed <i>optional, but it helps most</i>
            </span>
            <textarea name="doctor" rows={5} maxLength={4000} spellCheck={false} className="mono" />
          </label>
        </>
      ) : (
        <label>
          <span>
            What would you use it for? <i>optional</i>
          </span>
          <textarea name="why" rows={3} maxLength={1500} />
        </label>
      )}
      <button type="submit" className="btn dark">
        Continue on GitHub
      </button>
      {tooLong ? (
        <p className="fail" role="alert">
          This is too long to hand over. Please shorten the text a little.
        </p>
      ) : null}
    </form>
  );
}

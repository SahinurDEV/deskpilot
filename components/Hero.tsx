"use client";

import { useEffect, useState } from "react";
import { Mic, Pointer, Wave } from "./Mark";

const ASK = "Delete the old screenshots on my Desktop";

/** What happens on the small screen, one scene after another. */
const SCENES = [
  { key: "type", ms: 3600, step: "" },
  { key: "open", ms: 2400, step: "Opening the Desktop folder" },
  { key: "select", ms: 2800, step: "Selecting 3 old screenshots" },
  { key: "ask", ms: 3600, step: "Waiting for your approval" },
  { key: "allow", ms: 1100, step: "Waiting for your approval" },
  { key: "done", ms: 2600, step: "Done. 3 files are in the Recycle Bin" },
] as const;

const FILES = [
  { name: "holiday-plan.docx", when: "Today", old: false },
  { name: "screenshot-03.png", when: "2 years ago", old: true },
  { name: "budget.xlsx", when: "Yesterday", old: false },
  { name: "screenshot-07.png", when: "2 years ago", old: true },
  { name: "screenshot-12.png", when: "3 years ago", old: true },
  { name: "notes.txt", when: "Last week", old: false },
];

export function Hero() {
  const [scene, setScene] = useState(0);
  const [typed, setTyped] = useState(0);
  const [still, setStill] = useState(false);

  useEffect(() => {
    // Whoever asked for less motion gets the most telling scene, standing still.
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setStill(true);
      setScene(3);
    }
  }, []);

  useEffect(() => {
    if (still) return;
    const next = setTimeout(() => setScene((s) => (s + 1) % SCENES.length), SCENES[scene].ms);
    return () => clearTimeout(next);
  }, [scene, still]);

  useEffect(() => {
    if (still || SCENES[scene].key !== "type") return;
    setTyped(0);
    const tick = setInterval(() => setTyped((n) => Math.min(n + 1, ASK.length)), 52);
    return () => clearInterval(tick);
  }, [scene, still]);

  const now = SCENES[scene];
  const working = now.key !== "type";

  return (
    <div className="stage" data-scene={now.key} aria-hidden="true">
      <div className="screen">
        <div className={`bar ${working ? "dark" : "light"}`}>
          {working ? (
            <>
              <span className="bar-text">{now.step}</span>
              {now.key === "done" ? null : <Wave />}
              <span className="stop">
                <i />
              </span>
            </>
          ) : (
            <>
              <span className="bar-text">
                {typed === 0 ? <em>Tell DeskPilot what to do</em> : ASK.slice(0, typed)}
                <b className="caret" />
              </span>
              <span className="mic">
                <Mic />
              </span>
            </>
          )}
        </div>

        <div className="ask-card">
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
            <span>screenshot-03.png</span>
            <span>screenshot-07.png</span>
            <span>screenshot-12.png</span>
          </div>
          <div className="ask-acts">
            <span>Deny</span>
            <span className="yes">Allow once</span>
          </div>
          <small className="ask-note">No answer in 60 seconds means Deny. The AI cannot press these.</small>
        </div>

        <div className="win">
          <div className="win-top">
            <span>Desktop</span>
            <i />
            <i />
            <i />
          </div>
          <div className="win-body">
            {FILES.map((file) => (
              <div key={file.name} className={`file${file.old ? " old" : ""}`}>
                <i />
                <span>{file.name}</span>
                <small>{file.when}</small>
              </div>
            ))}
          </div>
        </div>

        <span className="ai-ptr">
          <Pointer size={34} />
        </span>
        <span className="you-ptr">
          <svg width="22" height="22" viewBox="0 0 24 24">
            <path d="M5 3l14 9-6 1.2 3.5 6.8-2.6 1.300L10.5 14.5 5.5 18z" fill="#fff" stroke="#0B0D12" strokeWidth="1.3" strokeLinejoin="round" />
          </svg>
          <b>You</b>
        </span>

        <div className="taskbar">
          <i />
          <i />
          <i className="on" />
          <i />
        </div>
      </div>
    </div>
  );
}

"use client";

import { useEffect, useRef, useState } from "react";
import { Pointer, Wave } from "./Mark";

/** The windows that float around the mark, and what the AI does in each. */
const JOBS = [
  { key: "files", step: "Selecting the old screenshots", at: [205, 150] },
  { key: "sheet", step: "Filling in the March total", at: [742, 150] },
  { key: "notes", step: "Ticking off “Book flights”", at: [118, 392] },
  { key: "web", step: "Searching for train times", at: [770, 338] },
  { key: "cal", step: "Adding the meeting on Friday", at: [470, 78] },
] as const;

const WIDE = 900;
const TALL = 540;

export function Hero() {
  const frame = useRef<HTMLDivElement>(null);
  const [job, setJob] = useState(0);
  const [done, setDone] = useState(false);
  const [scale, setScale] = useState(1);
  const [still, setStill] = useState(false);

  useEffect(() => {
    setStill(window.matchMedia("(prefers-reduced-motion: reduce)").matches);
    const fit = () => setScale(Math.min(1, (frame.current?.clientWidth ?? WIDE) / WIDE));
    fit();
    window.addEventListener("resize", fit);
    return () => window.removeEventListener("resize", fit);
  }, []);

  useEffect(() => {
    if (still) {
      setDone(true);
      return;
    }
    setDone(false);
    const act = setTimeout(() => setDone(true), 1250);
    const next = setTimeout(() => setJob((j) => (j + 1) % JOBS.length), 3100);
    return () => {
      clearTimeout(act);
      clearTimeout(next);
    };
  }, [job, still]);

  /** The whole scene leans a little towards the mouse. */
  const lean = (event: React.MouseEvent<HTMLDivElement>) => {
    if (still) return;
    const box = event.currentTarget.getBoundingClientRect();
    const x = (event.clientX - box.left) / box.width - 0.5;
    const y = (event.clientY - box.top) / box.height - 0.5;
    event.currentTarget.style.setProperty("--ry", `${x * 10}deg`);
    event.currentTarget.style.setProperty("--rx", `${-y * 8}deg`);
  };

  const now = JOBS[job];
  const cls = (key: string) => `w w-${key}${now.key === key ? ` on${done ? " did" : ""}` : ""}`;

  return (
    <div className="space" ref={frame} style={{ height: TALL * scale }} aria-hidden="true" onMouseMove={lean}>
      <div className="scene" style={{ transform: `scale(${scale})` }}>
        <div className="world">
          <div className={cls("cal")}>
            <div className="w-top">
              <i />
              <i />
              <i />
              <span>Calendar</span>
            </div>
            <div className="cal-grid">
              {Array.from({ length: 10 }, (_, i) => (
                <b key={i} className={i === 9 ? "slot" : i === 3 ? "busy" : ""} />
              ))}
            </div>
          </div>

          <div className={cls("files")}>
            <div className="w-top">
              <i />
              <i />
              <i />
              <span>Desktop</span>
            </div>
            {["holiday-plan.docx", "screenshot-03.png", "screenshot-07.png", "budget.xlsx"].map((name, i) => (
              <div key={name} className={`row${i === 1 || i === 2 ? " pick" : ""}`}>
                <b />
                {name}
              </div>
            ))}
          </div>

          <div className={cls("sheet")}>
            <div className="w-top green">
              <i />
              <i />
              <i />
              <span>Budget</span>
            </div>
            <div className="cells">
              {["", "Jan", "Feb", "Mar", "Rent", "900", "900", "900", "Food", "310", "285", "340", "Total", "1,210", "1,185", "1,240"].map((text, i) => (
                <b key={i} className={i === 15 ? "fill" : i < 4 || i % 4 === 0 ? "head" : ""}>
                  {text}
                </b>
              ))}
            </div>
          </div>

          <div className={cls("notes")}>
            <div className="w-top">
              <i />
              <i />
              <i />
              <span>Notes</span>
            </div>
            <strong>Trip to Lisbon</strong>
            {["Renew passport", "Book flights", "Find a hotel"].map((text, i) => (
              <div key={text} className={`todo${i === 0 ? " ticked" : i === 1 ? " tick" : ""}`}>
                <b />
                {text}
              </div>
            ))}
          </div>

          <div className={cls("web")}>
            <div className="w-top">
              <i />
              <i />
              <i />
              <span>Browser</span>
            </div>
            <div className="search">
              <em>train Lisbon to Porto</em>
            </div>
            <div className="hits">
              <b />
              <b />
              <b />
            </div>
          </div>

          <div className="orb">
            <span className="orb-glow" />
            <span className="orb-body">
              <svg width="92" height="92" viewBox="0 0 64 64">
                <path d="M21 18 47 29 35.5 35 29.5 47.5Z" fill="#0B0D12" stroke="#0B0D12" strokeWidth="6" strokeLinejoin="round" />
              </svg>
            </span>
          </div>

          <span className="fly" style={{ transform: `translate3d(${now.at[0]}px, ${now.at[1]}px, 190px)` }}>
            <Pointer size={38} />
          </span>
        </div>

        <div className="bar dark hero-bar">
          <span className="bar-text" key={now.key}>
            {now.step}
          </span>
          <Wave />
          <span className="stop">
            <i />
          </span>
        </div>
      </div>
    </div>
  );
}

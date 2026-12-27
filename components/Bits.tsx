import type { ReactNode } from "react";

export function PageHead({ title, lead, children }: { title: ReactNode; lead: ReactNode; children?: ReactNode }) {
  return (
    <section className="page-head">
      <h1>{title}</h1>
      <p className="lead">{lead}</p>
      {children}
    </section>
  );
}

export function Card({ title, children, tone }: { title?: ReactNode; children: ReactNode; tone?: "warn" | "dark" }) {
  return (
    <div className={`card${tone ? ` ${tone}` : ""}`}>
      {title ? <h3>{title}</h3> : null}
      {children}
    </div>
  );
}

export function Rows({ rows, head }: { rows: [ReactNode, ReactNode][]; head?: [string, string] }) {
  return (
    <table className="rows">
      {head ? (
        <thead>
          <tr>
            <th>{head[0]}</th>
            <th>{head[1]}</th>
          </tr>
        </thead>
      ) : null}
      <tbody>
        {rows.map(([a, b], i) => (
          <tr key={i}>
            <th scope="row">{a}</th>
            <td>{b}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

export function Step({ n, title, children }: { n: number; title: string; children: ReactNode }) {
  return (
    <div className="step">
      <span className="num">{n}</span>
      <div>
        <h3>{title}</h3>
        {children}
      </div>
    </div>
  );
}

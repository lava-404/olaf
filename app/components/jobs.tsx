"use client";
import React from "react";
import { api } from "@/lib/api";
import type { Job } from "@/lib/types";
import { Badge, Button, Card, Empty, Score, fmtDate, useAsync, useToast } from "./ui";

export function JobTable({ shortlistedOnly = false }: { shortlistedOnly?: boolean }) {
  const [q, setQ] = React.useState({ search: "", min_score: shortlistedOnly ? 0 : 0, order: "score", offset: 0, limit: 25, exclude_applied: false });
  const { data, reload } = useAsync(() => api.listJobs({ ...q, search: q.search || null, min_score: q.min_score || null }), [JSON.stringify(q)]);
  const [open, setOpen] = React.useState<Job | null>(null);
  const t = useToast();
  const rows = (data?.rows ?? []).filter((j) => !shortlistedOnly || j.application_status === "shortlisted");
  return (<>
    <div className="flex gap-2"><input placeholder="Search title, company, location" value={q.search} onChange={(e) => setQ({ ...q, search: e.target.value, offset: 0 })} />
      <select className="w-40" value={q.order} onChange={(e) => setQ({ ...q, order: e.target.value })}><option value="score">Best match</option><option value="recent">Newest found</option><option value="published">Newest published</option></select>
      <select className="w-40" value={q.min_score} onChange={(e) => setQ({ ...q, min_score: Number(e.target.value), offset: 0 })}><option value={0}>Any score</option><option value={50}>50+</option><option value={60}>60+</option><option value={75}>75+</option></select></div>
    <Card className="overflow-hidden !p-0">
      {rows.length ? <table className="w-full text-[13px]"><thead className="border-b border-line text-left text-xs text-muted"><tr><th className="px-4 py-2">Score</th><th>Role</th><th>Company</th><th>Where</th><th>Published</th><th>Found</th><th></th></tr></thead>
        <tbody>{rows.map((j) => <tr key={j.id} className="cursor-pointer border-b border-line/60 hover:bg-[#151920]" onClick={() => setOpen(j)}><td className="px-4 py-2"><Score v={j.score} /></td><td className="max-w-[22rem] truncate">{j.title}</td><td>{j.company_name}</td><td className="text-muted">{j.location ?? "–"}</td><td className="text-muted" title={j.published_at ? "" : "The source does not provide a publication date"}>{fmtDate(j.published_at)}</td><td className="text-muted">{fmtDate(j.discovered_at)}</td><td>{j.application_status ? <Badge v={j.application_status} /> : ""}</td></tr>)}</tbody></table> : <Empty>No jobs yet. Press Start Job Search on Overview.</Empty>}
    </Card>
    <div className="flex items-center justify-between text-xs text-muted"><span>{data?.total ?? 0} jobs</span><span className="flex gap-2"><Button disabled={q.offset === 0} onClick={() => setQ({ ...q, offset: Math.max(0, q.offset - q.limit) })}>Prev</Button><Button disabled={q.offset + q.limit >= (data?.total ?? 0)} onClick={() => setQ({ ...q, offset: q.offset + q.limit })}>Next</Button></span></div>
    {open && <div className="fixed inset-y-0 right-0 z-40 w-[34rem] overflow-y-auto border-l border-line bg-bg p-5 shadow-2xl">
      <div className="flex items-start justify-between"><div><h2 className="text-base font-semibold">{open.title}</h2><p className="text-[13px] text-muted">{open.company_name} · {open.location ?? "location not stated"} · via {open.source}</p></div><Button variant="ghost" onClick={() => setOpen(null)}>✕</Button></div>
      <div className="mt-4 space-y-2"><h3 className="text-xs font-medium uppercase tracking-wide text-muted">Why this score ({open.score?.toFixed(0) ?? "–"})</h3>
        {open.breakdown?.excluded.length ? <p className="text-[13px] text-red-300">Excluded: {open.breakdown.excluded.join("; ")}</p> : null}
        {open.breakdown?.components.map((c) => <div key={c.name} className="rounded-md border border-line p-2.5 text-[13px]"><div className="flex justify-between"><span>{c.name}</span><span className="font-mono text-xs text-muted">{c.points}/{c.weight}</span></div><div className="my-1 h-1 rounded bg-line"><div className="h-full rounded bg-accent" style={{ width: `${c.fraction * 100}%` }} /></div><p className="text-xs text-muted">{c.detail}</p>{!!c.matched.length && <p className="text-xs text-accent">✓ {c.matched.join(", ")}</p>}{!!c.missing.length && <p className="text-xs text-muted">not in your profile: {c.missing.join(", ")}</p>}</div>) ?? <Empty>Not scored yet.</Empty>}
      </div>
      <div className="mt-4 flex gap-2"><Button variant="primary" disabled={!!open.application_status} onClick={async () => { await t.run(api.shortlist(open.id), "Added to Shortlisted"); setOpen(null); reload(); }}>Shortlist</Button><Button onClick={async () => { await t.run(api.tailor(open.id), "Tailored resume created in Resume Studio"); reload(); }}>Tailor resume</Button><a className="rounded-md border border-line px-3 py-1.5 text-[13px] hover:border-accent/60" href={open.job_url} target="_blank" rel="noreferrer">Open posting ↗</a></div>
      <h3 className="mb-1 mt-5 text-xs font-medium uppercase tracking-wide text-muted">Description (untrusted third-party text)</h3><pre className="whitespace-pre-wrap font-sans text-[12.5px] leading-relaxed text-muted">{open.description_text.slice(0, 6000) || "No description provided."}</pre>
    </div>}
    {t.node}
  </>);
}


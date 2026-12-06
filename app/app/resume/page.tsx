"use client";
import React from "react";
import { api, pickFile, pickSavePath } from "@/lib/api";
import { Button, Card, Empty, Field, Page, useAsync, useToast } from "@/components/ui";

const lines = (s: string) => s.split("\n").map((x) => x.trim()).filter(Boolean);
function ProfileEditor() {
  const { data, reload } = useAsync(api.profile); const [p, setP] = React.useState<any>(null); const [warn, setWarn] = React.useState<string[]>([]); const t = useToast();
  React.useEffect(() => { if (data) setP(structuredClone(data)); }, [data]);
  const set = (path: string[], v: any) => setP((o: any) => { const n = structuredClone(o); let c = n; path.slice(0, -1).forEach((k) => (c = c[k])); c[path[path.length - 1]] = v; return n; });
  return (<Card title="Your verified profile" right={<div className="flex gap-2"><Button onClick={async () => { const f = await pickFile([{ name: "Resume", extensions: ["pdf", "docx", "txt"] }]); if (!f) return t.show("Choose a PDF, DOCX or text resume (desktop app).", "err"); const r = await t.run(api.importResume(f, true), "Resume imported: review every field below"); if (r) { setWarn(r.warnings); reload(); } }}>Import resume (PDF/DOCX)</Button><Button variant="primary" disabled={!p} onClick={async () => { await t.run(api.saveProfile(p), "Profile saved; match scores refreshed"); reload(); }}>Save profile</Button></div>}>
    <p className="mb-3 text-xs text-muted">This profile is the only source of facts for tailored resumes and emails. olaf never adds anything that is not here. The original file you import is kept unchanged.</p>
    {warn.length > 0 && <ul className="mb-3 list-disc pl-5 text-xs text-amber-300">{warn.map((w) => <li key={w}>{w}</li>)}</ul>}
    {!p ? <Empty>No profile yet. Import your resume to start.</Empty> : <div className="space-y-4">
      <div className="grid grid-cols-4 gap-2">{(["full_name", "email", "phone", "location"] as const).map((k) => <Field key={k} label={k.replace("_", " ")}><input value={p.contact?.[k] ?? ""} onChange={(e) => set(["contact", k], e.target.value || null)} /></Field>)}</div>
      <Field label="Summary"><textarea rows={2} value={p.summary ?? ""} onChange={(e) => set(["summary"], e.target.value || null)} /></Field>
      <Field label="Skills (comma separated)"><input value={(p.skills ?? []).map((s: any) => s.name).join(", ")} onChange={(e) => set(["skills"], e.target.value.split(",").map((s) => s.trim()).filter(Boolean).map((name, i) => ({ id: p.skills?.[i]?.id ?? "", name, category: p.skills?.[i]?.category ?? null })))} /></Field>
      {(["experience", "projects"] as const).map((sec) => <div key={sec} className="space-y-2"><h3 className="text-xs font-medium uppercase tracking-wide text-muted">{sec}</h3>{(p[sec] ?? []).map((e: any, i: number) => <div key={e.id || i} className="rounded-md border border-line p-3"><div className="grid grid-cols-3 gap-2">{sec === "experience" ? (<><Field label="Title"><input value={e.title} onChange={(x) => set([sec, String(i), "title"], x.target.value)} /></Field><Field label="Company"><input value={e.company} onChange={(x) => set([sec, String(i), "company"], x.target.value)} /></Field><Field label="Dates"><input value={`${e.start ?? ""} - ${e.end ?? ""}`} onChange={(x) => { const [a, b] = x.target.value.split("-"); set([sec, String(i), "start"], a?.trim() || null); set([sec, String(i), "end"], b?.trim() || null); }} /></Field></>) : (<><Field label="Name"><input value={e.name} onChange={(x) => set([sec, String(i), "name"], x.target.value)} /></Field><Field label="Technologies"><input value={(e.technologies ?? []).join(", ")} onChange={(x) => set([sec, String(i), "technologies"], x.target.value.split(",").map((s) => s.trim()).filter(Boolean))} /></Field></>)}</div>
        <Field label="Bullets (one per line)"><textarea rows={3} value={(e.bullets ?? []).map((b: any) => b.text).join("\n")} onChange={(x) => set([sec, String(i), "bullets"], lines(x.target.value).map((text, j) => ({ id: e.bullets?.[j]?.id ?? "", text })))} /></Field></div>)}</div>)}
      <Field label="Achievements (one per line)"><textarea rows={2} value={(p.achievements ?? []).map((a: any) => a.text).join("\n")} onChange={(e) => set(["achievements"], lines(e.target.value).map((text, j) => ({ id: p.achievements?.[j]?.id ?? "", text })))} /></Field>
    </div>}{t.node}</Card>);
}

function Studio() {
  const { data: jobs } = useAsync(() => api.listJobs({ limit: 100, order: "score", min_score: null, search: null, offset: 0 }));
  const [jobId, setJobId] = React.useState(""); const [versions, setVersions] = React.useState<any[]>([]); const [sel, setSel] = React.useState<any>(null); const [diff, setDiff] = React.useState<{ tag: string; text: string }[]>([]); const t = useToast();
  const load = async (id: string) => { setJobId(id); const v = await api.resumeVersions(id); setVersions(v); setSel(v[0] ?? null); setDiff(v[0] ? await api.compare(v[0].id) : []); };
  const pick = async (v: any) => { setSel(v); setDiff(await api.compare(v.id)); };
  const exp = async (fmt: "pdf" | "docx" | "text") => { const p = await pickSavePath(`resume.${fmt === "text" ? "txt" : fmt}`); if (p) await t.run(api.exportResume(sel.id, fmt, p), "Exported"); };
  return (<Card title="Tailor for a job" right={<select className="w-72" value={jobId} onChange={(e) => e.target.value && load(e.target.value)}><option value="">Choose a job…</option>{jobs?.rows.map((j) => <option key={j.id} value={j.id}>{j.score?.toFixed(0) ?? "–"} · {j.title} · {j.company_name}</option>)}</select>}>
    {!jobId ? <Empty>Pick a job to generate or review a tailored resume.</Empty> : <div className="space-y-3">
      <div className="flex items-center gap-2"><Button variant="primary" onClick={async () => { await t.run(api.tailor(jobId), "New version created"); load(jobId); }}>Generate tailored version</Button>{versions.map((v, i) => <Button key={v.id} variant={sel?.id === v.id ? "primary" : "default"} onClick={() => pick(v)}>v{versions.length - i}{v.edited_by_user ? " (edited)" : ""}</Button>)}
        {sel && <span className="ml-auto flex gap-2"><Button onClick={() => exp("pdf")}>Export PDF</Button><Button onClick={() => exp("docx")}>Export DOCX</Button></span>}</div>
      {sel?.grounding && <div className="rounded-md border border-line p-2 text-xs text-muted">Model: {sel.model ?? "none"} · accepted rewrites: {sel.grounding.accepted_rewrites} {sel.grounding.used_fallback && <span className="text-amber-300">· fallback used (original wording kept)</span>}{sel.grounding.injection_signals?.length > 0 && <span className="text-amber-300"> · job text contained instruction-like phrases (ignored): {sel.grounding.injection_signals.join(", ")}</span>}{sel.grounding.rejected?.map((r: string) => <div key={r}>• {r}</div>)}</div>}
      <div className="rounded-md border border-line bg-[#0e1115] p-3 font-mono text-[12px] leading-relaxed">{diff.length ? diff.map((l, i) => <div key={i} className={l.tag === "added" ? "bg-emerald-950/50 text-emerald-300" : l.tag === "removed" ? "bg-red-950/40 text-red-300 line-through" : "text-muted"}>{l.tag === "added" ? "+ " : l.tag === "removed" ? "- " : "  "}{l.text || " "}</div>) : <span className="text-muted">Original vs tailored will appear here.</span>}</div>
    </div>}{t.node}</Card>);
}
export default function ResumeStudio() { return (<Page title="Resume Studio" sub="Import once. olaf selects and rephrases only what is already in your profile, and shows exactly what changed."><ProfileEditor /><Studio /></Page>); }

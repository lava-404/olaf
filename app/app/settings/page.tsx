"use client";
import React from "react";
import { api, pickFile, pickSavePath } from "@/lib/api";
import { Button, Card, Field, Page, useAsync, useToast } from "@/components/ui";
import type { Prefs, Settings } from "@/lib/types";

const csv = (s: string) => s.split(",").map((x) => x.trim()).filter(Boolean);
const gb = (b: number) => `${(b / 1073741824).toFixed(1)} GB`;

function Search() {
  const { data, reload } = useAsync(api.prefs); const [p, setP] = React.useState<Prefs | null>(null); const t = useToast();
  React.useEffect(() => { if (data) setP(data); }, [data]); if (!p) return null;
  const multi = (k: "employment_types" | "remote_types", opts: string[]) => <div className="flex flex-wrap gap-3 text-[13px]">{opts.map((o) => <label key={o}><input type="checkbox" className="!w-auto mr-1" checked={p[k].includes(o)} onChange={(e) => setP({ ...p, [k]: e.target.checked ? [...p[k], o] : p[k].filter((x) => x !== o) })} />{o.replace("_", " ")}</label>)}</div>;
  return (<Card title="Job search preferences" right={<Button variant="primary" onClick={async () => { await t.run(api.setPrefs(p), "Saved; jobs re-ranked"); reload(); }}>Save</Button>}><div className="grid grid-cols-2 gap-3">
    <Field label="Target job titles"><input value={p.titles.join(", ")} onChange={(e) => setP({ ...p, titles: csv(e.target.value) })} /></Field><Field label="Technologies & skills"><input value={p.skills.join(", ")} onChange={(e) => setP({ ...p, skills: csv(e.target.value) })} /></Field>
    <Field label="Experience level"><select value={p.experience_level ?? ""} onChange={(e) => setP({ ...p, experience_level: e.target.value || null })}><option value="">Not set</option>{["intern", "junior", "mid", "senior", "staff"].map((x) => <option key={x}>{x}</option>)}</select></Field><Field label="Preferred locations"><input value={p.locations.join(", ")} onChange={(e) => setP({ ...p, locations: csv(e.target.value) })} /></Field>
    <Field label="Employment type">{multi("employment_types", ["internship", "full_time", "contract", "part_time"])}</Field><Field label="Work mode">{multi("remote_types", ["remote", "hybrid", "onsite"])}</Field>
    <Field label="Excluded companies"><input value={p.excluded_companies.join(", ")} onChange={(e) => setP({ ...p, excluded_companies: csv(e.target.value) })} /></Field><Field label="Preferred industries (optional)"><input value={p.industries.join(", ")} onChange={(e) => setP({ ...p, industries: csv(e.target.value) })} /></Field>
    <Field label="Minimum salary (optional, not used for matching yet)"><input type="number" value={p.min_salary ?? ""} onChange={(e) => setP({ ...p, min_salary: e.target.value ? Number(e.target.value) : null })} /></Field><Field label="Maximum job age (days)"><input type="number" value={p.max_job_age_days ?? ""} onChange={(e) => setP({ ...p, max_job_age_days: e.target.value ? Number(e.target.value) : null })} /></Field>
    <Field label={`Auto-shortlist at score ≥ ${p.shortlist_threshold}`}><input type="range" min={30} max={95} value={p.shortlist_threshold} onChange={(e) => setP({ ...p, shortlist_threshold: Number(e.target.value) })} /></Field></div>{t.node}</Card>);
}

function App() {
  const { data, reload } = useAsync(api.settings); const [s, setS] = React.useState<Settings | null>(null); const t = useToast();
  React.useEffect(() => { if (data) setS(data); }, [data]); if (!s) return null;
  const save = async (n: Settings) => { setS(n); await t.run(api.setSettings(n)); reload(); };
  return (<Card title="Workflow & notifications"><div className="grid grid-cols-2 gap-3 text-[13px]">
    <label><input type="checkbox" className="!w-auto mr-2" checked={s.auto_start_discovery} onChange={(e) => save({ ...s, auto_start_discovery: e.target.checked })} />Start the job search when olaf launches (never submits or sends anything)</label>
    <label><input type="checkbox" className="!w-auto mr-2" checked={s.notifications_enabled} onChange={(e) => save({ ...s, notifications_enabled: e.target.checked })} />Native macOS notifications</label>
    <Field label="Background search interval" hint="olaf never polls continuously; 0 = only when you press Start."><select value={s.discovery_interval_minutes} onChange={(e) => save({ ...s, discovery_interval_minutes: Number(e.target.value) })}>{[[0, "Manual only"], [360, "Every 6 hours"], [720, "Every 12 hours"], [1440, "Daily"]].map(([v, l]) => <option key={v} value={v}>{l}</option>)}</select></Field>
    <Field label="Email style when Writing DNA is off"><select value={s.communication_style} onChange={(e) => save({ ...s, communication_style: e.target.value })}>{["concise", "warm", "formal", "direct"].map((x) => <option key={x}>{x}</option>)}</select></Field>
    <Field label="Jobs prepared with AI per search" hint="Bounds local-model work per run."><input type="number" min={0} max={25} value={s.max_prepare_per_run} onChange={(e) => save({ ...s, max_prepare_per_run: Number(e.target.value) })} /></Field>
    <Field label="Unload model after idle (minutes)"><input type="number" min={1} max={120} value={s.model_idle_unload_minutes} onChange={(e) => save({ ...s, model_idle_unload_minutes: Number(e.target.value) })} /></Field></div>{t.node}</Card>);
}

function Models() {
  const { data, reload } = useAsync(api.models); const [prog, setProg] = React.useState<{ id: string; pct: number } | null>(null); const t = useToast();
  React.useEffect(() => { let off = () => {}; (async () => { if ("__TAURI_INTERNALS__" in window) { const { listen } = await import("@tauri-apps/api/event"); off = await listen<any>("model-progress", (e) => { setProg({ id: e.payload.id, pct: e.payload.total ? (100 * e.payload.downloaded) / e.payload.total : 0 }); }); } })(); return () => off(); }, []);
  return (<Card title="Local AI models" right={<Button onClick={async () => { const f = await pickFile([{ name: "GGUF model", extensions: ["gguf"] }]); if (f) { await t.run(api.importModel(f), "Imported"); reload(); } }}>Import .gguf</Button>}>
    <p className="mb-3 text-xs text-muted">Models run on this Mac via the built-in llama.cpp. Nothing is downloaded until you press Download, and a model is loaded only when a task needs it. Sizes and RAM are estimates.</p>
    <div className="space-y-2">{data?.map((m) => <div key={m.id} className="flex items-center justify-between rounded-md border border-line p-3 text-[13px]"><div><div>{m.name}</div><div className="text-xs text-muted">{m.description} · download ≈ {gb(m.approx_size_bytes)} · RAM ≈ {gb(m.approx_ram_bytes)}</div>{m.compat.warnings.map((w) => <div key={w} className="text-xs text-amber-300">{w}</div>)}{prog?.id === m.id && prog.pct < 100 && <div className="mt-1 h-1 w-64 rounded bg-line"><div className="h-full rounded bg-accent" style={{ width: `${prog.pct}%` }} /></div>}</div>
      <div className="flex gap-2">{m.installed ? <><Button onClick={async () => { await t.run(api.selectModel(m.filename), "Selected"); }}>Use</Button><Button variant="danger" onClick={async () => { if (confirm("Remove this model from disk?")) { await t.run(api.removeModel(m.filename)); reload(); } }}>Remove</Button></> : <Button variant="primary" disabled={!m.compat.ok} onClick={async () => { await t.run(api.downloadModel(m.id), "Downloaded"); reload(); }}>Download</Button>}</div></div>)}</div>
    <div className="mt-3 flex gap-2"><Button onClick={async () => { await api.unloadModel(); t.show("Model unloaded from memory"); }}>Unload now</Button>{prog && prog.pct < 100 && <Button variant="danger" onClick={() => api.cancelDownload()}>Cancel download</Button>}</div>{t.node}</Card>);
}

function Browser() {
  const { data, reload } = useAsync(api.browser); const t = useToast();
  return (<Card title="Browser automation"><p className="text-[13px] text-muted">olaf only opens a browser when you prepare an application, and closes it right after. Installed browser: {data?.installed ?? "none found"} · App-managed Chromium: {data?.managed ?? "not installed"}.</p>
    <div className="mt-2 flex gap-2"><Button onClick={async () => { if (confirm("Download Chromium (about 150 MB) from Playwright's servers into olaf's data folder?")) { await t.run(api.installChromium(true), "Chromium installed"); reload(); } }}>Download Chromium…</Button></div>{t.node}</Card>);
}

function Data() {
  const { data: d } = useAsync(api.diagnostics); const { data: b, reload } = useAsync(api.backups); const t = useToast();
  return (<Card title="Your data & privacy"><div className="flex flex-wrap gap-2">
    <Button onClick={async () => { const p = await pickSavePath("olaf-export.json"); if (p) await t.run(api.exportData(p), "Exported"); }}>Export my data</Button>
    <Button onClick={async () => { await t.run(api.backup(), "Backup created"); reload(); }}>Back up database</Button>
    <Button variant="danger" onClick={async () => { if (confirm("Delete your profile, resumes, drafts, applications, writing samples and uploaded files? Public job listings are kept.")) await t.run(api.deleteAll(false), "Personal data deleted"); }}>Delete my data</Button>
    <Button variant="danger" onClick={async () => { if (confirm("Delete EVERYTHING including discovered jobs?")) await t.run(api.deleteAll(true), "Everything deleted"); }}>Delete everything</Button></div>
    <p className="mt-3 text-xs text-muted">{b?.length ?? 0} backup(s) kept. Job searches contact public job-board APIs; Gmail is contacted only when you connect it and approve a send; browser automation contacts the application site you chose. Resumes, writing samples and AI prompts never leave this Mac. See docs/PRIVACY.md.</p>
    {d && <p className="mt-2 font-mono text-[11px] text-muted">olaf {d.version} · {d.os} · app RSS {d.rss_kib ? (d.rss_kib / 1024).toFixed(0) + " MB" : "n/a"} · local database port {d.pg_port}</p>}{t.node}</Card>);
}

export default function SettingsPage() { return (<Page title="Settings"><Search /><App /><Models /><Browser /><Data /></Page>); }

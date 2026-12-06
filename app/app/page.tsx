"use client";
import Link from "next/link";
import { api } from "@/lib/api";
import { Badge, Button, Card, Empty, Page, fmtDate, useAsync, useToast } from "@/components/ui";

export default function Overview() {
  const { data: d, reload } = useAsync(api.dashboard);
  const { data: notes } = useAsync(api.notifications);
  const t = useToast();
  const running = d?.run_state === "running" || d?.run_state === "paused";
  const task = d?.tasks[0];
  return (
    <Page title="Overview" sub="What olaf is doing, what it finished, and what needs you.">
      <Card>
        <div className="flex items-center justify-between gap-4">
          <div>
            <div className="text-[13px] text-muted">{!d?.has_profile ? "Start by importing your resume in Resume Studio so olaf can match and tailor." : running ? `Job search ${d?.run_state}: ${task?.message ?? ""}` : "Find new roles, rank them against your profile and prepare drafts. Nothing is sent or submitted without your approval."}</div>
            {running && task && <div className="mt-2 h-1 w-72 overflow-hidden rounded bg-line"><div className="h-full bg-accent transition-all" style={{ width: `${Math.round(task.progress * 100)}%` }} /></div>}
          </div>
          <div className="flex shrink-0 gap-2">
            {!running && <Button variant="primary" className="px-5 py-2 text-sm" onClick={async () => { await t.run(api.startSearch(), "Job search started"); reload(); }}>Start Job Search</Button>}
            {d?.run_state === "running" && <Button onClick={async () => { await api.pause(); reload(); }}>Pause</Button>}
            {d?.run_state === "paused" && <Button onClick={async () => { await api.resume(); reload(); }}>Resume</Button>}
            {running && <Button variant="danger" onClick={async () => { await api.cancel(); reload(); }}>Stop</Button>}
          </div>
        </div>
      </Card>
      <div className="grid grid-cols-4 gap-3">
        {[["Open jobs", d?.stats.total_jobs, "/discover/"], ["New this week", d?.stats.new_last_7d, "/discover/"], ["High match", d?.stats.high_match, "/shortlisted/"], ["Needs approval", d?.stats.pending_approvals, "/approvals/"]].map(([l, v, h]) => (
          <Link key={String(l)} href={String(h)} className="rounded-lg border border-line bg-panel p-4 hover:border-accent/50"><div className="text-2xl font-semibold tabular-nums">{v ?? "–"}</div><div className="text-xs text-muted">{l}</div></Link>))}
      </div>
      <div className="grid grid-cols-2 gap-4">
        <Card title="Pipeline">{d?.stats.by_status.length ? <ul className="space-y-1.5 text-[13px]">{d.stats.by_status.map(([s, n]) => <li key={s} className="flex justify-between"><Badge v={s} /><span className="tabular-nums text-muted">{n}</span></li>)}</ul> : <Empty>No applications yet.</Empty>}{!!d?.stats.follow_ups_due && <p className="mt-3 text-[13px] text-amber-300">{d.stats.follow_ups_due} follow-up(s) due → <Link className="underline" href="/email/">Email & Outreach</Link></p>}</Card>
        <Card title="Recent activity" right={<Button variant="ghost" onClick={async () => { await api.markRead(); reload(); }}>Mark read</Button>}>
          {notes?.length ? <ul className="space-y-2 text-[13px]">{notes.slice(0, 6).map((n) => <li key={n.id}><Link href={n.route} className="block hover:text-accent"><span className={n.read ? "text-muted" : "text-ink"}>{n.title}</span><span className="block text-xs text-muted">{n.body} · {fmtDate(n.created_at)}</span></Link></li>)}</ul> : <Empty>Nothing yet.</Empty>}
        </Card>
      </div>
      <Card title="Local AI"><p className="text-[13px] text-muted">{d?.models_installed ? `${d.models_installed} model(s) installed${d.model_loaded ? `; ${d.model_loaded} loaded` : "; none loaded (loads only when a task needs it)"}.` : "No model installed. Everything except AI tailoring and drafting works; those use a model-free fallback. Download a model in Settings (only when you choose to)."}</p></Card>
      {t.node}
    </Page>
  );
}

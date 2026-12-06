"use client";
import React from "react";
import Link from "next/link";
import { api } from "@/lib/api";
import { Badge, Button, Card, Empty, Page, Score, fmtDate, useAsync, useToast } from "@/components/ui";

const statuses = ["discovered", "shortlisted", "preparing", "awaiting_approval", "applied", "interview", "rejected", "offer", "archived"];
export default function Applications() {
  const [f, setF] = React.useState({ status: "", search: "", offset: 0, limit: 25 });
  const { data, reload } = useAsync(() => api.applications({ status: f.status || null, search: f.search || null, offset: f.offset, limit: f.limit }), [JSON.stringify(f)]);
  const t = useToast();
  return (<Page title="Applications" sub="Every role you are tracking, with what has actually happened. Form states: filled → awaiting approval → submitted.">
    <div className="flex gap-2"><input placeholder="Search company or title" value={f.search} onChange={(e) => setF({ ...f, search: e.target.value, offset: 0 })} /><select className="w-52" value={f.status} onChange={(e) => setF({ ...f, status: e.target.value, offset: 0 })}><option value="">All statuses</option>{statuses.map((s) => <option key={s} value={s}>{s.replace(/_/g, " ")}</option>)}</select></div>
    <Card className="!p-0 overflow-hidden">{data?.rows.length ? <table className="w-full text-[13px]"><thead className="border-b border-line text-left text-xs text-muted"><tr><th className="px-4 py-2">Score</th><th>Role</th><th>Status</th><th>Form</th><th>Applied</th><th>Follow-up</th><th></th></tr></thead><tbody>
      {data.rows.map(({ application: a, title, company_name, job_url }) => <tr key={a.id} className="border-b border-line/60 align-top"><td className="px-4 py-2"><Score v={a.match_score} /></td><td><a className="hover:text-accent" href={job_url} target="_blank" rel="noreferrer">{title}</a><div className="text-xs text-muted">{company_name}</div></td>
        <td><select className="!w-36 !py-1 text-xs" value={a.status} onChange={async (e) => { await t.run(api.setStatus(a.id, e.target.value)); reload(); }}>{statuses.map((s) => <option key={s} value={s} disabled={s === "applied" && a.status !== "applied"}>{s.replace(/_/g, " ")}</option>)}</select></td>
        <td><Badge v={a.form_state} /></td><td className="text-muted">{fmtDate(a.applied_at)}</td><td className="text-muted">{fmtDate(a.follow_up_at)}</td>
        <td className="space-x-1 whitespace-nowrap py-1.5 text-right">{["shortlisted", "preparing", "discovered"].includes(a.status) && <Button onClick={async () => { const r = await t.run(api.prepareApplication(a.id, {})); if (r) t.show(r.outcome === "awaiting_approval" ? "Form filled. Review it in Approvals." : r.outcome === "needs_answers" ? "Questions need your answers in Approvals." : r.detail); reload(); }}>Prepare form</Button>}{a.status !== "applied" && !a.applied_at && <Button variant="ghost" onClick={async () => { if (confirm("Mark as applied? Use this only if you applied yourself outside olaf.")) { await t.run(api.markApplied(a.id)); reload(); } }}>I applied myself</Button>}</td></tr>)}</tbody></table> : <Empty>No applications yet. Shortlist a job in Discover Jobs.</Empty>}</Card>
    <p className="text-xs text-muted">Preparing a form opens the application page in a browser, fills only verified profile data, and stops. You review and approve in <Link className="text-accent underline" href="/approvals/">Approvals</Link>; nothing is submitted before that.</p>{t.node}</Page>);
}

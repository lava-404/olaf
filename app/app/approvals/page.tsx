"use client";
import React from "react";
import { api } from "@/lib/api";
import type { Approval } from "@/lib/types";
import { Badge, Button, Card, Empty, Field, Page, fmtDate, useAsync, useToast } from "@/components/ui";

function EmailCard({ a, done }: { a: Approval; done: () => void }) {
  const [to, setTo] = React.useState(a.payload.to ?? ""); const [subject, setSubject] = React.useState(a.payload.subject ?? ""); const [body, setBody] = React.useState(a.payload.body ?? "");
  const t = useToast(); const pending = a.status === "pending";
  return (<div className="space-y-2">
    <Field label="To"><input value={to} disabled={!pending} onChange={(e) => setTo(e.target.value)} /></Field><Field label="Subject"><input value={subject} disabled={!pending} onChange={(e) => setSubject(e.target.value)} /></Field>
    <Field label="Message (exactly what will be sent)"><textarea rows={10} value={body} disabled={!pending} onChange={(e) => setBody(e.target.value)} /></Field>
    <p className="text-xs text-muted">{a.payload.attach_resume_id ? "Your tailored resume will be attached as a PDF." : "No attachment."}</p>
    {pending && <div className="flex gap-2"><Button onClick={async () => { await t.run(api.editEmailApproval(a.id, to, subject, body), "Saved"); done(); }}>Save edits</Button><Button variant="primary" onClick={async () => { await t.run(api.editEmailApproval(a.id, to, subject, body)); if (await t.run(api.approveExecute(a.id), "Email sent")) done(); else done(); }}>Approve & send</Button><Button variant="danger" onClick={async () => { await t.run(api.reject(a.id)); done(); }}>Reject</Button></div>}{t.node}</div>);
}

function AnswersCard({ a, done }: { a: Approval; done: () => void }) {
  const [ans, setAns] = React.useState<Record<string, string>>(a.payload.answers ?? {}); const t = useToast(); const pending = a.status === "pending";
  return (<div className="space-y-3"><p className="text-[13px] text-muted">The application asks for information olaf will not guess. Answer in your own words or choose an option. These answers are used only for this form.</p>
    {a.payload.questions.map((q: any) => <Field key={q.label} label={`${q.label}${q.sensitive ? "  (eligibility/demographic: your decision)" : ""}`}>
      {q.options?.length ? <select value={ans[q.label] ?? ""} disabled={!pending} onChange={(e) => setAns({ ...ans, [q.label]: e.target.value })}><option value="">Select…</option>{q.options.map((o: string) => <option key={o}>{o}</option>)}</select> : <input value={ans[q.label] ?? ""} disabled={!pending} onChange={(e) => setAns({ ...ans, [q.label]: e.target.value })} />}</Field>)}
    {pending && <div className="flex gap-2"><Button variant="primary" onClick={async () => { await t.run(api.editAnswers(a.id, ans)); await t.run(api.approveExecute(a.id), "Answers saved; the form was filled again"); done(); }}>Save answers & continue</Button><Button variant="danger" onClick={async () => { await t.run(api.reject(a.id)); done(); }}>Cancel</Button></div>}{t.node}</div>);
}

function SubmitCard({ a, done }: { a: Approval; done: () => void }) {
  const t = useToast(); const pending = a.status === "pending"; const filled: any[] = a.payload.preview?.filled ?? [];
  return (<div className="space-y-3"><p className="text-[13px] text-muted">The form is filled in a browser window that olaf controls. Nothing has been submitted. This is what is in the form right now:</p>
    <div className="rounded-md border border-line"><table className="w-full text-[12.5px]"><tbody>{filled.filter((f) => String(f.value ?? "").length > 0).map((f, i) => <tr key={i} className="border-b border-line/60 last:border-0"><td className="px-3 py-1.5 font-mono text-xs text-muted">{f.id}</td><td className="px-3">{String(f.value).slice(0, 200)}</td></tr>)}</tbody></table></div>
    {!!a.payload.left_blank?.length && <p className="text-xs text-muted">Left blank (optional or not verifiable): {a.payload.left_blank.join("; ")}</p>}
    <p className="text-xs text-muted">Resume uploaded: {a.payload.resume_file ?? "none"} · Page: {a.payload.url}</p>
    {pending && <div className="flex gap-2"><Button variant="primary" onClick={async () => { if (confirm("Submit this application now? This cannot be undone.")) { await t.run(api.approveExecute(a.id), "Submitted"); done(); } }}>Approve & submit</Button><Button variant="danger" onClick={async () => { await t.run(api.reject(a.id)); done(); }}>Reject</Button></div>}{t.node}</div>);
}

export default function Approvals() {
  const [filter, setFilter] = React.useState("pending");
  const { data, reload } = useAsync(() => api.approvals(filter === "all" ? undefined : filter), [filter]);
  return (<Page title="Approvals" sub="Everything olaf wants to do outside this app waits here until you approve it." actions={<select className="w-40" value={filter} onChange={(e) => setFilter(e.target.value)}>{["pending", "executed", "failed", "rejected", "all"].map((s) => <option key={s}>{s}</option>)}</select>}>
    {data?.length ? data.map((a) => <Card key={a.id} title={a.title} right={<span className="flex items-center gap-3 text-xs"><Badge v={a.status} /><span className="text-muted">{fmtDate(a.created_at)}</span></span>}>
      {a.kind === "send_email" ? <EmailCard a={a} done={reload} /> : a.kind === "sensitive_answer" ? <AnswersCard a={a} done={reload} /> : a.kind === "submit_application" ? <SubmitCard a={a} done={reload} /> : <pre className="text-xs">{JSON.stringify(a.payload, null, 2)}</pre>}
      {a.status === "failed" && <p className="mt-2 text-[13px] text-red-300">Failed: {a.result?.error}</p>}</Card>) : <Card><Empty>Nothing {filter === "all" ? "" : filter}. Approved actions and their results are kept here as a record.</Empty></Card>}</Page>);
}

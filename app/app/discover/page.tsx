"use client";
import React from "react";
import { api } from "@/lib/api";
import { JobTable } from "@/components/jobs";
import { Button, Card, Page, fmtDate, useAsync, useToast } from "@/components/ui";

function Companies() {
  const { data, reload } = useAsync(api.companies);
  const [f, setF] = React.useState({ name: "", ats: "greenhouse", token: "", url: "" });
  const t = useToast();
  return (<Card title="Job boards" right={<span className="text-xs text-muted">{data?.filter((c) => c.enabled).length ?? 0} enabled</span>}>
    <div className="mb-3 grid grid-cols-[1fr_9rem_1fr_auto] gap-2"><input placeholder="Company name" value={f.name} onChange={(e) => setF({ ...f, name: e.target.value })} /><select value={f.ats} onChange={(e) => setF({ ...f, ats: e.target.value })}><option value="greenhouse">Greenhouse</option><option value="lever">Lever</option><option value="ashby">Ashby</option><option value="smartrecruiters">SmartRecruiters</option></select><input placeholder="Board token (e.g. stripe)" value={f.token} onChange={(e) => setF({ ...f, token: e.target.value })} /><Button disabled={!f.name || !f.token} onClick={async () => { await t.run(api.addCompany(f.name, f.ats, f.token), "Board added"); reload(); }}>Add</Button></div>
    <div className="mb-3 grid grid-cols-[1fr_auto] gap-2"><input placeholder="…or paste a careers-page URL and olaf detects the job board" value={f.url} onChange={(e) => setF({ ...f, url: e.target.value })} /><Button disabled={!f.url} onClick={async () => { await t.run(api.addCompanyUrl(f.name || null, f.url), "Job board detected and added"); reload(); }}>Detect & add</Button></div>
    <div className="max-h-72 overflow-y-auto"><table className="w-full text-[13px]"><tbody>{data?.map((c) => <tr key={c.id} className="border-t border-line/60"><td className="py-1.5">{c.name}</td><td className="text-muted">{c.ats} / {c.board_token}</td><td className="text-xs">{c.last_error ? <span className="text-red-300" title={c.last_error}>failed: {c.last_error.slice(0, 40)}</span> : <span className="text-muted">{c.last_fetched_at ? `ok ${fmtDate(c.last_fetched_at)}` : "not fetched"}</span>}</td><td className="text-right"><label className="mr-3 text-xs text-muted"><input type="checkbox" className="!w-auto" checked={c.enabled} onChange={async (e) => { await api.setCompanyEnabled(c.id, e.target.checked); reload(); }} /> on</label>{!c.curated && <Button variant="ghost" onClick={async () => { await api.deleteCompany(c.id); reload(); }}>Remove</Button>}</td></tr>)}</tbody></table></div>
    {t.node}</Card>);
}

export default function Discover() { return (<Page title="Discover Jobs" sub="Jobs from public company job boards, ranked against your profile. Sources and dates are shown exactly as provided."><JobTable /><Companies /></Page>); }

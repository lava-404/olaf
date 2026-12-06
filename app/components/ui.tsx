"use client";
import React from "react";

export const cx = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(" ");
export function Card({ title, right, children, className }: { title?: string; right?: React.ReactNode; children: React.ReactNode; className?: string }) {
  return (<section className={cx("rounded-lg border border-line bg-panel", className)}>{(title || right) && <header className="flex items-center justify-between border-b border-line px-4 py-2.5"><h2 className="text-[13px] font-medium text-ink">{title}</h2>{right}</header>}<div className="p-4">{children}</div></section>);
}
export function Button({ variant = "default", className, ...p }: React.ButtonHTMLAttributes<HTMLButtonElement> & { variant?: "default" | "primary" | "danger" | "ghost" }) {
  const v = { default: "border-line bg-[#171b21] hover:border-accent/60", primary: "border-accent bg-accent text-black font-medium hover:brightness-110", danger: "border-red-900 bg-red-950/40 text-red-300 hover:border-red-500", ghost: "border-transparent hover:bg-[#171b21]" }[variant];
  return <button {...p} className={cx("rounded-md border px-3 py-1.5 text-[13px] transition disabled:opacity-40 disabled:pointer-events-none", v, className)} />;
}
const tone: Record<string, string> = { shortlisted: "text-accent", applied: "text-emerald-400", awaiting_approval: "text-amber-300", preparing: "text-amber-300", interview: "text-sky-300", offer: "text-emerald-300", rejected: "text-red-400", archived: "text-muted", discovered: "text-muted", pending: "text-amber-300", approved: "text-sky-300", executed: "text-emerald-400", failed: "text-red-400", completed: "text-emerald-400", running: "text-accent", cancelled: "text-muted", draft: "text-muted", sent: "text-emerald-400", pending_approval: "text-amber-300", submitted: "text-emerald-400", filled: "text-sky-300", unsupported: "text-red-300", not_started: "text-muted" };
export function Badge({ v }: { v: string }) { return <span className={cx("inline-flex items-center gap-1.5 text-xs", tone[v] ?? "text-muted")}><span className="h-1.5 w-1.5 rounded-full bg-current" />{v.replace(/_/g, " ")}</span>; }
export function Score({ v }: { v: number | null }) { if (v == null) return <span className="text-muted">–</span>; return <span className={cx("font-mono text-xs", v >= 75 ? "text-accent" : v >= 55 ? "text-ink" : "text-muted")}>{v.toFixed(0)}</span>; }
export function Field({ label, children, hint }: { label: string; children: React.ReactNode; hint?: string }) { return <label className="block space-y-1"><span className="text-xs text-muted">{label}</span>{children}{hint && <span className="block text-[11px] text-muted">{hint}</span>}</label>; }
export function Empty({ children }: { children: React.ReactNode }) { return <p className="py-8 text-center text-[13px] text-muted">{children}</p>; }
export function Toast({ msg, kind }: { msg: string; kind: "ok" | "err" }) { return <div role="status" className={cx("fixed bottom-4 right-4 z-50 max-w-sm rounded-md border px-3 py-2 text-[13px] shadow-lg", kind === "ok" ? "border-accent/40 bg-panel text-ink" : "border-red-800 bg-red-950 text-red-200")}>{msg}</div>; }
export function Page({ title, sub, actions, children }: { title: string; sub?: string; actions?: React.ReactNode; children: React.ReactNode }) {
  return (<div className="mx-auto max-w-6xl space-y-4 p-6"><div className="flex items-end justify-between"><div><h1 className="text-lg font-semibold tracking-tight">{title}</h1>{sub && <p className="text-[13px] text-muted">{sub}</p>}</div><div className="flex gap-2">{actions}</div></div>{children}</div>);
}
export function useAsync<T>(fn: () => Promise<T>, deps: unknown[] = []) {
  const [data, setData] = React.useState<T | null>(null); const [err, setErr] = React.useState<string | null>(null); const [n, setN] = React.useState(0);
  React.useEffect(() => { let on = true; fn().then((d) => on && (setData(d), setErr(null))).catch((e) => on && setErr(String(e.message ?? e))); return () => { on = false; }; }, [...deps, n]); // eslint-disable-line react-hooks/exhaustive-deps
  return { data, err, reload: () => setN((x) => x + 1) };
}
export function useToast() {
  const [t, setT] = React.useState<{ msg: string; kind: "ok" | "err" } | null>(null);
  const show = (msg: string, kind: "ok" | "err" = "ok") => { setT({ msg, kind }); setTimeout(() => setT(null), 4500); };
  const run = async <R,>(p: Promise<R>, okMsg?: string): Promise<R | undefined> => { try { const r = await p; if (okMsg) show(okMsg); return r; } catch (e: any) { show(String(e.message ?? e), "err"); } };
  return { node: t && <Toast {...t} />, show, run };
}
export const fmtDate = (s: string | null) => (s ? new Date(s).toLocaleDateString(undefined, { month: "short", day: "numeric" }) : "–");

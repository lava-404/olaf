"use client";
import Link from "next/link";
import { usePathname, useRouter } from "next/navigation";
import React from "react";
import { api, inTauri, onEvent, startup } from "@/lib/api";
import { cx } from "./ui";

const nav = [["/", "Overview"], ["/discover/", "Discover Jobs"], ["/shortlisted/", "Shortlisted"], ["/applications/", "Applications"], ["/approvals/", "Approvals"], ["/resume/", "Resume Studio"], ["/writing/", "Writing DNA"], ["/email/", "Email & Outreach"], ["/settings/", "Settings"]] as const;

export function Shell({ children }: { children: React.ReactNode }) {
  const path = usePathname(); const router = useRouter();
  const [boot, setBoot] = React.useState<{ ready: boolean; message: string; error: string | null }>({ ready: !inTauri(), message: "Starting…", error: null });
  React.useEffect(() => { if (boot.ready) return; const t = setInterval(() => startup().then(setBoot).catch(() => {}), 400); return () => clearInterval(t); }, [boot.ready]);
  const [pending, setPending] = React.useState(0); const [last, setLast] = React.useState<string | null>(null);
  const refresh = React.useCallback(() => api.dashboard().then((d) => setPending(d.stats.pending_approvals)).catch(() => {}), []);
  React.useEffect(() => { refresh(); let off = () => {}; onEvent((e) => { setLast(e.title); refresh(); }).then((f) => (off = f)); const t = setInterval(refresh, 15000);
    // Clicking a native notification brings the app to the front; jump to the most recent notification's screen.
    const onFocus = () => api.notifications().then((n) => { const x = n.find((m) => !m.read && Date.now() - new Date(m.created_at).getTime() < 90_000); if (x) router.push(x.route); }).catch(() => {});
    window.addEventListener("focus", onFocus); return () => { off(); clearInterval(t); window.removeEventListener("focus", onFocus); }; }, [refresh, router]);
  if (!boot.ready) return (<div className="flex h-screen flex-col items-center justify-center gap-3 text-center"><div className="text-lg font-semibold"><span className="text-accent">●</span> olaf</div><p className="max-w-sm text-[13px] text-muted">{boot.error ? `olaf could not start: ${boot.error}` : boot.message}</p>{boot.error && <button className="rounded-md border border-line px-3 py-1.5 text-[13px]" onClick={() => location.reload()}>Retry</button>}</div>);
  return (
    <div className="flex h-screen">
      <aside className="flex w-52 shrink-0 flex-col border-r border-line bg-[#0d1014] px-2 py-3">
        <div className="px-3 pb-4 pt-1 text-[15px] font-semibold tracking-tight"><span className="text-accent">●</span> olaf</div>
        <nav className="space-y-0.5">{nav.map(([href, label]) => {
          const active = href === "/" ? path === "/" : path.startsWith(href.slice(0, -1));
          return <Link key={href} href={href} className={cx("flex items-center justify-between rounded-md px-3 py-1.5 text-[13px]", active ? "bg-[#171b21] text-ink" : "text-muted hover:text-ink")}>{label}{label === "Approvals" && pending > 0 && <span className="rounded bg-accent px-1.5 text-[11px] font-semibold text-black">{pending}</span>}</Link>; })}</nav>
        <div className="mt-auto px-3 text-[11px] text-muted">{last && <p className="mb-2 truncate" title={last}>● {last}</p>}local-first · nothing leaves this Mac unless you approve it</div>
      </aside>
      <main className="min-w-0 flex-1 overflow-y-auto">{!inTauri() && <div className="border-b border-amber-900 bg-amber-950/40 px-4 py-1.5 text-center text-xs text-amber-200">Preview mode: sample data only. Run the desktop app for real functionality.</div>}{children}</main>
    </div>
  );
}

// Preview mode (outside the desktop app): static sample data so the UI can be developed and screenshotted.
// Nothing is executed and nothing is saved. The desktop app never uses this.
const now = new Date().toISOString();
const comp = (name: string, weight: number, fraction: number, detail: string, matched: string[] = [], missing: string[] = []) => ({ name, weight, fraction, points: Math.round(weight * fraction * 10) / 10, detail, matched, missing });
const jobs = [
  { id: "j1", source: "greenhouse", company_name: "Acme", title: "Backend Software Engineer", location: "Remote - India", remote_type: "remote", employment_type: "full_time", description_text: "Build Rust services on PostgreSQL.", job_url: "https://example.test/j1", apply_url: "https://example.test/j1", published_at: now, discovered_at: now, score: 84.5, application_status: "shortlisted",
    breakdown: { total: 84.5, excluded: [], summary: "Strong on skills, title, location", components: [comp("Skills", 35, 1, "2 of 3 technologies in the posting match your skills", ["postgresql", "rust"], ["docker"]), comp("Title", 25, 0.9, "'Backend Software Engineer' ~ your target 'Software Engineer'"), comp("Experience", 15, 0.8, "asks for 1+ years, you have ~0.3"), comp("Location", 10, 1, "Remote role"), comp("Employment type", 5, 0.6, "No employment-type preference set."), comp("Recency", 10, 1, "2 day(s) since published")] } },
  { id: "j2", source: "lever", company_name: "Globex", title: "Full Stack Engineer", location: "Mumbai, India", remote_type: "hybrid", employment_type: "full_time", description_text: "TypeScript, React.", job_url: "https://example.test/j2", apply_url: "https://example.test/j2", published_at: null, discovered_at: now, score: 67.2, application_status: null, breakdown: null },
];
const approvals = [{ id: "a1", kind: "send_email", application_id: null, job_id: "j1", title: "Send email to sam@acme.test (Backend Software Engineer at Acme)", payload: { to: "sam@acme.test", subject: "Backend Software Engineer - Lavanya", body: "Hi Sam,\n\nI built a Rust service on PostgreSQL ...\n\nBest,\nLavanya" }, status: "pending", result: null, created_at: now }];
const data: Record<string, unknown> = {
  dashboard: { stats: { total_jobs: 128, new_last_7d: 34, high_match: 9, by_status: [["shortlisted", 6], ["awaiting_approval", 1], ["applied", 3]], pending_approvals: 1, follow_ups_due: 1, companies: 21 }, run_state: "idle", tasks: [{ id: "t1", kind: "job_search", status: "completed", progress: 1, message: "34 new jobs, 6 shortlisted, 5 prepared", started_at: now }], unread: 2, models_installed: 0, model_loaded: null, last_summary: null, has_profile: true },
  list_jobs: { rows: jobs, total: 2 }, list_companies: [{ id: "c1", name: "Acme", ats: "greenhouse", board_token: "acme", curated: true, enabled: true, last_fetched_at: now, last_error: null }, { id: "c2", name: "Broken Co", ats: "lever", board_token: "broken", curated: false, enabled: true, last_fetched_at: now, last_error: "board not found (404)" }],
  get_prefs: { titles: ["Software Engineer"], skills: ["Rust", "TypeScript"], experience_level: "junior", employment_types: [], remote_types: [], locations: ["Mumbai"], min_salary: null, excluded_companies: [], industries: [], max_job_age_days: 30, shortlist_threshold: 60 },
  get_settings: { auto_start_discovery: false, discovery_interval_minutes: 0, notifications_enabled: true, writing_dna_enabled: false, communication_style: "concise", preferred_model: null, browser_preference: "prefer_installed", max_prepare_per_run: 5, model_idle_unload_minutes: 5 },
  get_profile: { contact: { full_name: "Lavanya Test", email: "lav@example.test", phone: null, location: "Mumbai" }, summary: "Fullstack developer.", education: [], experience: [], projects: [], skills: [{ id: "s1", name: "Rust" }], achievements: [], certifications: [], links: [] },
  list_applications: { rows: [{ application: { id: "ap1", job_id: "j1", status: "shortlisted", match_score: 84.5, tailored_resume_id: "v1", cold_email_id: "e1", form_state: "not_started", applied_at: null, follow_up_at: null, notes: "" }, company_name: "Acme", title: "Backend Software Engineer", job_url: "https://example.test/j1", source: "greenhouse", discovered_at: now, published_at: now }], total: 1 },
  list_approvals: approvals, list_emails: [], follow_ups_due: [], list_samples: [], get_writing_profile: null, list_notifications: [{ id: "n1", kind: "new_jobs", title: "9 high-relevance jobs found", body: "34 new, 6 shortlisted", route: "/shortlisted", read: false, created_at: now }],
  gmail_status: { configured: false, connected: false, email: null }, browser_status: { installed: "Google Chrome", managed: null }, db_backups: [], diagnostics: { rss_kib: 90000, version: "0.1.0", os: "preview", pg_port: 0 },
  model_catalog: [{ id: "qwen2.5-3b", name: "Qwen2.5 3B Instruct (Q4_K_M)", description: "Balanced default.", approx_size_bytes: 2254857830, approx_ram_bytes: 3758096384, installed: false, filename: "qwen.gguf", compat: { ok: true, warnings: [] } }],
  startup_status: { ready: true, message: "ready", error: null },
  list_resume_versions: [], compare_resume: [],
};
export async function mockCall(cmd: string, _args: Record<string, unknown>): Promise<unknown> {
  await new Promise((r) => setTimeout(r, 40));
  return cmd in data ? data[cmd] : null;
}

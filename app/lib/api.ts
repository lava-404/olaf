import type * as T from "./types";
import { mockCall } from "./mock";

export const inTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export async function call<R = any>(cmd: string, args: Record<string, unknown> = {}): Promise<R> {
  if (!inTauri()) return mockCall(cmd, args) as Promise<R>; // preview mode: sample data, nothing is executed
  const { invoke } = await import("@tauri-apps/api/core");
  try { return await invoke<R>(cmd, args); } catch (e: any) { throw new Error(typeof e === "string" ? e : e?.message ?? String(e)); }
}

export async function onEvent(handler: (e: { kind: string; title: string; body: string; route: string }) => void): Promise<() => void> {
  if (!inTauri()) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen<any>("olaf-event", (ev) => handler(ev.payload));
}

export async function pickFile(filters: { name: string; extensions: string[] }[]): Promise<string | null> {
  if (!inTauri()) return null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ multiple: false, directory: false, filters });
  return typeof r === "string" ? r : null;
}
export async function pickSavePath(defaultPath: string): Promise<string | null> {
  if (!inTauri()) return null;
  const { save } = await import("@tauri-apps/plugin-dialog");
  return (await save({ defaultPath })) ?? null;
}

export const startup = () => call<{ ready: boolean; message: string; error: string | null }>("startup_status");

export const api = {
  dashboard: () => call<T.Dashboard>("dashboard"),
  listJobs: (q: Record<string, unknown>) => call<{ rows: T.Job[]; total: number }>("list_jobs", { query: q }),
  shortlist: (id: string) => call<T.Application>("shortlist_job", { jobId: id }),
  startSearch: () => call<string>("start_job_search"),
  pause: () => call("pause_search"), resume: () => call("resume_search"), cancel: () => call("cancel_search"),
  companies: () => call<T.Company[]>("list_companies"),
  addCompany: (name: string, ats: string, token: string) => call("add_company", { name, ats, token }),
  addCompanyUrl: (name: string | null, url: string) => call("add_company_url", { name, url }),
  setCompanyEnabled: (id: string, enabled: boolean) => call("set_company_enabled", { id, enabled }),
  deleteCompany: (id: string) => call("delete_company", { id }),
  prefs: () => call<T.Prefs>("get_prefs"), setPrefs: (prefs: T.Prefs) => call("set_prefs", { prefs }),
  settings: () => call<T.Settings>("get_settings"), setSettings: (settings: T.Settings) => call("set_settings", { settings }),
  profile: () => call<T.Profile | null>("get_profile"), saveProfile: (profile: T.Profile) => call("save_profile", { profile }),
  importResume: (path: string, replace: boolean) => call<{ profile: T.Profile; warnings: string[] }>("import_resume", { path, replace }),
  applications: (q: Record<string, unknown>) => call<{ rows: T.AppItem[]; total: number }>("list_applications", { query: q }),
  setStatus: (id: string, status: string) => call("set_application_status", { id, status }),
  markApplied: (id: string) => call("mark_applied_myself", { id }),
  setNotes: (id: string, notes: string) => call("set_application_notes", { id, notes }),
  prepareApplication: (id: string, answers: Record<string, string>) => call<{ outcome: string; detail: string }>("prepare_application", { id, answers }),
  tailor: (jobId: string) => call<any>("tailor_job", { jobId }),
  resumeVersions: (jobId: string) => call<any[]>("list_resume_versions", { jobId }),
  compare: (versionId: string) => call<{ tag: string; text: string }[]>("compare_resume", { versionId }),
  saveEdited: (versionId: string, resume: any) => call<any>("save_edited_resume", { versionId, resume }),
  exportResume: (versionId: string, format: string, path: string) => call("export_resume", { versionId, format, path }),
  samples: () => call<any[]>("list_samples"), addSample: (label: string, content: string) => call("add_sample", { label, content }),
  addSampleFile: (path: string) => call("add_sample_file", { path }), deleteSample: (id: string) => call("delete_sample", { id }),
  analyze: () => call<any>("analyze_writing"), writingProfile: () => call<any | null>("get_writing_profile"), saveWriting: (p: any) => call("save_writing_profile", { profile: p }), deleteDna: () => call("delete_writing_dna"),
  emails: () => call<T.Email[]>("list_emails"),
  genEmail: (jobId: string, kind: string, recipientName: string | null, recipientEmail: string | null, attach: string | null) => call<T.Email>("generate_email", { jobId, kind, recipientName, recipientEmail, attach }),
  updateEmail: (id: string, to: string | null, subject: string, body: string) => call("update_email", { id, to, subject, body }),
  requestEmailApproval: (id: string) => call("request_email_approval", { id }),
  followUps: () => call<T.Application[]>("follow_ups_due"), prepareFollowUp: (appId: string, to: string | null) => call("prepare_follow_up", { appId, to }),
  approvals: (status?: string) => call<T.Approval[]>("list_approvals", { status: status ?? null }),
  editEmailApproval: (id: string, to: string, subject: string, body: string) => call("edit_email_approval", { id, to, subject, body }),
  editAnswers: (id: string, answers: Record<string, string>) => call("edit_answers", { id, answers }),
  approveExecute: (id: string) => call("approve_and_execute", { id }), reject: (id: string) => call("reject_approval", { id }),
  gmail: () => call<{ configured: boolean; connected: boolean; email: string | null }>("gmail_status"), gmailConnect: () => call("gmail_connect"), gmailDisconnect: () => call("gmail_disconnect"),
  models: () => call<T.ModelInfo[]>("model_catalog"), downloadModel: (id: string) => call("download_model", { id }), cancelDownload: () => call("cancel_download"),
  removeModel: (filename: string) => call("remove_model", { filename }), selectModel: (filename: string) => call("select_model", { filename }), importModel: (path: string) => call("import_model", { path }), unloadModel: () => call("unload_model"),
  browser: () => call<{ installed: string | null; managed: string | null }>("browser_status"), installChromium: (consent: boolean) => call("install_chromium", { consent }),
  exportData: (path: string) => call("export_data", { path }), deleteAll: (includeJobs: boolean) => call("delete_all_data", { includeJobs }),
  backup: () => call<string>("db_backup"), backups: () => call<string[]>("db_backups"),
  notifications: () => call<T.Notification[]>("list_notifications"), markRead: () => call("mark_notifications_read"),
  diagnostics: () => call<{ rss_kib: number | null; version: string; os: string; pg_port: number }>("diagnostics"),
};

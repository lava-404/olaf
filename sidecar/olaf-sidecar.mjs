// olaf automation sidecar. Started only when an application workflow needs a browser; exits when stdin closes.
// Protocol: one JSON object per line on stdin -> one JSON line on stdout: {id, ok, data} | {id, ok:false, error}.
// Never logs field values (personal data). Never solves CAPTCHAs. `submit` requires a prior `arm_submit`.
import { chromium } from "playwright-core";
import readline from "node:readline";

let browser = null, context = null, page = null, armedToken = null;
const log = (...a) => process.stderr.write(a.join(" ") + "\n");

const DETECT = () => {
  const isVisible = (el) => {
    const r = el.getBoundingClientRect(); const s = getComputedStyle(el);
    if (s.display === "none" || s.visibility === "hidden" || parseFloat(s.opacity) === 0) return false;
    if (el.closest("[aria-hidden='true']")) return false;
    if (r.width < 2 || r.height < 2) return false;
    if (r.right < 0 || r.bottom < 0 || r.left < -500 || r.top < -500) return false; // off-screen honeypots
    if (el.tabIndex === -1 && /honey|trap|bot-field/i.test(el.name + el.id + el.className)) return false;
    return true;
  };
  const text = (n) => (n?.innerText || n?.textContent || "").replace(/\s+/g, " ").trim();
  const labelFor = (el) => {
    const parts = [];
    if (el.labels?.length) parts.push(...[...el.labels].map(text));
    const lb = el.getAttribute("aria-labelledby"); if (lb) parts.push(...lb.split(/\s+/).map((i) => text(document.getElementById(i))));
    if (el.getAttribute("aria-label")) parts.push(el.getAttribute("aria-label"));
    const wrap = el.closest("label"); if (wrap) parts.push(text(wrap));
    const fs = el.closest("fieldset"); const lg = fs?.querySelector("legend"); if (lg && ["radio", "checkbox"].includes(el.type)) parts.push(text(lg));
    if (!parts.filter(Boolean).length) { const prev = el.previousElementSibling; if (prev && prev.tagName !== "INPUT") parts.push(text(prev)); }
    if (!parts.filter(Boolean).length && el.placeholder) parts.push(el.placeholder);
    return (parts.filter(Boolean)[0] || el.name || el.id || "").slice(0, 200);
  };
  const out = []; const groups = new Map(); let n = 0;
  const submitBtn = [...document.querySelectorAll("button[type=submit], input[type=submit], button")].find((b) => /submit|apply|send application/i.test(text(b) + (b.value || "")) && isVisible(b));
  document.querySelectorAll("input, textarea, select").forEach((el) => {
    const type = el.tagName === "SELECT" ? "select" : el.tagName === "TEXTAREA" ? "textarea" : (el.type || "text").toLowerCase();
    if (["hidden", "submit", "button", "image", "reset"].includes(type)) return;
    if (type !== "file" && !isVisible(el)) return;
    if ((type === "radio" || type === "checkbox") && el.name && type === "radio") {
      if (groups.has(el.name)) { groups.get(el.name).options.push({ value: el.value, label: text(el.labels?.[0]) || el.value, olafId: (el.setAttribute("data-olaf-id", "f" + n++), el.getAttribute("data-olaf-id")) }); return; }
    }
    const id = "f" + n++; el.setAttribute("data-olaf-id", id);
    const f = { id, type, name: el.name || "", label: labelFor(el), required: el.required || el.getAttribute("aria-required") === "true" || /\*/.test(labelFor(el)), options: [] };
    if (type === "select") f.options = [...el.options].filter((o) => o.value !== "").map((o) => ({ value: o.value, label: text(o) }));
    if (type === "radio") { f.options = [{ value: el.value, label: text(el.labels?.[0]) || el.value, olafId: id }]; groups.set(el.name, f); }
    out.push(f);
  });
  const frames = [...document.querySelectorAll("iframe")].map((i) => i.src || "");
  const html = document.documentElement.innerHTML.slice(0, 400000);
  const captcha = frames.some((s) => /recaptcha|hcaptcha|turnstile|captcha/i.test(s)) || !!document.querySelector(".g-recaptcha, .h-captcha, [data-sitekey], .cf-turnstile") || /verify you are (a )?human|checking your browser/i.test(document.body.innerText.slice(0, 3000));
  const login = !!document.querySelector("input[type=password]");
  return { fields: out, captcha, login, hasSubmit: !!submitBtn, formCount: document.forms.length, title: document.title, url: location.href };
};

const handlers = {
  async launch({ executablePath, headless = true }) {
    if (browser) return { reused: true };
    browser = await chromium.launch({ executablePath, headless, args: ["--no-sandbox", "--disable-dev-shm-usage", "--disable-gpu"] });
    context = await browser.newContext({ acceptDownloads: false, serviceWorkers: "block" });
    context.on("dialog", (d) => d.dismiss().catch(() => {}));
    return { version: browser.version() };
  },
  async open({ url, timeoutMs = 30000 }) {
    if (!/^https?:\/\//i.test(url)) throw new Error("only http(s) URLs can be opened");
    page = await context.newPage();
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: timeoutMs });
    await page.waitForTimeout(400);
    armedToken = null;
    return { url: page.url(), title: await page.title() };
  },
  async detect() { return await page.evaluate(DETECT); },
  async fill({ values }) {
    let filled = 0;
    for (const v of values) {
      const loc = page.locator(`[data-olaf-id="${v.id}"]`);
      if ((await loc.count()) !== 1) throw new Error("unknown field " + v.id);
      const tag = await loc.evaluate((e) => e.tagName.toLowerCase() + ":" + (e.type || ""));
      if (tag.startsWith("select")) await loc.selectOption(String(v.value));
      else if (/checkbox|radio/.test(tag)) { v.checked ? await loc.check() : await loc.uncheck(); }
      else await loc.fill(String(v.value));
      filled++;
    }
    return { filled };
  },
  async upload({ fieldId, path }) {
    const loc = page.locator(`[data-olaf-id="${fieldId}"]`);
    if ((await loc.count()) !== 1) throw new Error("unknown file field");
    await loc.setInputFiles(path, { timeout: 15000 });
    return { uploaded: true };
  },
  // Read back what is currently in the form so the user reviews the REAL state before approving.
  async snapshot({ screenshotPath }) {
    const values = await page.evaluate(() => [...document.querySelectorAll("[data-olaf-id]")].map((e) => ({ id: e.getAttribute("data-olaf-id"), type: (e.type || e.tagName).toLowerCase(), value: e.type === "file" ? [...(e.files || [])].map((f) => f.name).join(", ") : e.type === "checkbox" || e.type === "radio" ? String(e.checked) : e.value })));
    if (screenshotPath) await page.screenshot({ path: screenshotPath, fullPage: true });
    return { values };
  },
  async arm_submit({ token }) { armedToken = token; return { armed: true }; },
  async submit({ token }) {
    if (!armedToken || token !== armedToken) throw new Error("submit refused: not armed with an approval token");
    armedToken = null; // single use
    const btn = page.locator("button[type=submit], input[type=submit], button").filter({ hasText: /submit|apply|send application/i }).first();
    const target = (await btn.count()) ? btn : page.locator("input[type=submit]").first();
    await Promise.all([page.waitForLoadState("domcontentloaded").catch(() => {}), target.click({ timeout: 10000 })]);
    await page.waitForTimeout(800);
    return { url: page.url(), title: await page.title(), text: (await page.evaluate(() => document.body.innerText)).slice(0, 400) };
  },
  async close() { armedToken = null; try { await browser?.close(); } catch {} browser = null; context = null; page = null; return {}; },
};

const rl = readline.createInterface({ input: process.stdin });
let chain = Promise.resolve();
rl.on("line", (line) => {
  let msg; try { msg = JSON.parse(line); } catch { return; }
  // `close` must preempt a running command (cancel button); everything else is serialized.
  const run = async () => {
    try {
      const h = handlers[msg.cmd]; if (!h) throw new Error("unknown command " + msg.cmd);
      const data = await h(msg);
      process.stdout.write(JSON.stringify({ id: msg.id, ok: true, data }) + "\n");
    } catch (e) { process.stdout.write(JSON.stringify({ id: msg.id, ok: false, error: String(e.message || e).split("\n")[0] }) + "\n"); }
  };
  if (msg.cmd === "close") { run(); } else { chain = chain.then(run); }
});
rl.on("close", async () => { try { await browser?.close(); } catch {} process.exit(0); });

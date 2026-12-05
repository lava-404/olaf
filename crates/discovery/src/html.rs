//! Minimal HTML -> text for job descriptions. Descriptions are untrusted: the output is plain text
//! (no tags, no scripts) and is later wrapped as data in prompts, never as instructions.

use once_cell::sync::Lazy;
use regex::Regex;

static SCRIPT_STYLE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?is)<(script|style)[^>]*>.*?</\s*(script|style)\s*>").unwrap());
static BLOCK_BREAK: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)</?\s*(p|div|br|li|ul|ol|h[1-6]|tr|table|section|article|blockquote)\b[^>]*>").unwrap());
static TAG: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?s)<[^>]*>").unwrap());
static SPACES: Lazy<Regex> = Lazy::new(|| Regex::new(r"[ \t\u{00a0}]+").unwrap());
static BLANKS: Lazy<Regex> = Lazy::new(|| Regex::new(r"\n[ \t]*(\n[ \t]*)+").unwrap());
static NUMERIC: Lazy<Regex> = Lazy::new(|| Regex::new(r"&#(x[0-9a-fA-F]+|[0-9]+);").unwrap());

pub fn decode_entities(s: &str) -> String {
    let s = NUMERIC.replace_all(s, |c: &regex::Captures| {
        let g = &c[1];
        let n = if let Some(h) = g.strip_prefix('x') { u32::from_str_radix(h, 16).ok() } else { g.parse::<u32>().ok() };
        n.and_then(char::from_u32).map(|ch| ch.to_string()).unwrap_or_default()
    });
    s.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&apos;", "'")
        .replace("&rsquo;", "\u{2019}").replace("&lsquo;", "\u{2018}").replace("&ndash;", "\u{2013}").replace("&mdash;", "\u{2014}")
        .replace("&amp;", "&")
}

/// `html` may be entity-escaped HTML (Greenhouse returns `&lt;p&gt;...`); pass `unescape_first = true` then.
pub fn html_to_text(html: &str, unescape_first: bool) -> String {
    let mut s = if unescape_first { decode_entities(html) } else { html.to_string() };
    s = SCRIPT_STYLE.replace_all(&s, " ").into_owned();
    s = s.replace("<li>", "\n- ").replace("<LI>", "\n- ");
    s = BLOCK_BREAK.replace_all(&s, "\n").into_owned();
    s = TAG.replace_all(&s, "").into_owned();
    s = decode_entities(&s);
    s = SPACES.replace_all(&s, " ").into_owned();
    s = s.lines().map(|l| l.trim()).collect::<Vec<_>>().join("\n");
    BLANKS.replace_all(&s, "\n\n").trim().to_string()
}

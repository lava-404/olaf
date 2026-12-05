//! Grounding checks: every rewritten claim must be derivable from the user's verified profile.
//! These are conservative, deterministic checks (numbers, technologies, proper nouns, URLs/emails, length).

use jobpilot_core::profile::Profile;
use jobpilot_ranking::skills;
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::BTreeSet;

static NUM: Lazy<Regex> = Lazy::new(|| Regex::new(r"\d[\d,]*(?:\.\d+)?").unwrap());
static URL_OR_EMAIL: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)(https?://\S+|www\.\S+|[\w.+-]+@[\w-]+\.[\w.-]+)").unwrap());
static CAP_WORD: Lazy<Regex> = Lazy::new(|| Regex::new(r"\b[A-Z][A-Za-z0-9+#.-]{2,}\b").unwrap());
static PLACEHOLDER: Lazy<Regex> = Lazy::new(|| Regex::new(r"(\[[^\]]{2,40}\]|\{[^}]{2,40}\}|<[A-Za-z ]{2,30}>|\bXX+\b|lorem ipsum)").unwrap());

pub fn numbers(s: &str) -> BTreeSet<String> {
    NUM.find_iter(s).map(|m| m.as_str().trim_end_matches(&[',', '.'][..]).replace(',', "")).collect()
}

pub fn words(s: &str) -> usize {
    s.split_whitespace().count()
}

const COMMON_CAPS: &[&str] = &["the", "and", "with", "for", "using", "built", "led", "developed", "designed", "implemented", "created", "managed", "improved", "reduced", "increased", "worked", "collaborated", "delivered", "shipped", "optimized", "contributed", "i", "my", "monday", "tuesday", "wednesday", "thursday", "friday", "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december", "hello", "hi", "dear", "thanks", "thank", "best", "regards", "resume", "attached", "role", "team", "position", "engineer", "developer", "software", "backend", "frontend", "fullstack", "intern", "internship"];

/// All text of the profile lower-cased, for membership tests of proper nouns and numbers.
pub fn profile_corpus(p: &Profile) -> String {
    serde_json::to_string(p).unwrap_or_default().to_lowercase()
}

/// Reasons `new_text` is not supported by `source_text` + the allowed technology set.
/// `allowed_skills` are canonical skill names that this specific claim may mention.
pub fn check_rewrite(source_text: &str, new_text: &str, allowed_skills: &BTreeSet<String>, profile_corpus_lc: &str) -> Vec<String> {
    let mut v = vec![];
    let new_text = new_text.trim();
    if new_text.is_empty() || words(new_text) < 3 { v.push("rewrite is empty or too short".into()); return v; }
    if words(new_text) as f64 > words(source_text) as f64 * 1.6 + 8.0 { v.push("rewrite is much longer than the original (likely added content)".into()); }
    let src_nums = numbers(source_text);
    for n in numbers(new_text) { if !src_nums.contains(&n) { v.push(format!("number '{n}' does not appear in the original bullet")); } }
    let src_skills = skills::extract(source_text);
    for s in skills::extract(new_text) {
        if !src_skills.contains(&s) && !allowed_skills.contains(&s) { v.push(format!("technology '{s}' is not supported by this item")); }
    }
    let src_lc = source_text.to_lowercase();
    for m in URL_OR_EMAIL.find_iter(new_text) { if !src_lc.contains(&m.as_str().to_lowercase()) { v.push("contains a URL/email not in the original".into()); } }
    if PLACEHOLDER.is_match(new_text) { v.push("contains a template placeholder".into()); }
    for c in CAP_WORD.find_iter(new_text) {
        let w = c.as_str();
        let lw = w.to_lowercase();
        if COMMON_CAPS.contains(&lw.as_str()) { continue; }
        // sentence-initial capitalization of ordinary words is fine
        let start = c.start() == 0;
        if !profile_corpus_lc.contains(&lw) && !(start && lw.chars().all(|ch| ch.is_alphabetic()) && lw.len() < 12) {
            v.push(format!("name '{w}' does not appear anywhere in your profile"));
        }
    }
    v
}

/// Free-form claims (summary, email body): numbers and technologies must come from the profile.
/// `extra_numbers`/`extra_text_lc` allow referencing facts about the *job* (e.g. its title/company).
pub fn check_claims(text: &str, profile: &Profile, extra_numbers: &BTreeSet<String>, max_words: usize) -> Vec<String> {
    let mut v = vec![];
    let corpus = profile_corpus(profile);
    if words(text) > max_words { v.push(format!("longer than {max_words} words")); }
    let prof_nums = numbers(&corpus);
    for n in numbers(text) { if !prof_nums.contains(&n) && !extra_numbers.contains(&n) { v.push(format!("number '{n}' is not in your profile")); } }
    let mine: BTreeSet<String> = profile.skill_names().iter().map(|s| skills::canonicalize(s)).collect();
    let in_bullets = skills::extract(&corpus);
    for s in skills::extract(text) {
        if !mine.contains(&s) && !in_bullets.contains(&s) { v.push(format!("technology '{s}' is not in your profile")); }
    }
    let prof_urls: String = profile.links.iter().map(|l| l.url.to_lowercase()).chain(profile.contact.email.iter().map(|e| e.to_lowercase())).collect::<Vec<_>>().join(" ");
    for m in URL_OR_EMAIL.find_iter(text) { if !prof_urls.contains(&m.as_str().to_lowercase()) { v.push("contains a URL/email that is not in your profile".into()); } }
    if PLACEHOLDER.is_match(text) { v.push("contains a template placeholder".into()); }
    v
}

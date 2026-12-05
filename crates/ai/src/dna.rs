//! Writing DNA: deterministic style analysis of the user's own writing samples.
//! No model is involved (keeps it fast, inspectable and editable); the result is a structured,
//! user-editable profile that is injected into the email prompt.

use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WritingProfile {
    pub sample_count: usize,
    pub word_count: usize,
    pub avg_sentence_words: f64,
    /// 0 = very casual, 1 = very formal
    pub formality: f64,
    /// 0 = indirect / softened, 1 = very direct
    pub directness: f64,
    /// 0 = hedged, 1 = confident
    pub confidence: f64,
    pub uses_contractions: bool,
    pub exclamation_rate: f64,
    pub question_rate: f64,
    pub type_token_ratio: f64,
    pub greetings: Vec<String>,
    pub sign_offs: Vec<String>,
    pub favorite_phrases: Vec<String>,
    /// Free-form notes the user can add/edit ("never use 'synergy'").
    pub notes: String,
    /// "short" (<90 words) | "medium" | "long" typical paragraph/email length
    pub typical_length: String,
}

static SENT: Lazy<Regex> = Lazy::new(|| Regex::new(r"[.!?]+(\s+|$)").unwrap());
static WORD: Lazy<Regex> = Lazy::new(|| Regex::new(r"[A-Za-z][A-Za-z'’-]*").unwrap());
static GREETING: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?im)^\s*(hi|hello|hey|dear|good (?:morning|afternoon|evening)|greetings)\b([^\n,!]{0,40})([,!]?)\s*$").unwrap());
static SIGNOFF: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?im)(?:^\s*|[.!?]\s+)((?:best(?: regards| wishes)?|regards|kind regards|warm regards|sincerely|thanks(?: so much| again)?|thank you|cheers|many thanks|yours (?:truly|sincerely)|respectfully)[,!]?)\s*$").unwrap());
static CONTRACTION: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\b\w+(?:n't|'re|'ve|'ll|'m|'d|’re|’ve|’ll|’m|’d|n’t)\b").unwrap());

const HEDGES: &[&str] = &["maybe", "perhaps", "i think", "i guess", "sort of", "kind of", "possibly", "might", "i was wondering", "if possible", "sorry to bother", "just wanted", "hopefully", "i hope", "apologize", "if you have time", "no worries if"];
const CONFIDENT: &[&str] = &["i built", "i led", "i shipped", "i designed", "i will", "i can", "i have", "i'm confident", "i delivered", "i created", "my work", "i am excited to", "i would love to"];
const FORMAL: &[&str] = &["dear", "sincerely", "regards", "kindly", "furthermore", "therefore", "i am writing to", "i would like to", "please find", "attached", "pleased", "opportunity", "respectfully"];
const CASUAL: &[&str] = &["hey", "hi ", "thanks!", "cheers", "btw", "awesome", "cool", "super", "stuff", "gonna", "wanna", "yeah"];
const DIRECT: &[&str] = &["i want", "i'm applying", "i am applying", "i'd like to", "can we", "let me know", "i'm reaching out", "i am reaching out", "here's", "specifically", "my ask"];

fn count_phrases(text_l: &str, phrases: &[&str]) -> usize {
    phrases.iter().map(|p| text_l.matches(p).count()).sum()
}

fn ratio(pos: usize, neg: usize, default: f64) -> f64 {
    if pos + neg == 0 { default } else { pos as f64 / (pos + neg) as f64 }
}

/// Analyze samples. Errors only when there is too little text to say anything honest.
pub fn analyze(samples: &[String]) -> Result<WritingProfile, String> {
    let all: String = samples.join("\n\n");
    let words: Vec<String> = WORD.find_iter(&all).map(|m| m.as_str().to_lowercase()).collect();
    if words.len() < 60 {
        return Err(format!("need at least ~60 words of writing to analyze (got {})", words.len()));
    }
    let lower = all.to_lowercase();
    let sentences: Vec<&str> = SENT.split(&all).filter(|s| WORD.is_match(s)).collect();
    let avg_sentence_words = words.len() as f64 / sentences.len().max(1) as f64;
    let uniq: HashSet<&String> = words.iter().collect();
    let ttr = uniq.len() as f64 / words.len() as f64;

    let formal_hits = count_phrases(&lower, FORMAL);
    let casual_hits = count_phrases(&lower, CASUAL) + CONTRACTION.find_iter(&all).count() / 3;
    let mut formality = ratio(formal_hits, casual_hits, 0.5);
    if avg_sentence_words > 22.0 { formality = (formality + 0.1).min(1.0); }
    let direct = ratio(count_phrases(&lower, DIRECT), count_phrases(&lower, HEDGES), 0.5);
    let confidence = ratio(count_phrases(&lower, CONFIDENT), count_phrases(&lower, HEDGES), 0.5);

    let mut greetings: BTreeMap<String, usize> = BTreeMap::new();
    for c in GREETING.captures_iter(&all) {
        // Store the STYLE ("Hey {name},"), not a particular recipient.
        let word = c[1].to_string();
        let word = word[..1].to_uppercase() + &word[1..].to_lowercase();
        let style = if c[2].trim().is_empty() { format!("{word}{}", &c[3]) } else { format!("{word} {{name}}{}", &c[3]) };
        *greetings.entry(style).or_default() += 1;
    }
    let mut sign_offs: BTreeMap<String, usize> = BTreeMap::new();
    for c in SIGNOFF.captures_iter(&all) { *sign_offs.entry(c[1].trim().to_string()).or_default() += 1; }
    let top = |m: BTreeMap<String, usize>| { let mut v: Vec<_> = m.into_iter().collect(); v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0))); v.into_iter().take(3).map(|x| x.0).collect::<Vec<_>>() };

    // favorite 3-word phrases repeated across the text (excluding greeting/sign-off lines)
    let mut tri: BTreeMap<String, usize> = BTreeMap::new();
    for w in words.windows(3) { *tri.entry(w.join(" ")).or_default() += 1; }
    let mut fav: Vec<_> = tri.into_iter().filter(|(_, n)| *n >= 3).collect();
    fav.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

    let avg_words_per_sample = words.len() / samples.len().max(1);
    Ok(WritingProfile {
        sample_count: samples.len(),
        word_count: words.len(),
        avg_sentence_words: (avg_sentence_words * 10.0).round() / 10.0,
        formality: (formality * 100.0).round() / 100.0,
        directness: (direct * 100.0).round() / 100.0,
        confidence: (confidence * 100.0).round() / 100.0,
        uses_contractions: CONTRACTION.find_iter(&all).count() as f64 / words.len() as f64 > 0.004,
        exclamation_rate: all.matches('!').count() as f64 / sentences.len().max(1) as f64,
        question_rate: all.matches('?').count() as f64 / sentences.len().max(1) as f64,
        type_token_ratio: (ttr * 100.0).round() / 100.0,
        greetings: top(greetings),
        sign_offs: top(sign_offs),
        favorite_phrases: fav.into_iter().take(5).map(|x| x.0).collect(),
        notes: String::new(),
        typical_length: if avg_words_per_sample < 90 { "short" } else if avg_words_per_sample < 200 { "medium" } else { "long" }.into(),
    })
}

impl WritingProfile {
    /// Natural-language style brief for the email prompt.
    pub fn to_style_brief(&self) -> String {
        let lvl = |x: f64, lo: &str, mid: &str, hi: &str| if x < 0.4 { lo } else if x < 0.65 { mid } else { hi }.to_string();
        let mut lines = vec![
            format!("Tone: {}.", lvl(self.formality, "casual and conversational", "friendly-professional", "formal and polished")),
            format!("Directness: {}.", lvl(self.directness, "soft, indirect asks", "balanced", "very direct; states the ask plainly")),
            format!("Confidence: {}.", lvl(self.confidence, "modest, somewhat hedged", "measured", "confident, first-person ownership of work")),
            format!("Sentences average about {:.0} words; {}.", self.avg_sentence_words, if self.avg_sentence_words < 14.0 { "keep them short and punchy" } else if self.avg_sentence_words < 22.0 { "keep a moderate rhythm" } else { "longer, more complex sentences are natural" }),
            format!("{} contractions.", if self.uses_contractions { "Use" } else { "Avoid" }),
            format!("{} exclamation marks.", if self.exclamation_rate > 0.15 { "Occasional" } else { "Do not use" }),
            format!("Typical length: {}.", self.typical_length),
        ];
        if !self.greetings.is_empty() { lines.push(format!("Preferred greeting style: {}", self.greetings.join(" | "))); }
        if !self.sign_offs.is_empty() { lines.push(format!("Preferred sign-off: {}", self.sign_offs.join(" | "))); }
        if !self.favorite_phrases.is_empty() { lines.push(format!("Phrases the writer naturally repeats (use sparingly): {}", self.favorite_phrases.join("; "))); }
        if !self.notes.trim().is_empty() { lines.push(format!("Writer's own notes: {}", self.notes.trim())); }
        lines.join("\n")
    }
}

/// Style brief for users without Writing DNA: from the selected communication preference.
pub fn preset_style_brief(style: &str) -> String {
    match style {
        "warm" => "Tone: warm and personable but professional. Moderate sentence length. Genuine, specific enthusiasm; no exclamation marks.",
        "formal" => "Tone: formal and polished. Full sentences, no contractions, no exclamation marks.",
        "direct" => "Tone: direct and efficient. Short sentences. State the ask in the first two sentences. No filler.",
        _ => "Tone: concise and professional. Short paragraphs, plain words, no buzzwords, no exclamation marks.",
    }
    .to_string()
}

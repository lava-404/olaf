//! Maps detected form fields to VERIFIED profile data. Rule-based (no model, no guessing).
//! Anything not confidently mapped is returned as `Unanswered`; sensitive/eligibility questions are never auto-answered.

use olaf_core::profile::Profile;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FieldOption { pub value: String, pub label: String, #[serde(default, rename = "olafId")] pub olaf_id: Option<String> }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FormField {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)] pub name: String,
    #[serde(default)] pub label: String,
    #[serde(default)] pub required: bool,
    #[serde(default)] pub options: Vec<FieldOption>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FieldPlan { pub id: String, pub label: String, pub value: String, pub source: String }

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Unanswered { pub id: String, pub label: String, pub required: bool, pub sensitive: bool, pub reason: String, pub kind: String, pub options: Vec<FieldOption> }

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Mapping { pub fills: Vec<FieldPlan>, pub resume_field: Option<String>, pub unanswered: Vec<Unanswered> }

fn re(p: &str) -> Regex { Regex::new(&format!("(?i){p}")).unwrap() }
static SENSITIVE: Lazy<Regex> = Lazy::new(|| re(r"(authori[sz]ed to work|work authori[sz]ation|legally (authori[sz]ed|eligible)|visa|sponsor|immigration|citizen|disabilit|veteran|gender|sex\b|race|ethnic|hispanic|latino|pronoun|sexual orientation|criminal|convict|felony|background check|salary|compensation|pay expectation|expected pay|date of birth|birth|age\b|18 years|religio|marital|security clearance|drug|relocat|notice period|currently employed|referr)"));
static FIRST: Lazy<Regex> = Lazy::new(|| re(r"^(legal )?first( |_)?name|given name"));
static LAST: Lazy<Regex> = Lazy::new(|| re(r"^(legal )?(last|family|sur)( |_)?name"));
static FULL: Lazy<Regex> = Lazy::new(|| re(r"^(full |legal |your )?name\*?$|^full[ _]name"));
static EMAIL: Lazy<Regex> = Lazy::new(|| re(r"e-?mail"));
static PHONE: Lazy<Regex> = Lazy::new(|| re(r"phone|mobile|telephone|contact number"));
static LOCATION: Lazy<Regex> = Lazy::new(|| re(r"^(current )?(location|city|where are you (located|based))|city of residence"));
static LINKEDIN: Lazy<Regex> = Lazy::new(|| re(r"linkedin"));
static GITHUB: Lazy<Regex> = Lazy::new(|| re(r"github"));
static SITE: Lazy<Regex> = Lazy::new(|| re(r"portfolio|personal (web)?site|website|other (web)?site"));
static RESUME: Lazy<Regex> = Lazy::new(|| re(r"resume|résumé|\bcv\b|curriculum"));
static COMPANY: Lazy<Regex> = Lazy::new(|| re(r"current (company|employer)|employer|company name"));
static TITLE: Lazy<Regex> = Lazy::new(|| re(r"current (job )?title|job title"));
static SCHOOL: Lazy<Regex> = Lazy::new(|| re(r"school|university|college|institution"));

fn split_name(full: &str) -> (String, String) {
    let mut p: Vec<&str> = full.split_whitespace().collect();
    if p.len() <= 1 { return (full.trim().to_string(), String::new()); }
    let last = p.pop().unwrap().to_string();
    (p.join(" "), last)
}

pub fn map_fields(fields: &[FormField], profile: &Profile) -> Mapping {
    let mut m = Mapping::default();
    let full = profile.contact.full_name.clone().unwrap_or_default();
    let (first, last) = split_name(&full);
    let link = |needle: &str| profile.links.iter().find(|l| l.url.to_lowercase().contains(needle) || l.label.to_lowercase().contains(needle)).map(|l| l.url.clone());
    let latest = profile.experience.first();
    for f in fields {
        let l = format!("{} {}", f.label, f.name).trim().to_string();
        let lab = f.label.trim();
        let put = |value: Option<String>, src: &str, m: &mut Mapping| -> bool {
            match value.filter(|v| !v.trim().is_empty()) {
                Some(v) => { m.fills.push(FieldPlan { id: f.id.clone(), label: f.label.clone(), value: v, source: src.into() }); true }
                None => false,
            }
        };
        if f.kind == "file" {
            if RESUME.is_match(&l) { m.resume_field = Some(f.id.clone()); continue; }
            m.unanswered.push(Unanswered { id: f.id.clone(), label: f.label.clone(), required: f.required, sensitive: false, reason: "file upload other than the resume (e.g. cover letter) is not auto-filled".into(), kind: f.kind.clone(), options: vec![] });
            continue;
        }
        // Sensitive / eligibility questions are NEVER auto-answered, whatever the field type.
        if SENSITIVE.is_match(&l) {
            m.unanswered.push(Unanswered { id: f.id.clone(), label: f.label.clone(), required: f.required, sensitive: true, reason: "eligibility/demographic/compensation question: you must answer this yourself".into(), kind: f.kind.clone(), options: f.options.clone() });
            continue;
        }
        let ok = if matches!(f.kind.as_str(), "text" | "email" | "tel" | "url" | "search" | "textarea") {
            if FIRST.is_match(lab) { put(Some(first.clone()), "contact.full_name", &mut m) }
            else if LAST.is_match(lab) { put(Some(last.clone()), "contact.full_name", &mut m) }
            else if f.kind == "email" || EMAIL.is_match(lab) { put(profile.contact.email.clone(), "contact.email", &mut m) }
            else if f.kind == "tel" || PHONE.is_match(lab) { put(profile.contact.phone.clone(), "contact.phone", &mut m) }
            else if LINKEDIN.is_match(&l) { put(link("linkedin"), "links", &mut m) }
            else if GITHUB.is_match(&l) { put(link("github"), "links", &mut m) }
            else if SITE.is_match(&l) { put(link("http").filter(|u| !u.contains("linkedin") && !u.contains("github")).or_else(|| profile.links.iter().find(|x| !x.url.contains("linkedin") && !x.url.contains("github")).map(|x| x.url.clone())), "links", &mut m) }
            else if LOCATION.is_match(lab) { put(profile.contact.location.clone(), "contact.location", &mut m) }
            else if COMPANY.is_match(lab) { put(latest.map(|e| e.company.clone()), "experience[0].company", &mut m) }
            else if TITLE.is_match(lab) { put(latest.map(|e| e.title.clone()), "experience[0].title", &mut m) }
            else if SCHOOL.is_match(lab) { put(profile.education.first().map(|e| e.institution.clone()), "education[0]", &mut m) }
            else if FULL.is_match(lab) { put(Some(full.clone()), "contact.full_name", &mut m) }
            else { false }
        } else { false };
        if !ok {
            m.unanswered.push(Unanswered { id: f.id.clone(), label: f.label.clone(), required: f.required, sensitive: false, reason: if f.required { "required question with no verified answer in your profile".into() } else { "optional question left blank".into() }, kind: f.kind.clone(), options: f.options.clone() });
        }
    }
    m
}

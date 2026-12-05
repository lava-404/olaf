use crate::profile::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TailoredBullet { pub source_id: String, pub text: String, pub rewritten: bool }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TailoredExperience { pub id: String, pub company: String, pub title: String, pub location: Option<String>, pub start: Option<String>, pub end: Option<String>, pub bullets: Vec<TailoredBullet> }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TailoredProject { pub id: String, pub name: String, pub url: Option<String>, pub technologies: Vec<String>, pub bullets: Vec<TailoredBullet> }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TailoredResume {
    pub contact: Contact,
    pub summary: Option<String>,
    pub education: Vec<Education>,
    pub experience: Vec<TailoredExperience>,
    pub projects: Vec<TailoredProject>,
    pub skills: Vec<String>,
    pub achievements: Vec<String>,
    pub certifications: Vec<Certification>,
    pub links: Vec<Link>,
}


/// Plain-text rendering (also the basis for DOCX/PDF export content).
pub fn render_text(r: &TailoredResume) -> String {
    let mut s = String::new();
    if let Some(n) = &r.contact.full_name { s.push_str(&format!("{n}\n")); }
    let c: Vec<String> = [r.contact.email.clone(), r.contact.phone.clone(), r.contact.location.clone()].into_iter().flatten().collect();
    if !c.is_empty() { s.push_str(&format!("{}\n", c.join(" | "))); }
    if !r.links.is_empty() { s.push_str(&format!("{}\n", r.links.iter().map(|l| format!("{}: {}", l.label, l.url)).collect::<Vec<_>>().join(" | "))); }
    if let Some(x) = &r.summary { s.push_str(&format!("\nSUMMARY\n{x}\n")); }
    if !r.skills.is_empty() { s.push_str(&format!("\nSKILLS\n{}\n", r.skills.join(", "))); }
    if !r.experience.is_empty() { s.push_str("\nEXPERIENCE\n"); for e in &r.experience { s.push_str(&format!("{} - {} ({} - {})\n", e.title, e.company, e.start.clone().unwrap_or_default(), e.end.clone().unwrap_or_default())); for b in &e.bullets { s.push_str(&format!("  - {}\n", b.text)); } } }
    if !r.projects.is_empty() { s.push_str("\nPROJECTS\n"); for p in &r.projects { s.push_str(&format!("{} [{}]\n", p.name, p.technologies.join(", "))); for b in &p.bullets { s.push_str(&format!("  - {}\n", b.text)); } } }
    if !r.education.is_empty() { s.push_str("\nEDUCATION\n"); for e in &r.education { s.push_str(&format!("{} - {} {} ({} - {})\n", e.institution, e.degree.clone().unwrap_or_default(), e.field.clone().unwrap_or_default(), e.start.clone().unwrap_or_default(), e.end.clone().unwrap_or_default())); } }
    if !r.certifications.is_empty() { s.push_str("\nCERTIFICATIONS\n"); for c in &r.certifications { s.push_str(&format!("{}{}\n", c.name, c.issuer.as_ref().map(|i| format!(" - {i}")).unwrap_or_default())); } }
    if !r.achievements.is_empty() { s.push_str("\nACHIEVEMENTS\n"); for a in &r.achievements { s.push_str(&format!("  - {a}\n")); } }
    s
}

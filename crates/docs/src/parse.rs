//! Heuristic resume structuring. Conservative: anything it cannot place is reported in `warnings`
//! rather than guessed. The result is a draft for the user to review in the Profile editor.

use jobpilot_core::profile::*;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;

#[derive(Debug, Clone, Default, Serialize)]
pub struct ParseReport { pub warnings: Vec<String>, pub sections_found: Vec<String> }

static EMAIL: Lazy<Regex> = Lazy::new(|| Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap());
static PHONE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(\+?\d[\d\s().-]{8,16}\d)").unwrap());
static URL: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)((?:https?://|www\.)[^\s|,;]+|(?:github|linkedin|gitlab)\.com/[^\s|,;]+)").unwrap());
static MONTH: &str = r"(?:Jan(?:uary)?|Feb(?:ruary)?|Mar(?:ch)?|Apr(?:il)?|May|Jun(?:e)?|Jul(?:y)?|Aug(?:ust)?|Sep(?:t(?:ember)?)?|Oct(?:ober)?|Nov(?:ember)?|Dec(?:ember)?)";
static DATE_RANGE: Lazy<Regex> = Lazy::new(|| Regex::new(&format!(r"(?i)((?:{MONTH}\.?\s+)?(?:19|20)\d{{2}}|\d{{1,2}}/(?:19|20)\d{{2}})\s*(?:-|–|—|to)\s*((?:{MONTH}\.?\s+)?(?:19|20)\d{{2}}|\d{{1,2}}/(?:19|20)\d{{2}}|present|current|ongoing|expected)")).unwrap());
static BULLET: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\s*(?:[•\-\*·▪◦–]|\d+[.)])\s+(.*)$").unwrap());
static DEGREE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\b(b\.?\s?tech|b\.?\s?e\.?|b\.?\s?sc|b\.?\s?a\.?|m\.?\s?tech|m\.?\s?sc|m\.?\s?s\.?|mba|ph\.?d|bachelor|master|diploma|associate|hsc|ssc|high school)\b").unwrap());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sec { Header, Summary, Experience, Projects, Education, Skills, Achievements, Certs, Links, Other }

fn heading(line: &str) -> Option<Sec> {
    let l = line.trim().trim_end_matches(':').to_lowercase();
    if l.len() > 40 || l.split_whitespace().count() > 4 { return None; }
    Some(match l.as_str() {
        "summary" | "professional summary" | "profile" | "objective" | "about" | "about me" => Sec::Summary,
        "experience" | "work experience" | "professional experience" | "employment" | "internships" | "work history" | "experience & internships" => Sec::Experience,
        "projects" | "personal projects" | "academic projects" | "selected projects" | "key projects" => Sec::Projects,
        "education" | "academics" | "academic background" => Sec::Education,
        "skills" | "technical skills" | "tech stack" | "technologies" | "core skills" | "skills & tools" => Sec::Skills,
        "achievements" | "awards" | "honors" | "awards & achievements" | "accomplishments" | "achievements & awards" | "hackathons" => Sec::Achievements,
        "certifications" | "certificates" | "licenses" | "courses" => Sec::Certs,
        "links" | "profiles" | "portfolio" => Sec::Links,
        "extracurricular" | "activities" | "interests" | "languages" | "references" | "leadership" | "volunteering" => Sec::Other,
        _ => return None,
    })
}

fn split_title_company(head: &str) -> (String, String) {
    for sep in [" at ", " @ ", " | ", " — ", " – ", " - ", ", "] {
        if let Some((a, b)) = head.split_once(sep) { return (a.trim().to_string(), b.trim().to_string()); }
    }
    (head.trim().to_string(), String::new())
}

pub fn parse_resume_text(text: &str) -> (Profile, ParseReport) {
    let mut p = Profile::default();
    let mut rep = ParseReport::default();
    let lines: Vec<&str> = text.lines().collect();

    // ---- header: name = first plausible line; contact details anywhere in the first 8 lines
    let head: Vec<&str> = lines.iter().take(8).copied().collect();
    p.contact.full_name = head.iter().map(|l| l.trim()).find(|l| !l.is_empty() && l.len() < 60 && !EMAIL.is_match(l) && !l.chars().any(|c| c.is_ascii_digit()) && heading(l).is_none()).map(String::from);
    let head_text = head.join("\n");
    p.contact.email = EMAIL.find(&head_text).map(|m| m.as_str().to_string());
    p.contact.phone = PHONE.find(&head_text).map(|m| m.as_str().trim().to_string());
    for m in URL.find_iter(&head_text) {
        let u = m.as_str().trim_end_matches(['.', ')']).to_string();
        let label = if u.contains("github") { "GitHub" } else if u.contains("linkedin") { "LinkedIn" } else { "Website" };
        let url = if u.starts_with("http") { u } else { format!("https://{u}") };
        if !p.links.iter().any(|l| l.url == url) { p.links.push(Link { id: String::new(), label: label.into(), url }); }
    }
    if p.contact.full_name.is_none() { rep.warnings.push("could not identify the candidate's name".into()); }
    if p.contact.email.is_none() { rep.warnings.push("no email address found".into()); }

    // ---- split into sections
    let mut sections: Vec<(Sec, Vec<&str>)> = vec![(Sec::Header, vec![])];
    for l in &lines {
        if let Some(s) = heading(l) { sections.push((s, vec![])); rep.sections_found.push(l.trim().to_string()); } else { sections.last_mut().unwrap().1.push(l); }
    }

    for (sec, body) in sections {
        let body: Vec<&str> = body.into_iter().filter(|l| !l.trim().is_empty()).collect();
        match sec {
            Sec::Summary => p.summary = Some(body.join(" ").trim().to_string()).filter(|s| !s.is_empty()),
            Sec::Skills => {
                for l in body {
                    let l = BULLET.captures(l).map(|c| c[1].to_string()).unwrap_or_else(|| l.trim().to_string());
                    let (cat, list) = match l.split_once(':') { Some((c, r)) if c.len() < 30 => (Some(c.trim().to_string()), r.to_string()), _ => (None, l) };
                    for s in list.split(|c| c == ',' || c == '|' || c == ';' || c == '•' || c == '/' && false).map(str::trim).filter(|s| !s.is_empty() && s.len() < 40) {
                        if !p.skills.iter().any(|x| x.name.eq_ignore_ascii_case(s)) { p.skills.push(Skill { id: String::new(), name: s.to_string(), category: cat.clone() }); }
                    }
                }
            }
            Sec::Experience => parse_entries(&body, &mut p, &mut rep, true),
            Sec::Projects => parse_entries(&body, &mut p, &mut rep, false),
            Sec::Education => {
                let mut cur: Option<Education> = None;
                for l in body {
                    let t = l.trim();
                    if let Some(c) = BULLET.captures(t) { if let Some(e) = cur.as_mut() { e.details.push(c[1].to_string()); } continue; }
                    let dates = DATE_RANGE.captures(t);
                    let has_degree = DEGREE.is_match(t);
                    if cur.is_none() || (!has_degree && dates.is_none() && t.split_whitespace().count() <= 8 && cur.as_ref().map(|e| e.degree.is_some()).unwrap_or(false)) {
                        if let Some(e) = cur.take() { p.education.push(e); }
                        cur = Some(Education { id: String::new(), institution: DATE_RANGE.replace(t, "").trim_matches(|c: char| " |,-–—".contains(c)).to_string(), degree: None, field: None, start: None, end: None, details: vec![] });
                    }
                    let e = cur.as_mut().unwrap();
                    if let Some(d) = &dates { e.start = Some(d[1].to_string()); e.end = Some(d[2].to_string()); }
                    if has_degree && e.degree.is_none() {
                        let stripped = DATE_RANGE.replace(t, "").to_string();
                        if let Some((deg, field)) = stripped.split_once(" in ").or_else(|| stripped.split_once(',')) { e.degree = Some(deg.trim().to_string()); e.field = Some(field.trim_matches(|c: char| " |,-–—".contains(c)).to_string()).filter(|s| !s.is_empty()); } else { e.degree = Some(stripped.trim().to_string()); }
                    }
                }
                if let Some(e) = cur { p.education.push(e); }
            }
            Sec::Achievements => for l in body { let t = BULLET.captures(l).map(|c| c[1].to_string()).unwrap_or_else(|| l.trim().to_string()); p.achievements.push(Achievement { id: String::new(), text: t }); },
            Sec::Certs => for l in body {
                let t = BULLET.captures(l).map(|c| c[1].to_string()).unwrap_or_else(|| l.trim().to_string());
                let (name, issuer) = match t.split_once(" - ").or_else(|| t.split_once(" | ")).or_else(|| t.split_once(", ")) { Some((a, b)) => (a.to_string(), Some(b.to_string())), None => (t, None) };
                p.certifications.push(Certification { id: String::new(), name, issuer, date: None });
            },
            Sec::Links => for l in body { for m in URL.find_iter(l) { let u = m.as_str().to_string(); let url = if u.starts_with("http") { u } else { format!("https://{u}") }; if !p.links.iter().any(|x| x.url == url) { p.links.push(Link { id: String::new(), label: "Link".into(), url }); } } },
            _ => {}
        }
    }
    if p.experience.is_empty() && p.projects.is_empty() { rep.warnings.push("no experience or project entries were recognized; add them manually in the profile editor".into()); }
    if p.skills.is_empty() { rep.warnings.push("no skills section recognized".into()); }
    p.ensure_ids();
    (p, rep)
}

/// Entries start at a non-bullet line (with a date range, for experience) and own the bullets that follow.
fn parse_entries(body: &[&str], p: &mut Profile, rep: &mut ParseReport, experience: bool) {
    struct Cur { head: String, dates: Option<(String, String)>, bullets: Vec<String>, techs: Vec<String> }
    let mut cur: Option<Cur> = None;
    let mut flush = |c: Option<Cur>, p: &mut Profile, rep: &mut ParseReport| {
        let Some(c) = c else { return };
        let bullets: Vec<Bullet> = c.bullets.into_iter().map(|t| Bullet { id: String::new(), text: t }).collect();
        if experience {
            let (title, company) = split_title_company(&c.head);
            if company.is_empty() { rep.warnings.push(format!("could not separate title and company in '{}'", c.head)); }
            p.experience.push(Experience { id: String::new(), company, title, location: None, start: c.dates.as_ref().map(|d| d.0.clone()), end: c.dates.as_ref().map(|d| d.1.clone()), bullets });
        } else {
            let (name, rest) = split_title_company(&c.head);
            let mut techs = c.techs;
            if techs.is_empty() && !rest.is_empty() && rest.len() < 80 && rest.contains(',') { techs = rest.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(); }
            p.projects.push(Project { id: String::new(), name, url: None, technologies: techs, bullets });
        }
    };
    for l in body {
        if let Some(c) = BULLET.captures(l) {
            match cur.as_mut() { Some(e) => e.bullets.push(c[1].trim().to_string()), None => rep.warnings.push(format!("bullet before any entry ignored: '{}'", c[1].chars().take(40).collect::<String>())) }
            continue;
        }
        let t = l.trim();
        let dates = DATE_RANGE.captures(t).map(|d| (d[1].to_string(), d[2].to_string()));
        let tech_line = t.to_lowercase().starts_with("tech") && t.contains(':');
        if tech_line { if let Some(e) = cur.as_mut() { e.techs = t.split_once(':').unwrap().1.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(); } continue; }
        let starts_entry = if experience { dates.is_some() || cur.as_ref().map(|c| !c.bullets.is_empty()).unwrap_or(true) } else { cur.as_ref().map(|c| !c.bullets.is_empty()).unwrap_or(true) || t.len() < 70 && cur.is_none() };
        if starts_entry {
            flush(cur.take(), p, rep);
            let head = DATE_RANGE.replace(t, "").trim_matches(|c: char| " |,-–—()".contains(c)).to_string();
            cur = Some(Cur { head, dates, bullets: vec![], techs: vec![] });
        } else if let Some(e) = cur.as_mut() {
            // continuation: a date-only line, location line, or wrapped bullet text
            if let Some(d) = dates { e.dates = Some(d); } else if let Some(last) = e.bullets.last_mut() { last.push(' '); last.push_str(t); } else if e.head.len() < 100 && !t.is_empty() { e.head = format!("{} | {}", e.head, t); }
        }
    }
    flush(cur, p, rep);
}

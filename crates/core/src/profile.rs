use serde::{Deserialize, Serialize};

/// Canonical professional profile. Every item carries a stable `id` so that
/// generated resumes can be checked against the facts they cite (grounding).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default)]
    pub contact: Contact,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub education: Vec<Education>,
    #[serde(default)]
    pub experience: Vec<Experience>,
    #[serde(default)]
    pub projects: Vec<Project>,
    #[serde(default)]
    pub skills: Vec<Skill>,
    #[serde(default)]
    pub achievements: Vec<Achievement>,
    #[serde(default)]
    pub certifications: Vec<Certification>,
    #[serde(default)]
    pub links: Vec<Link>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    #[serde(default)]
    pub full_name: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub location: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Education {
    pub id: String,
    pub institution: String,
    #[serde(default)]
    pub degree: Option<String>,
    #[serde(default)]
    pub field: Option<String>,
    #[serde(default)]
    pub start: Option<String>,
    #[serde(default)]
    pub end: Option<String>,
    #[serde(default)]
    pub details: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Experience {
    pub id: String,
    pub company: String,
    pub title: String,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub start: Option<String>,
    #[serde(default)]
    pub end: Option<String>,
    /// Verbatim bullets from the user. Tailoring may only select/reorder/rephrase these.
    #[serde(default)]
    pub bullets: Vec<Bullet>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bullet {
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub technologies: Vec<String>,
    #[serde(default)]
    pub bullets: Vec<Bullet>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Skill {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub category: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Achievement {
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Certification {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub issuer: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub id: String,
    pub label: String,
    pub url: String,
}

impl Profile {
    /// All skill names, lowercased, for matching.
    pub fn skill_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.skills.iter().map(|s| s.name.to_lowercase()).collect();
        for p in &self.projects {
            v.extend(p.technologies.iter().map(|t| t.to_lowercase()));
        }
        v.sort();
        v.dedup();
        v
    }

    /// Assigns ids to any items missing one (used after parsing/manual edits).
    pub fn ensure_ids(&mut self) {
        fn fresh(prefix: &str, n: usize) -> String {
            format!("{prefix}-{n}")
        }
        for (i, e) in self.education.iter_mut().enumerate() {
            if e.id.is_empty() { e.id = fresh("edu", i + 1); }
        }
        for (i, e) in self.experience.iter_mut().enumerate() {
            if e.id.is_empty() { e.id = fresh("exp", i + 1); }
            for (j, b) in e.bullets.iter_mut().enumerate() {
                if b.id.is_empty() { b.id = format!("{}-b{}", e.id, j + 1); }
            }
        }
        for (i, p) in self.projects.iter_mut().enumerate() {
            if p.id.is_empty() { p.id = fresh("proj", i + 1); }
            for (j, b) in p.bullets.iter_mut().enumerate() {
                if b.id.is_empty() { b.id = format!("{}-b{}", p.id, j + 1); }
            }
        }
        for (i, s) in self.skills.iter_mut().enumerate() {
            if s.id.is_empty() { s.id = fresh("skill", i + 1); }
        }
        for (i, a) in self.achievements.iter_mut().enumerate() {
            if a.id.is_empty() { a.id = fresh("ach", i + 1); }
        }
        for (i, c) in self.certifications.iter_mut().enumerate() {
            if c.id.is_empty() { c.id = fresh("cert", i + 1); }
        }
        for (i, l) in self.links.iter_mut().enumerate() {
            if l.id.is_empty() { l.id = fresh("link", i + 1); }
        }
    }
}

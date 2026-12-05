use chrono::{Duration, Utc};
use jobpilot_core::job::*;
use jobpilot_core::prefs::SearchPrefs;
use jobpilot_core::profile::*;
use jobpilot_ranking::*;

fn jv<'a>(title: &'a str, desc: &'a str) -> JobView<'a> {
    JobView { title, company_name: "Acme", description_text: desc, location: Some("Remote - India"), remote_type: RemoteType::Remote, employment_type: EmploymentType::FullTime, published_at: Some(Utc::now() - Duration::days(2)), discovered_at: Utc::now() }
}
fn prefs() -> SearchPrefs {
    SearchPrefs { titles: vec!["Software Engineer".into(), "Backend Developer".into()], skills: vec!["Rust".into(), "PostgreSQL".into(), "TypeScript".into()], experience_level: Some("junior".into()), ..Default::default() }
}

#[test]
fn weights_sum_to_100() { assert_eq!(components_sum_weights(), 100.0); }

#[test]
fn strong_match_scores_high_and_is_explainable() {
    let s = score(&jv("Backend Software Engineer", "We use Rust, PostgreSQL and Docker. 1+ years of experience."), &prefs(), None, Utc::now());
    assert!(s.total >= 75.0, "{s:?}");
    let sk = s.components.iter().find(|c| c.name == "Skills").unwrap();
    assert_eq!(sk.matched, vec!["postgresql".to_string(), "rust".to_string()]);
    assert_eq!(sk.missing, vec!["docker".to_string()]);
    assert!(s.components.iter().all(|c| !c.detail.is_empty()), "every component explains itself");
    let sum: f64 = s.components.iter().map(|c| c.points).sum();
    assert!((sum - s.total).abs() < 0.2);
}

#[test]
fn weak_match_scores_low() {
    let mut j = jv("Senior Marketing Manager", "10+ years of experience in B2B marketing. Salesforce, HubSpot.");
    j.remote_type = RemoteType::Onsite; j.location = Some("Chicago"); 
    let s = score(&j, &prefs(), None, Utc::now());
    assert!(s.total < 40.0, "{s:?}");
}

#[test]
fn seniority_and_years_penalize_juniors() {
    let junior = score(&jv("Software Engineer", "Rust. 1 year of experience."), &prefs(), None, Utc::now());
    let senior = score(&jv("Staff Software Engineer", "Rust. 10+ years of experience."), &prefs(), None, Utc::now());
    let e = |s: &Score| s.components.iter().find(|c| c.name == "Experience").unwrap().fraction;
    assert!(e(&junior) > e(&senior) + 0.4, "{} vs {}", e(&junior), e(&senior));
    assert_eq!(required_years("Requirements: 3-5 years of professional experience"), Some(3));
    assert_eq!(required_years("We were founded 12 years ago"), None, "years without experience context are ignored");
}

#[test]
fn hard_filters_zero_the_score_with_reasons() {
    let mut p = prefs();
    p.excluded_companies = vec!["acme".into()];
    let s = score(&jv("Software Engineer", "Rust"), &p, None, Utc::now());
    assert_eq!(s.total, 0.0);
    assert!(s.excluded[0].contains("exclusion list"));

    let mut p = prefs();
    p.employment_types = vec![EmploymentType::Internship];
    assert!(!score(&jv("Software Engineer", "Rust"), &p, None, Utc::now()).excluded.is_empty());

    let mut j = jv("Software Engineer", "Rust");
    j.published_at = Some(Utc::now() - Duration::days(90));
    assert!(score(&j, &prefs(), None, Utc::now()).excluded[0].contains("older than"));
}

#[test]
fn recency_uses_publication_date_and_discounts_discovery_only() {
    let now = Utc::now();
    let published = jv("Software Engineer", "Rust");
    let mut discovered_only = jv("Software Engineer", "Rust");
    discovered_only.published_at = None; discovered_only.discovered_at = now - Duration::days(2);
    let r = |s: &Score| s.components.iter().find(|c| c.name == "Recency").unwrap().clone();
    let a = r(&score(&published, &prefs(), None, now));
    let b = r(&score(&discovered_only, &prefs(), None, now));
    assert!(a.fraction > b.fraction);
    assert!(b.detail.contains("publication date not provided"));
}

#[test]
fn skill_extraction_handles_ambiguity() {
    use jobpilot_ranking::skills::extract;
    let s = extract("Experience with C++, C#, Node.js, Next.js and React Native. Go is a plus; we use Go and Rust.");
    for k in ["c++", "c#", "node.js", "next.js", "react native", "rust", "go"] { assert!(s.contains(k), "missing {k}: {s:?}"); }
    assert!(!extract("JavaScript developer").contains("java"), "java must not match javascript");
    assert!(!extract("You will go to the office and report to the manager").contains("go"));
    assert!(!extract("a plan for r and d").contains("r"));
    assert_eq!(skills::canonicalize("Postgres"), "postgresql");
    assert_eq!(skills::canonicalize("K8s"), "kubernetes");
}

#[test]
fn profile_skills_and_estimated_years_are_used() {
    let mut p = Profile::default();
    p.skills = vec![Skill { id: "s1".into(), name: "Solana".into(), category: None }];
    p.experience = vec![Experience { id: "e1".into(), company: "X".into(), title: "Intern".into(), location: None, start: Some("Jun 2025".into()), end: Some("Aug 2025".into()), bullets: vec![] }];
    let pr = SearchPrefs::default();
    let s = score(&jv("Solana Engineer", "Anchor, Solana, Rust."), &pr, Some(&p), Utc::now());
    let sk = s.components.iter().find(|c| c.name == "Skills").unwrap();
    assert_eq!(sk.matched, vec!["solana".to_string()]);
    assert!(estimate_years(&p) < 1.0);
}

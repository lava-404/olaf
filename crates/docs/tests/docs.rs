//! Real file round-trips: text -> structured profile -> DOCX/PDF export -> text extraction again.
use olaf_core::profile::*;
use olaf_core::resume::*;
use olaf_core::Error;
use olaf_docs::*;

const RESUME: &str = "Lavanya Test
Mumbai, India | lav@example.test | +91 98765 43210 | github.com/lavtest | linkedin.com/in/lavtest

SUMMARY
Fullstack developer focused on Solana and web applications.

EXPERIENCE
Software Engineering Intern - Acme Labs  Jun 2025 - Aug 2025
- Built a Rust service that processed 5000 events per second using PostgreSQL.
- Wrote React dashboards for internal analytics.

PROJECTS
YieldVault | Solana, Rust, Anchor
- Designed a principal-protected yield program on Solana.
FocusTube
Tech: TypeScript, Chrome MV3
- Built a Chrome extension that blocks YouTube Shorts.

EDUCATION
Vivekanand Education Society's Institute of Technology
B.Tech in Computer Engineering  Aug 2024 - May 2028

SKILLS
Languages: Rust, TypeScript, Python
Frameworks: React, Next.js, Tauri

ACHIEVEMENTS
- Finalist at a Solana hackathon.

CERTIFICATIONS
- AWS Cloud Practitioner - Amazon
";

#[test]
fn heuristic_parser_structures_a_typical_resume() {
    let (p, rep) = parse_resume_text(RESUME);
    assert_eq!(p.contact.full_name.as_deref(), Some("Lavanya Test"));
    assert_eq!(p.contact.email.as_deref(), Some("lav@example.test"));
    assert!(p.contact.phone.as_deref().unwrap().contains("98765"));
    assert!(p.links.iter().any(|l| l.url == "https://github.com/lavtest"));
    assert!(p.summary.as_deref().unwrap().contains("Solana"));
    assert_eq!(p.experience.len(), 1);
    let e = &p.experience[0];
    assert_eq!((e.title.as_str(), e.company.as_str()), ("Software Engineering Intern", "Acme Labs"));
    assert_eq!((e.start.as_deref(), e.end.as_deref()), (Some("Jun 2025"), Some("Aug 2025")));
    assert_eq!(e.bullets.len(), 2);
    assert!(e.bullets[0].text.contains("5000 events"));
    assert!(e.bullets.iter().all(|b| !b.id.is_empty()), "ids assigned");
    assert_eq!(p.projects.len(), 2);
    assert_eq!(p.projects[0].name, "YieldVault");
    assert!(p.projects[0].technologies.contains(&"Anchor".to_string()));
    assert_eq!(p.projects[1].technologies, vec!["TypeScript", "Chrome MV3"]);
    assert_eq!(p.education.len(), 1);
    assert!(p.education[0].institution.contains("Vivekanand"));
    assert_eq!(p.education[0].end.as_deref(), Some("May 2028"));
    assert!(p.skills.iter().any(|s| s.name == "Rust" && s.category.as_deref() == Some("Languages")));
    assert!(p.skills.iter().any(|s| s.name == "Tauri"));
    assert_eq!(p.achievements.len(), 1);
    assert_eq!(p.certifications[0].name, "AWS Cloud Practitioner");
    assert!(rep.warnings.is_empty(), "{:?}", rep.warnings);
}

#[test]
fn parser_reports_what_it_cannot_place_instead_of_guessing() {
    let (p, rep) = parse_resume_text("Some Person\nsome text that is not a resume at all, just a paragraph of words that goes on.");
    assert!(p.experience.is_empty() && p.projects.is_empty());
    assert!(rep.warnings.iter().any(|w| w.contains("no email")));
    assert!(rep.warnings.iter().any(|w| w.contains("no experience or project")));
}

fn tailored() -> TailoredResume {
    let (mut p, _) = parse_resume_text(RESUME);
    p.ensure_ids();
    olaf_ai_free_tailor(&p)
}
// Build a TailoredResume straight from the profile (the model-free path, without depending on the ai crate).
fn olaf_ai_free_tailor(p: &Profile) -> TailoredResume {
    let tb = |bs: &[Bullet]| bs.iter().map(|b| TailoredBullet { source_id: b.id.clone(), text: b.text.clone(), rewritten: false }).collect::<Vec<_>>();
    TailoredResume {
        contact: p.contact.clone(), summary: p.summary.clone(), education: p.education.clone(),
        experience: p.experience.iter().map(|e| TailoredExperience { id: e.id.clone(), company: e.company.clone(), title: e.title.clone(), location: None, start: e.start.clone(), end: e.end.clone(), bullets: tb(&e.bullets) }).collect(),
        projects: p.projects.iter().map(|x| TailoredProject { id: x.id.clone(), name: x.name.clone(), url: None, technologies: x.technologies.clone(), bullets: tb(&x.bullets) }).collect(),
        skills: p.skills.iter().map(|s| s.name.clone()).collect(), achievements: p.achievements.iter().map(|a| a.text.clone()).collect(),
        certifications: p.certifications.clone(), links: p.links.clone(),
    }
}

#[test]
fn docx_export_is_a_valid_docx_and_round_trips() {
    let r = tailored();
    let bytes = export_docx(&r).unwrap();
    assert!(bytes.starts_with(b"PK"));
    let (kind, text) = extract_text(&bytes).unwrap();
    assert_eq!(kind, DocKind::Docx);
    assert!(text.contains("Lavanya Test") && text.contains("Built a Rust service that processed 5000 events"), "{text}");
    // and the exported text parses back into the same key facts
    let (p2, _) = parse_resume_text(&text);
    assert_eq!(p2.contact.full_name.as_deref(), Some("Lavanya Test"));
    assert!(p2.experience.iter().any(|e| e.company == "Acme Labs" && e.bullets.len() == 2), "{:?}", p2.experience);
}

#[test]
fn pdf_export_is_a_valid_pdf_with_extractable_text_and_paginates() {
    let mut r = tailored();
    let bytes = export_pdf(&r).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    let (kind, text) = extract_text(&bytes).unwrap();
    assert_eq!(kind, DocKind::Pdf);
    assert!(text.contains("Lavanya Test") && text.contains("YieldVault"), "{text}");
    // long content spills onto more pages without panicking
    for i in 0..120 { r.experience[0].bullets.push(TailoredBullet { source_id: format!("x{i}"), text: format!("Extra bullet number {i} with enough words to wrap across the line width of the page for sure, really."), rewritten: false }); }
    let long = export_pdf(&r).unwrap();
    assert!(long.len() > bytes.len());
    let (_, t2) = extract_text(&long).unwrap();
    assert!(t2.contains("Extra bullet number 119"));
    // non-Latin text is replaced rather than crashing (documented limitation)
    r.contact.full_name = Some("Łukasz 李".into());
    assert!(export_pdf(&r).is_ok());
}

#[test]
fn extraction_rejects_bad_inputs() {
    assert!(matches!(extract_text(&[0u8, 1, 2, 3, 255, 254, 0, 0]), Err(Error::Invalid(_))));
    assert!(matches!(extract_text(b"too short"), Err(Error::Invalid(_))));
    assert!(matches!(extract_text(b"PK\x03\x04 not really a zip"), Err(Error::Invalid(_))));
    assert!(matches!(extract_text(b"%PDF-1.4 garbage"), Err(Error::Invalid(_))));
    assert!(matches!(extract_text(&vec![b'a'; 16 * 1024 * 1024]), Err(Error::Invalid(m)) if m.contains("15 MB")));
    let txt = extract_text(RESUME.as_bytes()).unwrap();
    assert_eq!(txt.0, DocKind::Text);
    assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

#[test]
fn compare_marks_changes() {
    let mut r = tailored();
    let original = olaf_core::resume::render_text(&r);
    r.experience[0].bullets[1].text = "Wrote React dashboards used for internal analytics reporting.".into();
    r.experience[0].bullets[1].rewritten = true;
    let d = compare(&original, &r);
    assert!(d.iter().any(|l| l.tag == "removed" && l.text.contains("Wrote React dashboards for internal analytics")));
    assert!(d.iter().any(|l| l.tag == "added" && l.text.contains("internal analytics reporting")));
    assert!(d.iter().filter(|l| l.tag == "equal").count() > 10);
}

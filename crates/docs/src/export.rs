use docx_rs::{Docx, Paragraph, Run};
use jobpilot_core::resume::{render_text, TailoredResume};
use jobpilot_core::{Error, Result};
use printpdf::{BuiltinFont, Mm, PdfDocument};
use serde::Serialize;
use std::io::{BufWriter, Cursor};

enum Block { Name(String), Line(String), Heading(String), Entry(String), Bullet(String) }

fn blocks(r: &TailoredResume) -> Vec<Block> {
    let mut v = vec![];
    if let Some(n) = &r.contact.full_name { v.push(Block::Name(n.clone())); }
    let c: Vec<String> = [r.contact.email.clone(), r.contact.phone.clone(), r.contact.location.clone()].into_iter().flatten().collect();
    if !c.is_empty() { v.push(Block::Line(c.join("  |  "))); }
    if !r.links.is_empty() { v.push(Block::Line(r.links.iter().map(|l| l.url.clone()).collect::<Vec<_>>().join("  |  "))); }
    if let Some(s) = &r.summary { v.push(Block::Heading("Summary".into())); v.push(Block::Line(s.clone())); }
    if !r.skills.is_empty() { v.push(Block::Heading("Skills".into())); v.push(Block::Line(r.skills.join(", "))); }
    if !r.experience.is_empty() { v.push(Block::Heading("Experience".into())); }
    for e in &r.experience {
        v.push(Block::Entry(format!("{} - {}  ({} - {})", e.title, e.company, e.start.clone().unwrap_or_default(), e.end.clone().unwrap_or_default())));
        for b in &e.bullets { v.push(Block::Bullet(b.text.clone())); }
    }
    if !r.projects.is_empty() { v.push(Block::Heading("Projects".into())); }
    for p in &r.projects {
        v.push(Block::Entry(if p.technologies.is_empty() { p.name.clone() } else { format!("{}  [{}]", p.name, p.technologies.join(", ")) }));
        for b in &p.bullets { v.push(Block::Bullet(b.text.clone())); }
    }
    if !r.education.is_empty() { v.push(Block::Heading("Education".into())); }
    for e in &r.education {
        v.push(Block::Entry(format!("{}  ({} - {})", e.institution, e.start.clone().unwrap_or_default(), e.end.clone().unwrap_or_default())));
        let d = [e.degree.clone(), e.field.clone()].into_iter().flatten().collect::<Vec<_>>().join(", ");
        if !d.is_empty() { v.push(Block::Line(d)); }
    }
    if !r.certifications.is_empty() { v.push(Block::Heading("Certifications".into())); for c in &r.certifications { v.push(Block::Bullet(format!("{}{}", c.name, c.issuer.as_ref().map(|i| format!(" - {i}")).unwrap_or_default()))); } }
    if !r.achievements.is_empty() { v.push(Block::Heading("Achievements".into())); for a in &r.achievements { v.push(Block::Bullet(a.clone())); } }
    v
}

pub fn export_docx(r: &TailoredResume) -> Result<Vec<u8>> {
    let mut d = Docx::new();
    for b in blocks(r) {
        let p = match b {
            Block::Name(t) => Paragraph::new().add_run(Run::new().add_text(t).bold().size(36)),
            Block::Line(t) => Paragraph::new().add_run(Run::new().add_text(t).size(21)),
            Block::Heading(t) => Paragraph::new().add_run(Run::new().add_text(t.to_uppercase()).bold().size(24)),
            Block::Entry(t) => Paragraph::new().add_run(Run::new().add_text(t).bold().size(22)),
            Block::Bullet(t) => Paragraph::new().add_run(Run::new().add_text(format!("\u{2022} {t}")).size(21)),
        };
        d = d.add_paragraph(p);
    }
    let mut buf = Cursor::new(Vec::new());
    d.build().pack(&mut buf).map_err(|e| Error::Other(format!("docx export failed: {e}")))?;
    Ok(buf.into_inner())
}

/// Built-in PDF fonts only cover Latin-1; other characters become '?'. (Embedding a TTF is a documented follow-up.)
fn latin1(s: &str) -> String {
    s.chars().map(|c| match c { '\u{2013}' | '\u{2014}' => '-', '\u{2018}' | '\u{2019}' => '\'', '\u{201c}' | '\u{201d}' => '"', '\u{2022}' => '-', c if (c as u32) < 256 => c, _ => '?' }).collect()
}

fn wrap(s: &str, width: usize) -> Vec<String> {
    let mut lines = vec![]; let mut cur = String::new();
    for w in s.split_whitespace() {
        if !cur.is_empty() && cur.len() + 1 + w.len() > width { lines.push(std::mem::take(&mut cur)); }
        if !cur.is_empty() { cur.push(' '); }
        cur.push_str(w);
    }
    if !cur.is_empty() { lines.push(cur); }
    lines
}

pub fn export_pdf(r: &TailoredResume) -> Result<Vec<u8>> {
    let (doc, p1, l1) = PdfDocument::new("Resume", Mm(210.0), Mm(297.0), "page");
    let font = doc.add_builtin_font(BuiltinFont::Helvetica).map_err(|e| Error::Other(e.to_string()))?;
    let bold = doc.add_builtin_font(BuiltinFont::HelveticaBold).map_err(|e| Error::Other(e.to_string()))?;
    let (mut page, mut layer) = (p1, l1);
    let mut y = 280.0f32;
    for b in blocks(r) {
        let (text, size, f, indent, gap_before, width) = match &b {
            Block::Name(t) => (latin1(t), 20.0, &bold, 0.0, 0.0, 60),
            Block::Line(t) => (latin1(t), 10.0, &font, 0.0, 0.0, 105),
            Block::Heading(t) => (latin1(&t.to_uppercase()), 11.5, &bold, 0.0, 4.0, 80),
            Block::Entry(t) => (latin1(t), 10.5, &bold, 0.0, 1.5, 100),
            Block::Bullet(t) => (format!("- {}", latin1(t)), 10.0, &font, 4.0, 0.0, 100),
        };
        y -= gap_before;
        for (i, line) in wrap(&text, width).into_iter().enumerate() {
            if y < 18.0 { let (np, nl) = doc.add_page(Mm(210.0), Mm(297.0), "page"); page = np; layer = nl; y = 280.0; }
            let l = doc.get_page(page).get_layer(layer);
            l.use_text(line, size, Mm(18.0 + indent + if i > 0 && indent > 0.0 { 3.0 } else { 0.0 }), Mm(y), f);
            y -= size * 0.42 + 1.2;
        }
    }
    let mut out = BufWriter::new(Cursor::new(Vec::new()));
    doc.save(&mut out).map_err(|e| Error::Other(format!("pdf export failed: {e}")))?;
    Ok(out.into_inner().map_err(|e| Error::Other(e.to_string()))?.into_inner())
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DiffLine { /// "equal" | "added" | "removed"
    pub tag: String, pub text: String }

/// Line diff between the original resume text and the tailored rendering (for the side-by-side view).
pub fn compare(original: &str, tailored: &TailoredResume) -> Vec<DiffLine> {
    use similar::{ChangeTag, TextDiff};
    let t = render_text(tailored);
    TextDiff::from_lines(original, &t).iter_all_changes().map(|c| DiffLine {
        tag: match c.tag() { ChangeTag::Equal => "equal", ChangeTag::Insert => "added", ChangeTag::Delete => "removed" }.into(),
        text: c.value().trim_end().to_string(),
    }).collect()
}

use jobpilot_core::{Error, Result};
use quick_xml::events::Event;
use quick_xml::Reader;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocKind { Pdf, Docx, Text }

impl DocKind {
    /// Decide by content (magic bytes), not by trusting the file extension.
    pub fn sniff(bytes: &[u8]) -> Result<Self> {
        if bytes.starts_with(b"%PDF-") { return Ok(Self::Pdf); }
        if bytes.starts_with(b"PK\x03\x04") { return Ok(Self::Docx); }
        if std::str::from_utf8(&bytes[..bytes.len().min(4096)]).is_ok() && !bytes.contains(&0) { return Ok(Self::Text); }
        Err(Error::Invalid("unsupported file type: expected PDF, DOCX or plain text".into()))
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String { hex::encode(Sha256::digest(bytes)) }

const MAX_BYTES: usize = 15 * 1024 * 1024;
const MAX_DOCX_XML: u64 = 30 * 1024 * 1024;

pub fn extract_text(bytes: &[u8]) -> Result<(DocKind, String)> {
    if bytes.len() > MAX_BYTES { return Err(Error::Invalid("file is larger than 15 MB".into())); }
    let kind = DocKind::sniff(bytes)?;
    let text = match kind {
        DocKind::Pdf => pdf_extract::extract_text_from_mem(bytes).map_err(|e| Error::Invalid(format!("could not read PDF text ({e}); scanned/image-only PDFs are not supported")))?,
        DocKind::Docx => docx_text(bytes)?,
        DocKind::Text => String::from_utf8_lossy(bytes).into_owned(),
    };
    let text = normalize(&text);
    if text.split_whitespace().count() < 20 { return Err(Error::Invalid("no readable text found in the document".into())); }
    Ok((kind, text))
}

fn normalize(s: &str) -> String {
    s.replace('\r', "").replace('\u{00a0}', " ").replace('\u{2022}', "•").lines().map(|l| l.trim_end()).collect::<Vec<_>>().join("\n").trim().to_string()
}

fn docx_text(bytes: &[u8]) -> Result<String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| Error::Invalid(format!("not a valid DOCX: {e}")))?;
    let file = zip.by_name("word/document.xml").map_err(|_| Error::Invalid("DOCX has no word/document.xml".into()))?;
    if file.size() > MAX_DOCX_XML { return Err(Error::Invalid("DOCX content is too large".into())); }
    let mut xml = String::new();
    file.take(MAX_DOCX_XML).read_to_string(&mut xml).map_err(|e| Error::Invalid(e.to_string()))?;
    let mut r = Reader::from_str(&xml);
    let (mut out, mut para, mut in_t, mut bullet) = (String::new(), String::new(), false, false);
    loop {
        match r.read_event().map_err(|e| Error::Invalid(format!("bad DOCX xml: {e}")))? {
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                b"t" => in_t = true,
                b"tab" => para.push('\t'),
                b"br" => para.push(' '),
                b"numPr" => bullet = true,
                _ => {}
            },
            Event::Text(t) if in_t => para.push_str(&t.unescape().map_err(|e| Error::Invalid(e.to_string()))?),
            Event::End(e) => match e.local_name().as_ref() {
                b"t" => in_t = false,
                b"p" => {
                    let line = para.trim();
                    if !line.is_empty() { if bullet && !line.starts_with(['•', '-', '*']) { out.push_str("• "); } out.push_str(line); out.push('\n'); }
                    para.clear(); bullet = false;
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

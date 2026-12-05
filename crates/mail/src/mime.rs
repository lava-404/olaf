use base64::{engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD}, Engine};
use olaf_core::{Error, Result};

#[derive(Debug, Clone)]
pub struct Attachment { pub filename: String, pub mime: String, pub bytes: Vec<u8> }

#[derive(Debug, Clone, Default)]
pub struct OutgoingMessage {
    pub to: String,
    pub subject: String,
    pub body: String,
    pub attachments: Vec<Attachment>,
    /// For follow-ups in an existing thread.
    pub in_reply_to: Option<String>,
}

fn no_crlf(label: &str, v: &str) -> Result<()> {
    if v.contains('\r') || v.contains('\n') || v.contains('\0') { Err(Error::Invalid(format!("{label} contains a line break"))) } else { Ok(()) }
}

fn valid_address(a: &str) -> bool {
    let a = a.trim();
    let Some((local, domain)) = a.split_once('@') else { return false };
    !local.is_empty() && domain.contains('.') && !a.contains(char::is_whitespace) && !a.contains(['<', '>', ',', ';', '"']) && a.matches('@').count() == 1
}

/// RFC 2047 encoded-word for non-ASCII header text.
fn encode_header(s: &str) -> String {
    if s.is_ascii() { s.to_string() } else { format!("=?UTF-8?B?{}?=", STANDARD.encode(s.as_bytes())) }
}

fn wrap76(s: &str) -> String { s.as_bytes().chunks(76).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("\r\n") }

impl OutgoingMessage {
    /// Build an RFC 5322 message and base64url-encode it for the Gmail `raw` field.
    pub fn to_raw(&self, from: Option<&str>) -> Result<String> {
        no_crlf("recipient", &self.to)?; no_crlf("subject", &self.subject)?;
        if let Some(r) = &self.in_reply_to { no_crlf("in-reply-to", r)?; }
        if !valid_address(&self.to) { return Err(Error::Invalid("recipient is not a valid email address".into())); }
        if self.subject.trim().is_empty() { return Err(Error::Invalid("subject is empty".into())); }
        let boundary = format!("olaf-{}", uuid::Uuid::new_v4().simple());
        let mut m = String::new();
        if let Some(f) = from { no_crlf("from", f)?; m.push_str(&format!("From: {f}\r\n")); }
        m.push_str(&format!("To: {}\r\nSubject: {}\r\nMIME-Version: 1.0\r\n", self.to.trim(), encode_header(&self.subject)));
        if let Some(r) = &self.in_reply_to { m.push_str(&format!("In-Reply-To: {r}\r\nReferences: {r}\r\n")); }
        let body_b64 = wrap76(&STANDARD.encode(self.body.replace("\r\n", "\n").replace('\n', "\r\n").as_bytes()));
        if self.attachments.is_empty() {
            m.push_str(&format!("Content-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{body_b64}\r\n"));
        } else {
            m.push_str(&format!("Content-Type: multipart/mixed; boundary=\"{boundary}\"\r\n\r\n--{boundary}\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{body_b64}\r\n"));
            for a in &self.attachments {
                no_crlf("attachment name", &a.filename)?; no_crlf("attachment type", &a.mime)?;
                let name = a.filename.replace('"', "'");
                m.push_str(&format!("--{boundary}\r\nContent-Type: {}; name=\"{}\"\r\nContent-Disposition: attachment; filename=\"{}\"\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n", a.mime, encode_header(&name), encode_header(&name), wrap76(&STANDARD.encode(&a.bytes))));
            }
            m.push_str(&format!("--{boundary}--\r\n"));
        }
        Ok(URL_SAFE_NO_PAD.encode(m.as_bytes()))
    }
}

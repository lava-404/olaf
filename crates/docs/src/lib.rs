//! Resume ingestion (PDF/DOCX -> text -> structured profile) and export (DOCX/PDF/text, diff).
//! Parsing is heuristic and always followed by user review/edit in the Profile editor; it never calls a model.

pub mod export;
pub mod extract;
pub mod parse;

pub use export::{compare, export_docx, export_pdf, DiffLine};
pub use extract::{extract_text, sha256_hex, DocKind};
pub use parse::{parse_resume_text, ParseReport};

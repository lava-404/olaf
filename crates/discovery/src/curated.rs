//! Curated seed list of companies on supported ATS boards.
//!
//! The list is UNVERIFIED from the build environment (no network access to ATS hosts there).
//! Boards that fail are recorded with `last_error` and surfaced in the UI; dead tokens can be
//! pruned with `scripts/verify-curated.sh` on a networked machine.

use jobpilot_core::job::AtsKind;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct CuratedCompany {
    pub name: String,
    pub ats: String,
    pub token: String,
}

pub fn curated_companies() -> Vec<(String, AtsKind, String)> {
    let raw: Vec<CuratedCompany> = serde_json::from_str(include_str!("../data/curated_companies.json")).expect("curated_companies.json is valid");
    raw.into_iter().filter_map(|c| AtsKind::parse(&c.ats).map(|k| (c.name, k, c.token))).collect()
}

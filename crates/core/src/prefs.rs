use crate::job::{EmploymentType, RemoteType};
use serde::{Deserialize, Serialize};

/// User search configuration and discovery/automation settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchPrefs {
    pub titles: Vec<String>,
    pub skills: Vec<String>,
    /// e.g. "intern", "junior", "mid", "senior"
    pub experience_level: Option<String>,
    pub employment_types: Vec<EmploymentType>,
    pub remote_types: Vec<RemoteType>,
    pub locations: Vec<String>,
    pub min_salary: Option<i64>,
    pub excluded_companies: Vec<String>,
    pub industries: Vec<String>,
    pub max_job_age_days: Option<u32>,
    /// Minimum score (0-100) to auto-shortlist.
    pub shortlist_threshold: f64,
}

impl Default for SearchPrefs {
    fn default() -> Self {
        Self {
            titles: vec![],
            skills: vec![],
            experience_level: None,
            employment_types: vec![],
            remote_types: vec![],
            locations: vec![],
            min_salary: None,
            excluded_companies: vec![],
            industries: vec![],
            max_job_age_days: Some(30),
            shortlist_threshold: 60.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    /// Start the discovery workflow when the app launches (never submits anything).
    pub auto_start_discovery: bool,
    /// Background discovery interval in minutes; 0 = manual only.
    pub discovery_interval_minutes: u32,
    pub notifications_enabled: bool,
    pub writing_dna_enabled: bool,
    /// Used when Writing DNA is off: "concise" | "warm" | "formal" | "direct".
    pub communication_style: String,
    pub preferred_model: Option<String>,
    pub browser_preference: BrowserPreference,
    /// Max jobs per run for which resumes/emails are prepared automatically (keeps local AI use bounded).
    pub max_prepare_per_run: u32,
    /// Unload the AI model after this many idle minutes.
    pub model_idle_unload_minutes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserPreference {
    /// Prefer an installed Chrome/Edge/Chromium if found, else managed Chromium.
    PreferInstalled,
    ManagedOnly,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            auto_start_discovery: false,
            discovery_interval_minutes: 0,
            notifications_enabled: true,
            writing_dna_enabled: false,
            communication_style: "concise".into(),
            preferred_model: None,
            browser_preference: BrowserPreference::PreferInstalled,
            max_prepare_per_run: 5,
            model_idle_unload_minutes: 5,
        }
    }
}

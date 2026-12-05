use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AtsKind {
    Greenhouse,
    Lever,
    Ashby,
    SmartRecruiters,
}

impl AtsKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Greenhouse => "greenhouse",
            Self::Lever => "lever",
            Self::Ashby => "ashby",
            Self::SmartRecruiters => "smartrecruiters",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "greenhouse" => Self::Greenhouse,
            "lever" => Self::Lever,
            "ashby" => Self::Ashby,
            "smartrecruiters" => Self::SmartRecruiters,
            _ => return None,
        })
    }
    pub const ALL: [AtsKind; 4] = [Self::Greenhouse, Self::Lever, Self::Ashby, Self::SmartRecruiters];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteType {
    Remote,
    Hybrid,
    Onsite,
    Unknown,
}

impl RemoteType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Remote => "remote",
            Self::Hybrid => "hybrid",
            Self::Onsite => "onsite",
            Self::Unknown => "unknown",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "remote" => Self::Remote,
            "hybrid" => Self::Hybrid,
            "onsite" => Self::Onsite,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmploymentType {
    FullTime,
    PartTime,
    Contract,
    Internship,
    Unknown,
}

impl EmploymentType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::FullTime => "full_time",
            Self::PartTime => "part_time",
            Self::Contract => "contract",
            Self::Internship => "internship",
            Self::Unknown => "unknown",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "full_time" => Self::FullTime,
            "part_time" => Self::PartTime,
            "contract" => Self::Contract,
            "internship" => Self::Internship,
            _ => Self::Unknown,
        }
    }
}

/// Common internal schema every connector normalizes into.
///
/// `published_at` is only ever set when the source states it. `discovered_at`
/// is when this app first saw the job and is assigned by the database layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NormalizedJob {
    pub source: AtsKind,
    pub source_job_id: String,
    pub company_name: String,
    pub board_token: String,
    pub title: String,
    pub location: Option<String>,
    pub remote_type: RemoteType,
    pub employment_type: EmploymentType,
    pub department: Option<String>,
    pub description_text: String,
    pub description_html: Option<String>,
    pub job_url: String,
    pub apply_url: String,
    pub published_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    pub raw: serde_json::Value,
}

impl NormalizedJob {
    /// Cross-source de-duplication key: company + title + location, case/space-folded.
    pub fn dedup_key(&self) -> String {
        fn fold(s: &str) -> String {
            s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
        }
        format!("{}|{}|{}", fold(&self.company_name), fold(&self.title), fold(self.location.as_deref().unwrap_or("")))
    }
}

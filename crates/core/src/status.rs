use serde::{Deserialize, Serialize};

/// Application lifecycle as specified in the product requirements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplicationStatus {
    Discovered,
    Shortlisted,
    Preparing,
    AwaitingApproval,
    Applied,
    Interview,
    Rejected,
    Offer,
    Archived,
}

impl ApplicationStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Discovered => "discovered",
            Self::Shortlisted => "shortlisted",
            Self::Preparing => "preparing",
            Self::AwaitingApproval => "awaiting_approval",
            Self::Applied => "applied",
            Self::Interview => "interview",
            Self::Rejected => "rejected",
            Self::Offer => "offer",
            Self::Archived => "archived",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "discovered" => Self::Discovered,
            "shortlisted" => Self::Shortlisted,
            "preparing" => Self::Preparing,
            "awaiting_approval" => Self::AwaitingApproval,
            "applied" => Self::Applied,
            "interview" => Self::Interview,
            "rejected" => Self::Rejected,
            "offer" => Self::Offer,
            "archived" => Self::Archived,
            _ => return None,
        })
    }
    /// True once a real submission has been recorded; used by duplicate protection.
    pub fn is_submitted(&self) -> bool {
        matches!(self, Self::Applied | Self::Interview | Self::Rejected | Self::Offer)
    }
}

/// Kinds of external actions that always require explicit user approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalKind {
    SubmitApplication,
    SendEmail,
    SensitiveAnswer,
    ShareProfileData,
}

impl ApprovalKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SubmitApplication => "submit_application",
            Self::SendEmail => "send_email",
            Self::SensitiveAnswer => "sensitive_answer",
            Self::ShareProfileData => "share_profile_data",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "submit_application" => Self::SubmitApplication,
            "send_email" => Self::SendEmail,
            "sensitive_answer" => Self::SensitiveAnswer,
            "share_profile_data" => Self::ShareProfileData,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalStatus {
    Pending,
    Approved,
    Rejected,
    Executed,
    Failed,
    Cancelled,
}

impl ApprovalStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Executed => "executed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "pending" => Self::Pending,
            "approved" => Self::Approved,
            "rejected" => Self::Rejected,
            "executed" => Self::Executed,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => return None,
        })
    }
}

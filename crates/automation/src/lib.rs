//! Hybrid browser automation. A Node/Playwright sidecar is started only when a workflow needs it, the
//! form is detected and autofilled from the VERIFIED profile, and the final submit is possible only through
//! an `ApprovedSubmit` that exists solely for an approved `submit_application` approval.

pub mod browser;
pub mod mapping;
pub mod session;
pub mod sidecar;

pub use browser::{find_installed_browser, install_managed_chromium, BrowserChoice};
pub use mapping::{map_fields, FieldPlan, FormField, Unanswered};
pub use session::{ApprovedSubmit, FormSession, Prepared, PrepareOutcome, SubmitResult};
pub use sidecar::{Sidecar, SidecarConfig};

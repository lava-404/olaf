//! Shared domain types for JobPilot. No I/O lives here.

pub mod error;
pub mod job;
pub mod profile;
pub mod prefs;
pub mod resume;
pub mod secrets;
pub mod status;

pub use error::{Error, Result};

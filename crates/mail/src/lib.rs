//! Gmail integration: OAuth 2.0 (authorization code + PKCE, loopback redirect), token lifecycle in the
//! OS secret store, MIME construction and the Gmail REST API. No passwords are ever requested or stored.
//!
//! Scopes: the default is `gmail.send` (+ `openid email` to learn the account address). Reading replies needs
//! a *restricted* scope and is opt-in (`Scopes::with_reply_tracking`). See docs/GMAIL.md for Google's
//! verification requirements before public distribution.

pub mod gmail;
pub mod mime;
pub mod oauth;

pub use gmail::{GmailClient, SentMessage};
pub use mime::{Attachment, OutgoingMessage};
pub use oauth::{OAuthClient, OAuthConfig, Scopes, StoredTokens};

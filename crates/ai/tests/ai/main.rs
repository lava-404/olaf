//! Single test binary (one link of llama.cpp instead of several).
mod common;
mod models_and_injection;
#[cfg(feature = "llama")]
mod real_llama;
mod tailor_email_unit;

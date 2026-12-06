//! Model runtime facade: real llama.cpp when built with the `llama` feature, otherwise "no model".
use futures_util::future::BoxFuture;
use olaf_ai::backend::{CompletionRequest, InferenceBackend};
use olaf_core::{Error, Result};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[cfg(feature = "llama")]
pub struct ModelRuntime { engine: Arc<olaf_ai::engine::LlamaEngine>, dir: PathBuf }
#[cfg(not(feature = "llama"))]
pub struct ModelRuntime { dir: PathBuf }

#[cfg(not(feature = "llama"))]
struct NoModel;
#[cfg(not(feature = "llama"))]
impl InferenceBackend for NoModel {
    fn complete(&self, _r: CompletionRequest) -> BoxFuture<'_, Result<String>> { Box::pin(async { Err(Error::NoModel) }) }
    fn model_label(&self) -> String { "none".into() }
}

impl ModelRuntime {
    #[cfg(feature = "llama")]
    pub fn new(dir: PathBuf) -> Self { Self { engine: Arc::new(olaf_ai::engine::LlamaEngine::new(olaf_ai::engine::EngineConfig::new(&dir))), dir } }
    #[cfg(not(feature = "llama"))]
    pub fn new(dir: PathBuf) -> Self { Self { dir } }

    pub fn dir(&self) -> &PathBuf { &self.dir }

    pub fn backend(&self) -> Arc<dyn InferenceBackend> {
        #[cfg(feature = "llama")] { self.engine.clone() }
        #[cfg(not(feature = "llama"))] { Arc::new(NoModel) }
    }
    pub fn select(&self, _filename: &str) -> Result<()> {
        #[cfg(feature = "llama")] { return self.engine.select_model(_filename); }
        #[cfg(not(feature = "llama"))] { Err(Error::Other("this build was compiled without the local AI runtime".into())) }
    }
    pub fn unload(&self) { #[cfg(feature = "llama")] self.engine.unload(); }
    pub fn unload_if_idle(&self, _idle: Duration) { #[cfg(feature = "llama")] { self.engine.unload_if_idle(_idle); } }
    pub fn loaded(&self) -> Option<String> {
        #[cfg(feature = "llama")] { return self.engine.status().ok().and_then(|s| s.loaded); }
        #[cfg(not(feature = "llama"))] { None }
    }
}

use futures_util::future::BoxFuture;
use jobpilot_core::Result;

#[derive(Debug, Clone)]
pub struct CompletionRequest {
    pub system: String,
    pub user: String,
    /// Constrain output to syntactically valid JSON (grammar-based when supported).
    pub json: bool,
    pub max_tokens: u32,
    pub temperature: f32,
}

/// Abstraction over local inference so grounding/validation logic is testable with scripted backends
/// and exercised for real with `LlamaEngine`.
pub trait InferenceBackend: Send + Sync {
    fn complete(&self, req: CompletionRequest) -> BoxFuture<'_, Result<String>>;
    fn model_label(&self) -> String;
}

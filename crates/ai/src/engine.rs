//! Bundled llama.cpp inference. Lifecycle rules (product requirements):
//!  * nothing is loaded at startup; the model loads lazily on the first AI task;
//!  * one model at a time; switching models unloads the previous one first;
//!  * a fresh context (KV cache) is created per request and dropped right after, so idle memory is
//!    just the model weights, and `unload()` / `unload_if_idle()` release those too.

use crate::backend::{CompletionRequest, InferenceBackend};
use crate::models;
use futures_util::future::BoxFuture;
use jobpilot_core::{Error, Result};
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaChatTemplate, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use once_cell::sync::OnceCell;
use serde::Serialize;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::{debug, info};

static BACKEND: OnceCell<LlamaBackend> = OnceCell::new();

fn backend() -> Result<&'static LlamaBackend> {
    BACKEND.get_or_try_init(|| {
        let mut b = LlamaBackend::init().map_err(|e| Error::Ai(format!("llama backend init failed: {e}")))?;
        b.void_logs(); // keep llama.cpp's stderr chatter out of app logs
        Ok(b)
    })
}

/// Official llama.cpp JSON grammar: output is guaranteed to be syntactically valid JSON.
const JSON_GBNF: &str = r#"root   ::= object
value  ::= object | array | string | number | ("true" | "false" | "null") ws
object ::= "{" ws ( string ":" ws value ("," ws string ":" ws value)* )? "}" ws
array  ::= "[" ws ( value ("," ws value)* )? "]" ws
string ::= "\"" ( [^"\\\x7F\x00-\x1F] | "\\" (["\\bfnrt] | "u" [0-9a-fA-F]{4}) )* "\"" ws
number ::= ("-"? ([0-9] | [1-9] [0-9]{0,15})) ("." [0-9]+)? ([eE] [-+]? [0-9] [1-9]{0,15})? ws
ws ::= | " " | "\n" [ \t]{0,20}
"#;

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub models_dir: PathBuf,
    /// Maximum context tokens to allocate (clamped to the model's training context).
    pub n_ctx: u32,
    pub n_threads: i32,
    pub max_generation_time: Duration,
}

impl EngineConfig {
    pub fn new(models_dir: impl Into<PathBuf>) -> Self {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2) as i32;
        Self { models_dir: models_dir.into(), n_ctx: 4096, n_threads: (cores - 1).clamp(1, 8), max_generation_time: Duration::from_secs(300) }
    }
}

struct Loaded {
    model: LlamaModel,
    filename: String,
    template: Option<LlamaChatTemplate>,
    loaded_at: Instant,
}

#[derive(Default)]
struct State {
    selected: Option<String>,
    loaded: Option<Loaded>,
    last_used: Option<Instant>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EngineStatus {
    pub selected: Option<String>,
    pub loaded: Option<String>,
    pub loaded_for_secs: Option<u64>,
    pub installed: Vec<models::InstalledModel>,
}

#[derive(Clone)]
pub struct LlamaEngine {
    cfg: Arc<EngineConfig>,
    state: Arc<Mutex<State>>,
    cancel: Arc<AtomicBool>,
}

impl LlamaEngine {
    /// Cheap: does NOT initialize llama.cpp or touch any model file.
    pub fn new(cfg: EngineConfig) -> Self {
        Self { cfg: Arc::new(cfg), state: Arc::new(Mutex::new(State::default())), cancel: Arc::new(AtomicBool::new(false)) }
    }

    pub fn status(&self) -> Result<EngineStatus> {
        let s = self.state.lock().unwrap();
        Ok(EngineStatus {
            selected: s.selected.clone(),
            loaded: s.loaded.as_ref().map(|l| l.filename.clone()),
            loaded_for_secs: s.loaded.as_ref().map(|l| l.loaded_at.elapsed().as_secs()),
            installed: models::list_installed(&self.cfg.models_dir)?,
        })
    }

    /// Choose which installed model to use. Unloads the current one if different.
    pub fn select_model(&self, filename: &str) -> Result<()> {
        let path = self.cfg.models_dir.join(filename);
        if !path.exists() { return Err(Error::NotFound(format!("model {filename}"))); }
        models::check_gguf_header(&path)?;
        let mut s = self.state.lock().unwrap();
        if s.loaded.as_ref().map(|l| l.filename.as_str()) != Some(filename) { s.loaded = None; }
        s.selected = Some(filename.to_string());
        Ok(())
    }

    /// Release model weights (and everything else llama.cpp holds for it).
    pub fn unload(&self) {
        let mut s = self.state.lock().unwrap();
        if s.loaded.take().is_some() { info!("model unloaded"); }
    }

    /// Unload if unused for `idle`. Call periodically (e.g. every minute) from the app.
    pub fn unload_if_idle(&self, idle: Duration) -> bool {
        let mut s = self.state.lock().unwrap();
        if s.loaded.is_some() && s.last_used.map(|t| t.elapsed() >= idle).unwrap_or(true) {
            s.loaded = None;
            info!("model unloaded after idle");
            return true;
        }
        false
    }

    /// Ask any in-flight generation to stop at the next token.
    pub fn cancel_current(&self) { self.cancel.store(true, Ordering::Relaxed); }

    fn resolve_model_file(&self, s: &State) -> Result<String> {
        if let Some(sel) = &s.selected { return Ok(sel.clone()); }
        // Default to the first valid installed model (smallest first, so an accidental big model is not picked).
        let mut inst: Vec<_> = models::list_installed(&self.cfg.models_dir)?.into_iter().filter(|m| m.valid_gguf).collect();
        inst.sort_by_key(|m| m.size_bytes);
        inst.into_iter().next().map(|m| m.filename).ok_or(Error::NoModel)
    }

    fn ensure_loaded(&self, s: &mut State) -> Result<()> {
        let file = self.resolve_model_file(s)?;
        if s.loaded.as_ref().map(|l| l.filename.as_str()) == Some(file.as_str()) { return Ok(()); }
        s.loaded = None; // never hold two models
        let path = self.cfg.models_dir.join(&file);
        models::check_gguf_header(&path)?;
        let be = backend()?;
        let mut params = LlamaModelParams::default();
        if cfg!(target_os = "macos") { params = params.with_n_gpu_layers(999); }
        let t = Instant::now();
        let model = LlamaModel::load_from_file(be, &path, &params).map_err(|e| Error::Ai(format!("could not load model {file}: {e}")))?;
        let template = model.chat_template(None).ok();
        info!("loaded {file} in {:?}", t.elapsed());
        s.loaded = Some(Loaded { model, filename: file, template, loaded_at: Instant::now() });
        Ok(())
    }

    /// Blocking generation. Call from `spawn_blocking`.
    pub fn complete_blocking(&self, req: &CompletionRequest) -> Result<String> {
        self.cancel.store(false, Ordering::Relaxed);
        let mut guard = self.state.lock().unwrap();
        self.ensure_loaded(&mut guard)?;
        guard.last_used = Some(Instant::now());
        let loaded = guard.loaded.as_ref().unwrap();
        let be = backend()?;
        let model = &loaded.model;

        let chatml = || format!("<|im_start|>system\n{}<|im_end|>\n<|im_start|>user\n{}<|im_end|>\n<|im_start|>assistant\n", req.system, req.user);
        let prompt = match &loaded.template {
            Some(t) => {
                let msgs = vec![
                    LlamaChatMessage::new("system".into(), req.system.clone()).map_err(|e| Error::Ai(e.to_string()))?,
                    LlamaChatMessage::new("user".into(), req.user.clone()).map_err(|e| Error::Ai(e.to_string()))?,
                ];
                // llama.cpp only renders templates it recognizes; fall back to ChatML for anything else.
                model.apply_chat_template(t, &msgs, true).unwrap_or_else(|e| { debug!("chat template unsupported ({e}); using ChatML"); chatml() })
            }
            None => chatml(),
        };
        let vocab = model.vocab();
        let tokens = vocab.tokenize(prompt.as_bytes(), false, true);
        let n_ctx = self.cfg.n_ctx.min(model.n_ctx_train().max(256));
        if tokens.len() as u32 + 16 >= n_ctx {
            return Err(Error::Ai(format!("prompt is too long for the context window ({} tokens, limit {n_ctx})", tokens.len())));
        }
        let max_new = req.max_tokens.min(n_ctx - tokens.len() as u32 - 1);
        let n_batch = 512u32.min(n_ctx);
        let ctx_params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(n_ctx))
            .with_n_batch(n_batch)
            .with_n_threads(self.cfg.n_threads)
            .with_n_threads_batch(self.cfg.n_threads);
        let mut ctx = model.new_context(be, ctx_params).map_err(|e| Error::Ai(format!("context creation failed: {e}")))?;

        // Prompt evaluation in chunks.
        let mut batch = LlamaBatch::new(n_batch as usize, 1);
        let last = tokens.len() - 1;
        let mut pos = 0usize;
        while pos < tokens.len() {
            batch.clear();
            let end = (pos + n_batch as usize).min(tokens.len());
            for (i, t) in tokens[pos..end].iter().enumerate() {
                batch.add(*t, (pos + i) as i32, &[0], pos + i == last).map_err(|e| Error::Ai(e.to_string()))?;
            }
            ctx.decode(&mut batch).map_err(|e| Error::Ai(format!("decode failed: {e}")))?;
            pos = end;
            if self.cancel.load(Ordering::Relaxed) { return Err(Error::Cancelled); }
        }

        let mut samplers = vec![];
        if req.json { samplers.push(LlamaSampler::grammar(model, JSON_GBNF, "root").map_err(|e| Error::Ai(format!("grammar: {e}")))?); }
        if req.temperature <= 0.0 {
            samplers.push(LlamaSampler::greedy());
        } else {
            samplers.extend([LlamaSampler::top_k(40), LlamaSampler::top_p(0.95, 1), LlamaSampler::temp(req.temperature), LlamaSampler::dist(1234)]);
        }
        let mut sampler = LlamaSampler::chain_simple(samplers);

        let started = Instant::now();
        let mut out: Vec<u8> = Vec::new();
        let mut n_cur = tokens.len() as i32;
        let mut batch_idx = batch.n_tokens() - 1;
        for _ in 0..max_new {
            if self.cancel.load(Ordering::Relaxed) { return Err(Error::Cancelled); }
            if started.elapsed() > self.cfg.max_generation_time { return Err(Error::Ai("generation timed out".into())); }
            let tok = sampler.sample(&ctx, batch_idx);
            if vocab.is_eog(tok) { break; }
            out.extend_from_slice(&vocab.token_to_piece(tok, false, None));
            batch.clear();
            batch.add(tok, n_cur, &[0], true).map_err(|e| Error::Ai(e.to_string()))?;
            n_cur += 1;
            batch_idx = 0;
            ctx.decode(&mut batch).map_err(|e| Error::Ai(format!("decode failed: {e}")))?;
        }
        debug!("generated {} bytes in {:?}", out.len(), started.elapsed());
        Ok(String::from_utf8_lossy(&out).into_owned())
        // `ctx` (KV cache) drops here; the model stays loaded until unload()/idle unload.
    }
}

impl InferenceBackend for LlamaEngine {
    fn complete(&self, req: CompletionRequest) -> BoxFuture<'_, Result<String>> {
        let me = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || me.complete_blocking(&req)).await.map_err(|e| Error::Ai(format!("inference task failed: {e}")))?
        })
    }
    fn model_label(&self) -> String {
        let s = self.state.lock().unwrap();
        s.loaded.as_ref().map(|l| l.filename.clone()).or_else(|| s.selected.clone()).unwrap_or_else(|| "local-llama".into())
    }
}

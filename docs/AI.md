# Local AI

* Runtime: llama.cpp compiled into the app via `llama-cpp-2` (Metal on Apple Silicon with `--features metal`). No Ollama, no external service.
* Nothing loads at startup. The model loads on the first AI task, one model at a time, and unloads after `model_idle_unload_minutes` or on demand. A fresh context (KV cache) is created per request and dropped after.
* Models: `crates/ai/src/models.rs` lists suggested GGUF files (Qwen2.5 1.5B/3B/7B, Llama 3.2 3B, Q4_K_M). **URLs and sizes are unverified** from the build environment. Downloads are explicit, resumable (`.part` + Range), HTTPS-only, checked for GGUF header, optional SHA-256, cancellable. You can also import any local `.gguf`. Compatibility check compares RAM and free disk.
* Two AI jobs only: resume tailoring and cold-email bodies. Everything else (discovery, ranking, tracking, Writing DNA, parsing) is deterministic and works with no model.
* **No model installed?** Tailoring falls back to a model-free selector that keeps your original wording; emails use a fill-in template built from your profile. Both are flagged in the UI.
* **Grounding** (`grounding.rs`): rewritten bullets may not add numbers, technologies, names, URLs/emails or placeholders absent from their source; summaries/emails may only use facts from the profile. Violations fall back to your original text; unknown IDs are dropped; employment history is always kept in full.
* JSON output is grammar-constrained (llama.cpp GBNF) and validated; one corrective retry; then deterministic fallback.
* **What was actually run**: a 0.5 MB random-weight model (`scripts/make_tiny_gguf.py`) to test load/tokenize/decode/grammar/unload/error paths. Output quality, speed and memory of real models are **unmeasured**.

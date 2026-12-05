#!/usr/bin/env python3
"""Generate a TINY RANDOM-WEIGHT llama-architecture GGUF for exercising the inference pipeline
(load -> tokenize -> decode -> grammar-constrained sampling -> unload). It produces gibberish by design;
it verifies plumbing, NOT output quality. Usage: make_tiny_gguf.py out.gguf"""
import sys
import numpy as np
import gguf

out = sys.argv[1] if len(sys.argv) > 1 else "tiny-random.gguf"
rng = np.random.default_rng(7)
n_embd, n_layer, n_head, n_ff, n_ctx = 64, 2, 4, 128, 512

# SentencePiece-style vocab: specials, 256 byte-fallback tokens, then a few word pieces
tokens = ["<unk>", "<s>", "</s>"] + [f"<0x{i:02X}>" for i in range(256)]
types = [gguf.TokenType.UNKNOWN, gguf.TokenType.CONTROL, gguf.TokenType.CONTROL] + [gguf.TokenType.BYTE] * 256
scores = [0.0] * len(tokens)
pieces = ["▁the", "▁a", "▁and", "▁I", "▁to", "▁of", "▁in", "▁is", "▁for", "▁with", "▁on", "▁Rust", "▁role", "▁team", "▁engineer", "{", "}", "\"", ":", ",", "▁"] + [chr(c) for c in range(ord("a"), ord("z") + 1)] + [chr(c) for c in range(ord("A"), ord("Z") + 1)] + [str(d) for d in range(10)] + [".", "-", "_", "/", "[", "]"]
for p in pieces:
    tokens.append(p); types.append(gguf.TokenType.NORMAL); scores.append(-1.0)
n_vocab = len(tokens)

w = gguf.GGUFWriter(out, "llama")
w.add_name("tiny-random-test")
w.add_context_length(n_ctx); w.add_embedding_length(n_embd); w.add_block_count(n_layer)
w.add_feed_forward_length(n_ff); w.add_head_count(n_head); w.add_head_count_kv(n_head)
w.add_layer_norm_rms_eps(1e-5); w.add_rope_dimension_count(n_embd // n_head); w.add_file_type(gguf.LlamaFileType.ALL_F32)
w.add_tokenizer_model("llama"); w.add_token_list(tokens); w.add_token_scores(scores); w.add_token_types(types)
w.add_bos_token_id(1); w.add_eos_token_id(2); w.add_unk_token_id(0); w.add_add_bos_token(True)
w.add_chat_template("{% for m in messages %}<s>{{ m['role'] }}: {{ m['content'] }}\n</s>{% endfor %}{% if add_generation_prompt %}<s>assistant: {% endif %}")

def t(name, *shape): w.add_tensor(name, (rng.standard_normal(shape) * 0.05).astype(np.float32))
t("token_embd.weight", n_vocab, n_embd)
w.add_tensor("output_norm.weight", np.ones(n_embd, dtype=np.float32))
t("output.weight", n_vocab, n_embd)
for i in range(n_layer):
    w.add_tensor(f"blk.{i}.attn_norm.weight", np.ones(n_embd, dtype=np.float32))
    w.add_tensor(f"blk.{i}.ffn_norm.weight", np.ones(n_embd, dtype=np.float32))
    for n in ("attn_q", "attn_k", "attn_v", "attn_output"): t(f"blk.{i}.{n}.weight", n_embd, n_embd)
    t(f"blk.{i}.ffn_gate.weight", n_ff, n_embd); t(f"blk.{i}.ffn_up.weight", n_ff, n_embd); t(f"blk.{i}.ffn_down.weight", n_embd, n_ff)
w.write_header_to_file(); w.write_kv_data_to_file(); w.write_tensors_to_file(); w.close()
print(f"wrote {out}")

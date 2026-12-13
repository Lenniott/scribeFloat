# LLM-authored regex for ≤400-char discourse cleanup

Scratch bake-off: can a small local model emit a **deletion regex** (or exact span) per chunk, applied with fail-open safety, beat a static regex / repeat rule against `scripts/multispeaker.*.json`?

Harness: [`.scratch/small_llm/regex_chunk_cleanup.py`](regex_chunk_cleanup.py)  
Artifacts: [`.scratch/small_llm/regex-eval/`](regex-eval/)

## Gold rule (current)

Delete abandoned stutters/restarts **and** spoken fillers (`um`, `uh`, `like`, `you know`, `I mean`, `yeah`, `mhm`, `mm`). Keep emphatic repeats and real Yes/No/Okay/Right answers. See [`multispeaker-eval.md`](multispeaker-eval.md).

## Setup note (Ollama)

This cloud agent **cannot reach a laptop Ollama**. For the original bake-off we installed Ollama on the agent VM (`qwen2.5:0.5b`, `smollm2:360m`). Point the harness at any local Ollama via the existing `OLLAMA=http://127.0.0.1:11434/api/generate` contract.

## Chunking

Turns are split to **≤400 characters** at sentence boundaries, then word-wrapped. On the multispeaker fixture only turns 1 and 2 need a split.

## Methods

| Method | What it does |
|---|---|
| `noop` | Unchanged baseline |
| `adjacent_repeat` | Static adjacent-repeat regex, then strip fillers |
| `false_start_regex` | Adjacent repeats + hand false-start patterns + fillers (dev-set ceiling) |
| `repeat_rule` | Existing repeat detector + strip fillers |
| `strip_fillers` | Filler deletion only |
| `adjacent_then_fillers` | Same idea as adjacent_repeat (kept for older command lines) |
| `llm_literal` / `llm_regex` / `rule_then_literal` | Tiny-model deletion proposals with safety caps |

## Earlier bake-off note

The first LLM-regex tables were scored under an **older keep-fillers gold**. Re-run before citing numbers:

```bash
python3 -B .scratch/small_llm/regex_chunk_cleanup.py /tmp/regex-eval.json --skip-llm
python3 -B .scratch/small_llm/regex_chunk_cleanup.py /tmp/regex-eval.json --model qwen2.5:0.5b
```

Takeaway that still holds: free-form regex generation from sub‑1B models is weak; deterministic adjacent-repeat + filler strip is the fail-open starting point; non-adjacent restarts need candidate detection or a stronger model.

## Decision (2026-04-13)

**Regex is not a valid primary path for discourse repair.**

Why:
- Adjacent-repeat + filler strip only covers the easy subset (~41/56 on current gold).
- Hand false-start patterns can climb higher only by overfitting this meeting.
- Asking a small LLM to *author* a per-chunk regex does not work (unsafe/broad patterns or no useful match).
- The remaining repairs are semantic (abandoned intent, “X or Y” corrections), not regular-language.

Keep: deterministic adjacent-repeat / filler strip only as a cheap **fail-open preprocess**, not as the repair system.

Pursue instead: candidate-span detection → KEEP/DELETE (or short literal delete), or a stronger local model under the existing faithfulness gates — not regex generation.

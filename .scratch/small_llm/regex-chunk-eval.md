# LLM-authored regex for ≤400-char discourse cleanup

Scratch bake-off: can a small local model emit a **deletion regex** (or exact span) per chunk, applied with fail-open safety, beat a static regex / repeat rule against `scripts/multispeaker.*.json`?

Harness: [`.scratch/small_llm/regex_chunk_cleanup.py`](regex_chunk_cleanup.py)  
Artifacts: [`.scratch/small_llm/regex-eval/`](regex-eval/)

## Setup note (Ollama)

This cloud agent **cannot reach a laptop Ollama** (`127.0.0.1:11434` on the developer machine is not on the VM network). For this run we installed Ollama on the agent VM and pulled:

| Model | Size (approx) |
|---|---|
| `qwen2.5:0.5b` | ~397 MB |
| `smollm2:360m` | ~725 MB |

To point the harness at your own Ollama later, keep the existing `OLLAMA=http://127.0.0.1:11434/api/generate` contract from `scripts/eval_transcript_chunks.py` and run the script on a machine that can see that server.

## Chunking

Turns are split to **≤400 characters** at sentence boundaries, then word-wrapped. On the multispeaker fixture only turns 1 and 2 need a split (460 / 547 chars → 2 chunks each). Everything else is one chunk.

## Important gold conflict

The multispeaker gold rule **keeps fillers** (`um`, `uh`, `like`, `you know`, `I mean`, `yeah`, `mhm`). An arm that strips fillers will fail content checks even when it “looks cleaner.” False-start / stutter deletion is the scored job.

## Methods

| Method | What it does |
|---|---|
| `noop` | Unchanged baseline |
| `adjacent_repeat` | Static regex for 1–4 word immediate repeats |
| `false_start_regex` | Adjacent repeats + hand patterns mined from this gold (dev-set ceiling) |
| `repeat_rule` | Existing `eval_local_decisions.allowed_repeat` detector |
| `strip_fillers` | Curiosity: drop filler tokens |
| `llm_literal` | Model quotes ≤6-word exact span to delete |
| `llm_regex` | Model emits a Python regex; first match only; ≤6-word / safety gates |
| `rule_then_literal` | `repeat_rule` then one LLM literal delete |

Safety for LLM arms: compile/match, deletion-only subsequence, max 6 words removed, reject emptying contentful chunks, reject >35% of the chunk.

## Results (this VM)

### Offline / hand regex

| Method | Repairs | Content | Time |
|---|---:|---:|---:|
| noop | 0/22 | 61/61 | ~0 s |
| adjacent_repeat | **6/22** | **61/61** | ~3 ms |
| repeat_rule | **7/22** | **61/61** | ~16 ms |
| false_start_regex | **14/22** | **61/61** | ~9 ms |
| strip_fillers | 0/22 | 40/61 | ~1 ms |

`false_start_regex` is overfit to this meeting — treat it as a **regex ceiling**, not a candidate to ship.

### Small LLM → regex / literal (warm, temp 0, seed 42)

| Model | Method | Repairs | Content | Notes |
|---|---|---:|---:|---|
| qwen2.5:0.5b | llm_literal | 0/22 | 53/61 | Many misses; when it hits, often wrong span |
| qwen2.5:0.5b | llm_regex | 0/22 | 59/61 | Almost always rejected (bad pattern / too aggressive) |
| qwen2.5:0.5b | rule_then_literal | 6/22 | 52/61 | Rule helps repairs; LLM then damages content |
| smollm2:360m | llm_literal | 0/22 | 54/61 | Same failure mode |
| smollm2:360m | llm_regex | 0/22 | 60/61 | Effectively no-op after safety |
| smollm2:360m | rule_then_literal | 7/22 | 53/61 | Same: rule good, LLM hurts |

Per-chunk LLM cost on this CPU box: ~0.4–1.5 s for literal, ~1–2 s for regex (39 chunk calls ≈ 17–70 s wall for the fixture).

## Takeaways

1. **Static adjacent-repeat regex is the clear win for a first fail-open path** — 6–7 real repairs, zero content loss, sub-millisecond.
2. **Asking a sub‑1B model to invent a regex for the chunk does not work yet.** Patterns are too broad (`\b\w+\b`), JSON often truncates, or the deleted span is paraphrased (literal miss). Safety gates correctly refuse most of it → ~noop on repairs.
3. **Literal “quote the span” is easier than regex for tiny models, but still unsafe** without hard caps; with caps it mostly fails to match and still loses content when it does.
4. **Filler stripping fights the current gold.** If product intent flips to strip fillers, that needs a separate rubric — do not mix it into discourse-repair scoring.
5. **Non-adjacent restarts** (`I was I mean`, `guess was or my understanding`, `if they're not if they don't are not`) need either a stronger model, a candidate-span detector + KEEP/DELETE (existing `eval_local_decisions` shape), or fixture-specific regex — not free-form regex generation from 0.5B.

## Suggested next plays

- Keep deterministic adjacent-repeat (and the existing repeat rule) as discourse-repair fail-open.
- If still wanting LLM-in-the-loop: **detect candidates first** (repeat windows / “X or Y” / “sorry,”), ask only KEEP/DELETE or “quote ≤6 words,” never free rewrite and never unbounded regex.
- Re-run the same harness against a 1–3B model on a machine with the user’s Ollama when available: `python3 -B .scratch/small_llm/regex_chunk_cleanup.py OUT.json --model <name>`.
- Do not promote `false_start_regex` without a held-out transcript; it was written against this gold.

## Commands

```bash
# Offline arms only
python3 -B .scratch/small_llm/regex_chunk_cleanup.py /tmp/regex-eval.json --skip-llm

# Local Ollama (server must be up)
ollama pull qwen2.5:0.5b
python3 -B .scratch/small_llm/regex_chunk_cleanup.py /tmp/regex-eval.json --model qwen2.5:0.5b
python3 scripts/score_multispeaker.py /tmp/some-output.json   # if you extract a turns doc
```

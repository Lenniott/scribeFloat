# Small LLM enrichment jobs

Research-only (Ollama). Product must stay offline/bundled — `PRIVACY.md`.

**Model:** `qwen3:0.6b-q4` (~396 MB). **Concept style A:** paraphrase / topic sentence.

## Jobs

| # | Job | Output | App fills |
|---|-----|--------|-----------|
| 1 | Name note | `{ "title" }` ≤8 words | — |
| 2 | Note → Domain | `{ "name", "description", "keywords" }` | `id`, `threshold`, dates, speakers, empty `concepts` |
| 3 | Domain notes → Concept | `{ "text" }` topic sentence | `id`, `scope: all` |

## Setup / eval

```bash
ollama create qwen3:0.6b-q4 -f .scratch/small_llm/models/Modelfile.qwen3-0.6b-q4
python3 -B .scratch/small_llm/eval_enrichment.py /tmp/enrichment-eval.json
```

HF: [unsloth/Qwen3-0.6B-GGUF](https://huggingface.co/unsloth/Qwen3-0.6B-GGUF) `Qwen3-0.6B-Q4_K_M.gguf`.

## Bake-off result

Q4 is the size floor that passes all three on the multispeaker fixture (with hardened prompts). Smaller tags (Q3, Falcon-H1 0.5B, Hunyuan 0.5B, SmolLM2 360M) failed; larger Q5 / Ollama library `qwen3:0.6b` also pass but add weight. Failed weights removed from `models/`.

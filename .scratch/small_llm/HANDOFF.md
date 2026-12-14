# Handoff — small LLM enrichment

**Date:** 2026-12-14  
**Locked model:** `qwen3:0.6b-q4` (Qwen3-0.6B Q4_K_M, ~396 MB)  
**Next focus:** Use this model for the three enrichment jobs. Do not reopen the bake-off unless a new fixture fails.

## Decision

Go with **`qwen3:0.6b-q4`**.

- HF source: `unsloth/Qwen3-0.6B-GGUF` → `Qwen3-0.6B-Q4_K_M.gguf`
- Weights: `models/Qwen3-0.6B-Q4_K_M.gguf` (gitignored)
- Recreate Ollama tag:  
  `ollama create qwen3:0.6b-q4 -f .scratch/small_llm/models/Modelfile.qwen3-0.6b-q4`
- Confirm:  
  `python3 -B .scratch/small_llm/eval_enrichment.py /tmp/enrichment-eval.json`

Concept text style **A**: paraphrase / topic sentence (not a quote mashup).

Hardened title/domain prompts are required for Q4 to pass (soft prompts failed title/domain on the same weights). See `jobs.md`.

## Keep-set in this folder

| Path | Role |
|------|------|
| `HANDOFF.md` | This bridge |
| `jobs.md` | Job contracts + bake-off summary |
| `eval_enrichment.py` | Ollama harness (default `qwen3:0.6b-q4`) |
| `enrichment.gold.json` / `enrichment.rubric.json` | Multispeaker fixture |
| `models/Qwen3-0.6B-Q4_K_M.gguf` | Weights |
| `models/Modelfile.qwen3-0.6b-q4` | Ollama Modelfile (Qwen3 chat template) |
| `.gitignore` | Ignores `models/` / `*.gguf` |

Also: `scripts/multispeaker.gold.json`, `CONTEXT.md`, ADR-0020, `PRIVACY.md`.

LLM drafts only: app fills Domain `id`, `threshold`, dates, speaker filters, concept `scope` (default `all`).

## Product constraints (not built)

- App has no generative LLM yet (Whisper / Silero / Nemotron / BGE only).
- Ship path must stay offline/bundled like Whisper — not runtime Ollama/HF for end users.
- Research uses local Ollama only.

## Suggested next

1. Draft Agent Actions → user approve → `note_save_title` / `domain_save`.
2. Keep concept input short (`CONCEPT_BODY_CHAR_CAP` in eval).
3. Second fixture before claiming generalisation.
4. Tauri: bundled GGUF + in-process runtime; mirror `scripts/fetch-bundled-models.sh` / `PRIVACY.md`.

## Do not reopen

Falcon / Hunyuan / SmolLM2 / Qwen2.5 0.5B / Q3 as primary; cloud LLMs; Float UI from glossary alone.

## Suggested skills

1. `docs/agents/working-method.md` — session mode / whether to MAP tickets for product integration.
2. Design skill before UI (`AGENTS.md` → `skills/design-skill/query.py`).
3. ADR / writing-for-agents only if Binding a ship decision.
4. Read `PRIVACY.md` before any model bundling or network path.

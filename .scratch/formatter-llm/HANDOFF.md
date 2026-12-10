# HANDOFF — formatter LLM exploration

## Now

Exploring only. Map + research notes landed; no product code, no ADR yet.

## What’s true

- Pipeline today: Whisper → `cleanup_text` + dedup → Dictate paste. No LLM.
- Capture-time ASR phrases (ADR-0016) are the right chunk boundary to overlap
  formatting with later transcription.
- Draft system prompt + samples under `research/`. Gold bar is discourse repair:
  `sample-discourse-repair.md` (exact human target). Fixture
  `scripts/test_cleanup_audio.wav` is on main and merged into this branch.
- Recommended direction: small local cleanup FT (~0.3–0.6B GGUF), prompt/prefix
  cache, hard ≤-words validator, fail open to current cleanup; keep Whisper
  `segments` raw (ADR-0015).

## Frontier

Open research tickets 01 and 02 (model/runtime; latency/prompt fit). Ticket 03
(paste policy) waits on both. Prototype only after those close.

## Dirty tree

Expect only `.scratch/formatter-llm/**` from this session.

## Do not

- Do not bundle a model or add llama.cpp in this effort yet.
- Do not treat `docs/ideas/chunk.md` retrieval LLMs as this feature.
- Do not rewrite stored transcript segments for polish without a new decision.

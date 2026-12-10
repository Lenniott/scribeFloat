---
labels: [wayfinder:map]
---

# Map: Local chunked formatter LLM (Dictate polish)

## Destination

Decide whether ScribeFloat should run a **small local LLM** that polishes
speech-to-text in **overlapping chunks** (filler removal, punctuation,
paragraphs, self-corrections) **without adding Stop→paste latency** to Dictate —
by formatting completed ASR spans while later audio is still being transcribed,
with the system prompt held warm in a KV / prefix cache.

This effort is **explore → decide**. No product code until a prototype ticket
and an ADR (or an explicit park).

## Notes

- Today Dictate/Record post-process is **deterministic only**:
  `cleanup_text` (Whisper bracket noise) → phrase/block **dedup** → paste
  (`services/output/{cleanup,dedup,mod}.rs`). No LLM runtime in the app.
- Capture-time ASR already chunks on silence (`streaming_transcription.rs`,
  ADR-0016): ≥30 s context + 512 ms quiet before a phrase closes. That is the
  natural unit to feed a formatter **in parallel** with later Whisper work.
- Privacy lock: models stay local and bundled/seeded like Whisper — never send
  transcript text off-device (`PRIVACY.md`).
- Float’s future retrieval LLMs (gate/extract in `docs/ideas/chunk.md`) are a
  **different** job. This formatter is Dictate/output polish, not search.
- ADR-0015: Whisper lines remain the transcript atom for Notes/index. Polished
  Dictate paste can be a **derived string**; do not silently rewrite stored
  `segments` without a separate decision.

## Decisions so far

- Exploring session 2026-12-10: concept is viable; preferred shape is
  **overlap formatter with capture-time ASR phrases**, not a second full-pass
  after Stop. See [research/overview.md](research/overview.md).
- Prefer a **dictation-cleanup fine-tune** (or a small instruct model + hard
  output validator) over a general chat model: instruction-tuned bases will
  *answer* dictated questions and break paste. Prompt-injection resistance is
  a hard requirement for Dictate.
- Bundle-size starting point: ~230–400 MB GGUF (SmolLM2-360M / Qwen3-0.6B class),
  Apache-2.0 preferred. Prompt prefix cached once per process.
- Gold bar is **discourse repair** (false starts, abandoned restarts, explicit
  self-corrections like “And no”), not um-stripping. Canonical pair:
  [research/sample-discourse-repair.md](research/sample-discourse-repair.md)
  (exact human target; WAV at `scripts/test_cleanup_audio.wav`). Eval
  candidates on that pair first — mumble-cleanup-style FTs (false start /
  repair) may matter as much as BitVoice (punct + filler).

## Frontier

1. [Research: model + runtime shortlist](issues/01-model-runtime-shortlist.md) — open
2. [Research: latency budget vs sample prompt](issues/02-latency-and-prompt-fit.md) — open
3. [Decide: Dictate paste policy (raw first vs wait for polish)](issues/03-paste-policy.md) — blocked by 01, 02
4. Prototype ticket — only after 01–03 close

## Out of scope (this effort)

- Cloud / API formatters
- Replacing Whisper
- Float Layers / Triage / retrieval gate LLMs
- Reintroducing the old Settings “Replacements” product surface (spoken triggers
  are a separate Known issue)
- Fine-tuning infrastructure in-repo (may park as a later effort if a stock FT
  model is not enough for the custom English rules)

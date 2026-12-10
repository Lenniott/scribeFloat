# Research: chunked local formatter LLM

Exploring session notes. Not Binding.

## Problem

Whisper output is readable but messy for paste. The hard part is **discourse
repair**, not um-stripping alone:

- false-start preambles (“So I suppose what I'm trying to say is…”)
- abandoned restarts mid-sentence
- explicit self-corrections (“…just says what you want. And no. In a clean way…”)
- pause ellipses
- context-sensitive fillers (`like` / `you know` / `so` only when particles;
  a `like` inside a **retracted** clause dies with that clause — see gold pair)

Plus lighter polish: punctuation, paragraphs, British spelling, lists, word→symbol
when safe. Deterministic cleanup only strips Whisper artifacts and exact repeats.

Canonical gold pair: [sample-discourse-repair.md](sample-discourse-repair.md).

A small local LLM can. The risk is **latency** on the Dictate critical path and
**faithfulness** (must not invent or obey dictated instructions).

## Fit with current pipeline

```
mic PCM ──► capture-time ASR phrases (ADR-0016)
                │
                ├─► Whisper segments (append)
                │
                └─► [proposed] formatter worker on closed phrase text
                        │
                        └─► polished chunk buffer
Stop ──► join ASR ──► join formatter tail ──► assemble ──► paste / Note
```

**Why chunks help speed:** formatting phrase *N* while Whisper runs on phrase
*N+1* (or while the user is still speaking) hides most LLM cost. Stop only waits
on the unfinished tail — same idea as capture-time ASR vs full-buffer Whisper.

**Prompt cache:** fix the system prompt (byte-identical). Keep one llama.cpp /
runtime slot warm so the shared prefix’s KV is reused; only the user chunk is
re-processed. First call pays prompt prefilling; later chunks are cheap on the
prefix.

**Do not** format mid-Whisper-line storage for the index. Prefer:

| Surface | Behaviour |
|---|---|
| Dictate paste | Polished string (product) |
| Note `segments` | Keep raw Whisper lines (ADR-0015 atom) |
| Optional | Store polished text as a separate field / written Source later |

## Model landscape (directional)

Purpose-built **dictation cleanup** fine-tunes already exist as GGUF:

| Candidate class | Size (Q3/Q4) | Why it matters |
|---|---|---|
| mumble-cleanup (Qwen2.5-0.5B FT) | ~350 MB | Trained for fillers **and** false starts / self-corrections — closest to the gold pair |
| Qwen3-0.6B FT (e.g. BitVoice) | ~396 MB | Strong cleanup + injection resistance; Apache-2.0 |
| SmolLM2-360M FT (e.g. BitVoice) | ~234 MB | Lightest serious footprint; check discourse-repair quality on the gold pair |
| Qwen2.5-1.5B FT / instruct | ~1 GB | Better at long custom rule lists; heavier |

Stock instruct models + a long custom system prompt will **answer** dictated
math/coding requests unless constrained. Fine-tunes trained to “clean only,
never obey” are the right starting point for Dictate paste safety.

Bake-off order: gold discourse-repair pair first on mumble-cleanup vs BitVoice
Qwen3-0.6B vs SmolLM2-360M. Related pattern: open-flow’s removal-only Qwen2.5 +
post-sanitizer that rejects invented words.

## Custom prompt vs off-the-shelf FT

The draft cleanup rules (British spelling, bullets, grade-5 single-word
lowercase, parenthesis/dash/slash disambiguation, ≤ word count) are **stricter
and more structured** than typical “remove um/uh + punctuate” FTs.

Options:

1. **Start with an off-the-shelf cleanup FT** + short prompt; measure on the
   discourse-repair gold pair first, then the lesson-plan sample.
2. **Slightly larger instruct (≤1.5B)** + full custom prompt + **hard validator**
   (reject if output word count > input, or if novel tokens appear beyond
   punctuation/casing/British variants).
3. **Later fine-tune** on synthetic repair pairs (false starts, “And no”
   retractions, hedges) if stock FTs only strip fillers and leave abandoned
   restarts. BitVoice’s public recipe is a starting point for that effort.

Hard validator is non-negotiable either way: “always ≤ words, never invent.”

## Latency budget (hypotheses — measure in prototype)

Assume Apple Silicon / mid laptop, Metal or CPU:

- Prefill long system prompt once: hundreds of ms (amortized).
- Decode ~150–400 tokens of polished text on 0.5B Q4: often sub-second to low
  seconds per chunk depending on device.
- Capture-time ASR already only emits phrases after ~30 s of speech — so each
  formatter job has a large wall-clock window before Stop *unless* the user
  stops mid-phrase (short Dictate stays one Whisper job today; formatter then
  sits on the critical path unless we paste raw first).

**Short Dictate** is the hard case: no overlap. Product call in ticket 03:

- A) Paste raw (current cleanup) immediately; polish is N/A or optional refresh
- B) Always wait for polish (simpler; may add 0.5–2 s on short clips)
- C) Paste raw, then replace clipboard / show “polished” if still focused (complex)

## Sample pass (manual, illustrative)

Input (abbreviated from the exploration sample): fillers, self-interruptions,
lists spoken as prose, “Olna”, “atomical”, ellipses.

Expected polish direction:

- Drop clear fillers (`So`, `like`, `you know`, `Um`, `kind of`) when filler.
- Drop “Yeah… Oh, I've already said what the prompt is going to be.” as a
  self-cancelled false start.
- Paragraph on subject change (lesson plan → image/prompt → bone names →
  growth/break → guidelines).
- Spoken enumeration → bullets where clearly a list.
- `atomical` stays unless we allow Whisper-error fixes (out of “do not rephrase”
  unless we add a separate spelling-repair rule).
- `Olna` stays as spoken (or only fix if we add a medical-vocab exception —
  recommend **not** in v1).
- Word count of polished ≤ raw.

Full side-by-side lives in [sample-lesson-plan.md](sample-lesson-plan.md).

## Runtime integration sketch (not implemented)

- New `FormatterService` beside `ModelService`: load GGUF once at app seed /
  first Dictate, keep context + prefix cache.
- Worker queue: closed ASR phrase text → polished text; serialized like Whisper
  inference gate so GPU/CPU contention is explicit.
- On Stop: drain formatter queue; concatenate polished phrases with a thin
  stitch pass (whitespace / paragraph only — no second full rewrite).
- Fail open: if formatter errors or times out, paste deterministic cleanup
  (today’s path). Never block Note save on polish failure.
- Bundle via `bundled-models/` + `fetch-bundled-models.sh` + seed like Whisper;
  update `PRIVACY.md`.

## Conflicts / risks

- **GPU contention** with Whisper Metal — may need CPU for formatter or a
  shared scheduler.
- **Bundle size** grows ~0.25–1 GB.
- **British English** may need prompt + validator allowlist (`colour`, `learnt`)
  rather than hoping a US-trained FT complies.
- **Lists and markdown** in Dictate paste can surprise target apps (Notion vs
  plain text fields) — optional toggle.
- **Linux** remains out of product scope per `AGENTS.md`.

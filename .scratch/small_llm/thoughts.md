---
name: Formatter polish intent
overview: Engineering intent for a small local on-device LLM—discourse repair for Dictate and Record when faithful, light speaker-boundary repair when diarization mis-cuts, plus Note rename/tag for findability—orthogonal, event-driven, overlapped for latency, fast, small, and DRY.
todos:
  - id: intent-adr
    content: Capture signed-off intent as aspirational ADR (shared runtime; repair, speaker-fix, classify as orthogonal event jobs; Record gated on faithfulness)
    status: pending
  - id: gold-eval
    content: Bake-off candidates against discourse-repair gold WAV/text; require no invention before enabling on Record
    status: pending
  - id: speaker-eval
    content: Add multi-speaker gold cases where Sortformer boundaries are wrong; score boundary reassignment without wording changes
    status: pending
  - id: classify-eval
    content: Define a tiny rename/tag gold set (Dictate + Record) and score the same runtime on Note metadata quality
    status: pending
  - id: prototype-overlap
    content: Prototype repair on phrase-closed events with fail-open cleanup; measure Stop wait vs baseline (Dictate first, then Record)
    status: pending
  - id: prototype-speaker
    content: Prototype speaker-boundary pass after diarization stamp / Note-freeze; fail-open leave Sortformer labels
    status: pending
  - id: prototype-classify
    content: Prototype async title/tags on Note-freeze after paste/save path; surface in Notes browse/filter
    status: pending
isProject: false
---

# Intent: small local LLM for polish, speakers, and findable Notes

## Brain

Three user pains, one small on-device capability:

1. **Transcript quality (Dictate and Record)** — turn messy speech-to-text into the speaker’s **last committed intent**: false starts, abandoned restarts, “And no” corrections, **and** spoken fillers (`um`/`uh`/`like`/`you know`/`I mean`/`yeah`/`mhm`). Gold: [`scripts/multispeaker.gold.json`](../../scripts/multispeaker.gold.json) (+ monologue WAV when available: [`scripts/test_cleanup_audio.wav`](../../scripts/test_cleanup_audio.wav)).
2. **Who-said-what drift** — Sortformer / channel labels are not second-by-second perfect. When a fragment clearly belongs in the other person’s turn, **reassign the existing words**—do not invent speech. Helps readable screenplay and speaker-filtered search.
3. **Findability** — date alone is not enough. After Dictate/Record, a short **rename + tags** pass makes Notes skimmable by topic.

**Record/Scribe answer: yes, same discourse repair**—but only when the model stays faithful (≤ words, no new content, no answered commands). If it hallucinates, Record keeps raw Whisper + deterministic cleanup; do not ship “pretty but wrong” meeting notes.

Privacy unchanged: local only. No cloud.

Jobs stay **orthogonal** and share a **DRY runtime**—not one entangled mega-prompt.

## Engineering principles

| Principle | Meaning here |
|---|---|
| **Orthogonal** | ASR, discourse repair, speaker-boundary repair, Note classify/rename, and Float retrieval remain separate concerns. Each has its own event, prompt, and fail-open. |
| **Event-driven** | Discourse repair reacts to **phrase-closed** (continuous ASR / ADR-0016). Speaker repair reacts to **speakers-stamped / Note-freeze** (after diarization). Classify reacts to **Note-freeze**—not every phrase. |
| **Overlap to cut wait** | Repair phrase *N* while ASR continues (Dictate critical path). Record can repair in the same overlapped way for mic phrases; speaker + classify stay **after** freeze so they do not invent a second Stop tax. |
| **Faithful or off** | Hard gate for Record (and for any write-back that touches labels): no invented words; repair output ≤ input words; speaker pass only moves/re-labels existing spans. Fail open to today’s transcript. |
| **Fast / small / DRY** | One sub‑GB model class, loaded once; fixed prompt prefixes per job. One capability module; thin consumers for Dictate paste, Record note view/export, metadata. |

## Profile intent

| Profile | Discourse repair | Speaker boundary repair | Rename + tags |
|---|---|---|---|
| **Dictate** | Yes — paste/view quality; overlap with continuous ASR | N/A (usually unlabeled) | Yes — async after paste |
| **Record** | Yes — **if faithful**; same job as Dictate | Yes — after Sortformer stamp; reassign clear mis-cuts only | Yes — async after freeze |

## Intentional shape

```mermaid
flowchart LR
  pcm[MicPCM] --> asr[CaptureTimeASR]
  asr -->|phraseClosed| repair[DiscourseRepair]
  asr -->|Segment append| segs[RawSegments]
  repair --> dictateOut[DictatePaste]
  repair --> recordView[RecordReadableView]
  segs --> freeze[Note freeze ADR-0015]
  freeze -->|speakersStamped| speakerFix[SpeakerBoundaryRepair]
  speakerFix --> labeled[LabeledSegments]
  freeze -->|noteFrozen| classify[RenameAndTag]
  classify --> meta[NoteMetadata title tags]
  meta --> find[Browse and search]
  repair -.->|fail open| det[DeterministicCleanup]
  speakerFix -.->|fail open| sortformer[Keep Sortformer labels]
  classify -.->|fail open| dateTitle[Date based title only]
```

## Speaker repair (intent only)

- **In:** frozen Whisper lines with provisional `speaker` (ADR-0015 / ADR-0014 anonymous slots).
- **Out:** same words, better turn boundaries—move clearly mis-attributed fragments to the neighboring speaker when context makes ownership obvious.
- **Not in:** inventing dialogue, merging meaning across people, or replacing diarization wholesale.
- **Why:** who-said-what is not frame-accurate; a light linguistic pass after the clock-based stamp improves reading and “things Alice said” filters without a second audio model.

## How this relates to search

- Passage search can stay lexical and LLM-free over segments.
- Better speaker labels improve speaker-filtered retrieval.
- Titles/tags improve Note-level findability when you only remember the topic.
- Full Float Layers / Triage remains later; this is thin local assist, not the Float Area.

## What stays true

- Whisper text remains the atom; repair prefers a **derived readable view** for paste/export. Speaker repair may update `**segment.speaker` only** (labels), not fabricate text.
- Deterministic cleanup is discourse-repair fail-open.
- Classify and speaker-repair never block Dictate paste or Note save.
- Hallucination on Record ⇒ leave raw path on; do not “beautify” meetings into fiction.
- Retrieval gate/extract LLMs in `docs/ideas/chunk.md` stay a different effort.

## Success criteria (intent-level)

- Dictate and Record share one discourse-repair job; Record ships only behind a faithfulness bar.
- Long captures: Stop→paste / first readable Note not dominated by full re-polish or classify.
- Gold monologue cleans to the committed sentence; multi-speaker gold shows clearer turns without new wording.
- Notes get usable titles/tags; findable by topic, not only date.
- Thin surfaces: phrase→repaired text; stamped lines→re-labeled lines; frozen Note→`{title, tags}`; one shared local LLM underneath.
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

1. **Transcript quality (Dictate and Record)** — turn messy speech-to-text into the speaker’s **last committed intent** (false starts, abandoned restarts, “And no” corrections—not um-stripping alone). Gold: [`.scratch/formatter-llm/research/sample-discourse-repair.md`](.scratch/formatter-llm/research/sample-discourse-repair.md) + [`scripts/test_cleanup_audio.wav`](scripts/test_cleanup_audio.wav).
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

## First Note metadata benchmark

Tested the two smallest locally installed generative models on Note title and tag suggestions. The first prompt included one example and ran on six inputs. The shorter prompt removed the example, normalized tag casing and count in code, and ran on the same six inputs plus three new ones. The fixtures include one meeting excerpt, synthetic Dictate-like notes, two date or location corrections, and an acknowledgment with no useful subject.

| Model | Installed size | Shorter prompt median | Format passed | Title anchors passed | Tag anchors passed | All checks passed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| SmolLM2 135M | 270 MB | 716 ms | 1/9 | 0/9 | 1/9 | 0/9 |
| Qwen 2.5 0.5B | 397 MB | 420 ms | 8/9 | 3/9 | 6/9 | 2/9 |

Qwen gave useful titles for the meeting and Safari issue. It missed the final day in the reminder and offered a generic title for an acknowledgment. Its tags also described a planned repair as completed. The anchor rubric checks for a few expected words and known superseded details. A human reading the output can spot additional factual and relevance errors. The warm timings cover one request per fixture and exclude the initial model load.

For a prototype, Qwen is the candidate for title and tag suggestions. The benchmark supports preview and review at this stage. A Note title is display metadata. Note directories use the Note ID. A title-derived export filename can be handled when exporting.

```sh
python3 -B .scratch/small_llm/eval_note_metadata.py .scratch/small_llm/note-metadata-compact-results.json --compact --model smollm2:135m --model qwen2.5:0.5b
```


## Snapshot pilot on real Notes

Made a consistent SQLite backup from a read-only connection and verified its integrity. The snapshot contained 1,017 Notes. The pilot used a read-only connection to the snapshot and sent the five newest transcripts with 20 to 400 words to the installed models through local Ollama. It wrote a separate suggestions JSON next to the snapshot. Both files live in a private temporary directory outside the repository.

SmolLM2 returned structured suggestions for 0/5 Notes at a warm median of 719 ms. Qwen returned structured suggestions for 3/5 at 684 ms. These figures measure response parsing and latency. The suggestions are ready for manual quality review before any app integration. When the metadata step is ready, the intended trigger is after the transcript has been saved.


## Gemma 3 1B using MLX

Ran the 4-bit MLX community checkpoint offline on the same five Note IDs from the SQLite snapshot. Loading took 2.11 seconds from local disk. Median warm generation was 1.71 seconds. All five replies included a valid title and tags in a fenced JSON block with surrounding prose. A strict JSON parser accepted zero complete replies. Extracting the single fenced block recovered all five. One proposed title reflected an instruction the speaker had immediately withdrawn. Compared with the earlier Qwen pilot, the MLX run used prompt-based JSON generation and the Qwen run used a JSON schema enforced by its runtime. Results were saved next to the private snapshot.


## Smaller checkpoint for bundling

Gemma 3 270M at 4-bit used 144 MiB for MLX weights on disk. The bundled Whisper Small model uses 181 MiB. On the same five Notes and Mac, the 270M model produced 0/5 parseable suggestions with the longer JSON prompt at a warm median of 433 ms. A short prompt with a single output example produced 2/5 parseable suggestions at 260 ms. Both parsed replies copied the unrelated dentist example, leaving 0/5 usable suggestions. Both runs used local MLX. The existing 1B benchmark extracted 5/5 from fenced JSON at 1.7 seconds with 699 MiB of weights. Disk sizes exclude the inference runtime. A native runtime plus one packaged checkpoint is the target for prototyping a post-save metadata step.


## Longest transcript timing

The SQLite snapshot has 980 Notes with transcript text, with a median of 32 transcript words. Its longest transcript by both recorded duration and whitespace-separated word count is 1:07:54 and 10,047 words. The MLX prompt for the whole transcript, including instructions, totaled 13,521 tokens. Three 240-word excerpts from the beginning, middle, and end totaled 1,130 tokens with instructions.

| Checkpoint | Load from local disk | Warm excerpt request | Warm full request |
| --- | ---: | ---: | ---: |
| Gemma 3 270M 4-bit | 1.52 s | 0.74 s | 8.83 s |
| Gemma 3 1B 4-bit | 1.71 s | 2.55 s | 24.55 s |

Each request reached the 80-output-token limit. These are single-run processing measurements, with the raw replies saved beside the private snapshot. Title and tag quality for the sampled and full inputs remains unscored.


## Three sampled windows on the longest Note

Sampled one contiguous window from each third of the same 10,047-word transcript. The windows were presented in chronological order to each model in one request. At 180, 300, and 480 tokens per window, total input with instructions was about 620, 980, and 1,520 tokens. The 270M model took 0.61, 0.71, and 0.87 seconds and produced no parseable title and tags on any run. The 1B model took 1.74, 2.21, and 2.64 seconds for the comparable seed, and produced parseable responses but exceeded the requested tag count. Two additional seeds at 300 tokens per window produced different title emphases, with both runs taking 2.16 seconds on the 1B model.

Three windows of about 300 tokens are a starting budget for the prototype. Full text fits the same budget for short Notes. A stable selection per Note would make repeated suggestions comparable. This test used one long Note and measured variation and timing. It establishes no general quality optimum.


## Manual review of the longest Note

Wrote a reference title, three tags, and a coverage rubric from the longest Note in the private snapshot. Gemma 3 270M produced zero usable title/tag suggestions across eight runs. The runs covered full text and three draws of one 300-token excerpt per third, with JSON and a two-line output request. The model picked up some subtopics in excerpts but missed the assessment as the overall subject in every run. The full text did not recover it. This is a single difficult Note. The reference, raw outputs, and review live beside the snapshot.


## A fixed vocabulary with tag descriptions

Compared nine tag names with the same names plus one-sentence descriptions using the cached quantized BGE Small embedding model. The prototype computed normalized embeddings locally with ONNX Runtime on CPU and ranked by mean cosine similarity across excerpts. Tag vectors were prepared before measuring Note latency. One short passage represented each synthetic fixture. Three 300-token excerpts represented the longest Note, repeated at three sample seeds.

On ten labeled synthetic fixtures, names alone ranked the reference tag first in 7/10 and in the top three in 8/10. Descriptions improved those figures to 9/10 and 10/10. On the one real long Note, both methods ranked the reference tag first in 2/3 draws and in the top three in 3/3 draws. Median processing took about 9 ms for a short fixture and 302 ms for three excerpts, with vectors cached for the tags. Standalone runtime setup took 7.7 s on this run.

Gemma 270M was asked to return one tag number from the same described vocabulary on the same inputs. It returned zero valid single-number answers out of 13 with the unconstrained prompt. This did not evaluate constrained classification. The vector test measured ranking against one primary label per case. It does not calibrate an automatic apply threshold or establish precision for multiple tags or out-of-vocabulary Notes.


## First speaker-aware search chunks

Implemented the 300-token target and 400-token cap in the shared context search chunker. Transcript chunks use same-speaker lines, with legacy speaker blocks as a fallback for older labeled Notes. Search reads adjacent lines from the selected Note store after ranking. It uses the existing file-based vector index pending the SQLite migration.

Built a separate BGE index from the 1,017-Note snapshot. The result held 1,536 chunks, including 1,522 transcript chunks. Recounting with BGE's tokenizer confirmed a maximum of 400 tokens for transcript chunks. Every transcript span had one speaker label or was unlabeled. On a spot check, a specific phrase ranked the expected Note first and returned the speaker and neighboring lines. A broader query for the same discussion missed it in the top five. These checks verify the new chunking and context behavior. They do not measure overall retrieval quality.

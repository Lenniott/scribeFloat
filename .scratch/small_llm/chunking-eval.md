# Small LLM chunking evaluation

Compare a whole-transcript pass with chunked passes over the same text. Then replay a WAV through Record’s Whisper and Nemotron-3 paths to see whether the result survives real ASR boundaries, speaker-label errors, and contention during capture.

## 1. Compare from text first

Save the frozen input as ordered lines with stable indexes, timestamps, original text, and provisional speaker labels. Start with the existing 37-turn Gemini fixture and its discourse-repair rubric. For speaker repair, use that fixture as a clean-label control and make a copy with known wrong labels at speaker changes. Add hand-checked examples from actual Whisper lines and Nemotron-3 output before drawing conclusions about Record.

| Run | Text given to the model | Purpose |
| --- | --- | --- |
| No-op | Original transcript, no inference | Measures how much repair and misattribution are already present |
| Whole transcript | All lines in one call after input is ready | Quality reference for the same model and task |
| Chunks | Consecutive owned lines, no neighboring context | Measures what is lost at chunk boundaries |
| Chunks with context | Same owned lines, up to two read-only lines on each side | Measures whether neighboring lines recover boundary cases |

Use the same model, prompt, decoding settings, output contract and fallback in every inference arm. Record the model version and token counts. Start with a 256-token target for owned text and repeat at 512 tokens. Pack whole lines and cut at nearby speaker transitions when trusted labels are available. Keep the cuts identical for both chunk arms. For oversized single lines, preserve the line and either process it alone within the model’s hard limit or return its input unchanged and record the fallback. If the whole transcript exceeds the model’s context window, report that arm as unavailable for the fixture and retain the complete input in the chunked run.

Treat overlap as read-only. Every line has exactly one owner. Materialize each result in original line order. A malformed or failed response falls back for its entire owned span and counts as a fallback in the report. For discourse repair, score deletions against original token positions and preserve the raw Whisper lines. For speaker repair, return only line indexes and proposed labels from the existing speaker set. A Whisper line that spans two people cannot be repaired by changing its whole-line label. Report these cases separately as alignment limits.

Include a false start resolved across a cut, a long same-speaker turn split by the size target, a short interjection between two longer turns, and an ambiguous handoff that should be left alone. Force cuts on either side of the same annotated repair to check seam sensitivity. Use the later right-hand lines only after they arrive when replaying a capture-time arm.

## 2. Score quality and timing separately

| Measure | How to score it |
| --- | --- |
| Assembly and faithfulness | Every input line has one owner, output preserves line IDs and order, and no overlap is emitted twice. Discourse output is a deletion-only subsequence. Speaker repair preserves exact text and timestamps. Report invalid responses and fallbacks separately from the assembled output. |
| Discourse content and repair | Report content checks retained and gold repairs completed as separate counts, for the whole fixture and for cases whose evidence straddles a cut. On the current fixture, require 61/61 content checks and inspect every repair the chunked arm loses relative to the whole-transcript arm. |
| Who said what | Map anonymous slots to reviewed speakers once per diarization run and reuse the mapping across its text arms. On reviewed, unambiguous lines, count wrong-to-right changes, right-to-wrong changes, and wrong-to-wrong changes. Report correction recall as wrong-to-right divided by incorrect input labels, edit precision as wrong-to-right divided by all edits, and false edits on the clean control as a raw count. Show the same counts for boundary cases. |
| Stop and readiness | On real-time replay, measure Stop to first saved readable Note, Stop to repaired text, and Stop to final speaker labels. Log job duration, calls, input tokens including overlap, and peak memory. Report cold and warm runs separately and retain individual timings for small samples. |

For the first bake-off, require all assembly and faithfulness checks, all reviewed content retained, and zero relabels on the clean control. Prefer chunking if it matches whole-pass repairs on the smoke cases and materially reduces the wait for usable output on the same machine. Inspect every disagreement before setting a release threshold. The existing weighted score combines content and repair and is unsuitable for deciding this comparison. Keep title and tag scoring separate at Note scope.

### Verified scorer controls

```sh
python3 scripts/score_multispeaker.py scripts/multispeaker.baseline.json
python3 scripts/score_multispeaker.py scripts/multispeaker.gold.json
```

Both pass the text gates and retain 61/61 content checks. The unchanged input completes 0/22 repairs and scores 89.3%. Gold completes 22/22 repairs and scores 100%. The scorer checks speaker labels for exact equality with the input. Use it for discourse repair and score proposed speaker changes separately. Gemini turn timings include zero-duration and overlapping turns. Use the fixture as text until the reference timing is reviewed against the WAV.

## First local benchmark

Run from the repository root with the bundled audio models and an installed Ollama model. The text harness uses the local Ollama server. The WAV replay feeds audio at recording cadence, then drains the same mic workers and runs the same transcript assembly as Record. The example supports `--warm` to preload Whisper before replay.

```sh
python3 -B scripts/eval_transcript_chunks.py /tmp/scribefloat-small-llm-text-eval.json
cargo run --offline --manifest-path src-tauri/Cargo.toml --example record_replay -- \
  scripts/multispeaker.wav /tmp/scribefloat-small-llm-record-replay.json
python3 -B scripts/eval_transcript_chunks.py /tmp/scribefloat-small-llm-stamped-eval.json \
  --record /tmp/scribefloat-small-llm-record-replay.json --words 320
```

The first run used `qwen2.5:0.5b` (local model ID `a8b0c5157701`), temperature 0, seed 42, and an 8,192-token context window. The harness packs whole lines using 160- and 320-word targets as rough proxies for the proposed 256- and 512-token targets. It records actual prompt tokens per request. Both chunk sizes force a seam between the first and second “Aside” in turn 1. Both overlap arms add at most two read-only lines to either side. The speaker control uses Gemini turn boundaries and injects five known wrong labels into a copy. These runs use one prompt and response contract per job.

### Discourse repair on the scored text fixture

| Arm | Repairs | Content kept | Fallbacks | Total call time |
| --- | ---: | ---: | ---: | ---: |
| No-op | 0/22 | 61/61 | 0/0 | — |
| Whole transcript | 0/22 | 61/61 | 0/1 | 13.5 s |
| 160 words, no overlap | 0/22 | 60/61 | 2/7 | 60.3 s |
| 160 words, two lines of overlap | 0/22 | 61/61 | 6/7 | 135.3 s |
| 320 words, no overlap | 0/22 | 55/61 | 2/4 | 4.7 s |
| 320 words, two lines of overlap | 0/22 | 61/61 | 3/4 | 46.2 s |

Every Qwen arm missed the forced seam repair. The 320-word arm without overlap deleted most of the second line of the split turn, losing six content checks despite passing the deletion-only gate. Overlap led to attempted edits of read-only or repeated IDs and two generation-limit failures. A mocked gold-output control verified that the assembler and scorer can distinguish this boundary case. It scored 21/22 without seam context and 22/22 with it at both sizes, with all 61 content checks kept. These are single-run call times collected while working on the WAV benchmark. They do not establish warm-run latency or capture-time speedup.

### Speaker repair on the scored text fixture

On the clean-label control, the 160-word chunks without overlap changed five correct labels and fell back on three of six calls. The whole-transcript arm, the 160-word overlap arm, and both 320-word arms fell back on every call with this input. Their zero false edits came from preserving the input after validation failed. Common failures included labels outside the input speaker set, edits to unowned or repeated IDs, and hitting the generation limit.

Every arm corrected 0/5 injected errors. The 160-word chunks without overlap changed five originally correct labels again. All other inference arms fell back on every call in this control. The label correction metric was scored against the known injected changes, with Gemini attribution as the fixture reference.

### Warm replay of the first 45 seconds

Whisper committed eight lines at 34.9 seconds and three from the final tail. All 11 lines stayed in order and within the clip. Speaker stamping preserved the text and timestamps of every raw line and assigned three labels. The handoff around 32 seconds matched the speaker change between the question and reply in the Gemini reference text. This is a text cross-check without an audio-reviewed timing gold.

No ASR fallback was needed. Assembly finished 17.33 seconds after Stop, with 16.26 seconds spent waiting for the diarization worker to drain. This measured assembly in the replay example, which does no UI or Note persistence. The initial sandboxed run crashed at Metal buffer allocation. Runs with regular Metal access passed model initialization.

Qwen then processed those exact 11 stamped lines. The 48-word target gave three owned chunks on this excerpt.

| Job | Arm | Accepted changes | Fallbacks | Total call time |
| --- | --- | --- | ---: | ---: |
| Discourse | Whole transcript | None | 0/1 | 0.73 s |
| Discourse | Chunks | One added period | 1/3 | 5.48 s |
| Discourse | Chunks with overlap | None | 3/3 | 6.35 s |
| Speaker | Whole transcript | One relabel | 0/1 | 0.94 s |
| Speaker | Chunks | Two relabels | 0/3 | 2.42 s |
| Speaker | Chunks with overlap | None | 3/3 | 5.96 s |

Both speaker arms without overlap moved the opening line into the next speaker's turn. The chunked arm also assigned a later line from that next speaker back to the opening speaker. The Gemini text attribution agrees with the original Nemotron labels on both lines. Every output preserved line IDs and timestamps. Speaker output preserved the exact words. These model calls ran after replay and measure inference time independently of Stop-to-assembly.

### Full 262-second WAV replay

Live ASR committed one preview phrase and then overflowed its queue. The first phrase took 45.75 seconds, longer than the queue's 40.96 seconds of audio at the replay cadence. The replay discarded the partial live transcript and recovered with full-WAV Whisper. It assembled 88 lines in chronological order, all within the WAV bounds. Nemotron returned 330 ranges across five slots. All five slots survived onto the stamped lines, and one line was marked `Other`.

After Stop, diarization took 337.41 seconds to drain and the transcript assembled at 355.46 seconds. The debugger sample showed that the diarization worker was actively executing ONNX inference while the main thread waited for it. This was a single cold, debug-build replay with other benchmark and build work active. It exposes the worker backlog and exercises the ASR fallback. Release, warm, and isolated Stop performance still need separate measurements.

Manual cross-checks against the Gemini text suggest two different classes of speaker error. At 02:50, Whisper line 52 contains the end of one speaker's sentence and the beginning of another's. A whole-line label cannot fix that cut. At 03:12–03:14, lines 60 and 61 are separate utterances attributed to different speakers in the reference, but both are stamped `Speaker 5`. These are useful candidates for audio review because a whole-line relabel could address them.

| Job | Arm | Accepted changes | Fallbacks | Total call time |
| --- | --- | --- | ---: | ---: |
| Discourse | Whole transcript | None | 0/1 | 2.45 s |
| Discourse | 320-word chunks | None | 2/3 | 13.64 s |
| Discourse | 320-word chunks with overlap | None | 2/3 | 3.69 s |
| Speaker | Whole transcript | None | 1/1 | 3.65 s |
| Speaker | 320-word chunks | One relabel | 1/3 | 19.44 s |
| Speaker | 320-word chunks with overlap | One relabel | 2/3 | 40.31 s |

Both speaker chunk arms made the same opening attribution error as on the short excerpt. They left lines 60 and 61 alone. All text arms preserved the original line IDs, order, and timestamps. All speaker arms preserved the exact words. The replay text has no scored discourse gold, so the experiment reports accepted changes and validation outcomes for these arms.

Qwen 0.5B failed the quality bar for both jobs. The forced-seam control establishes that the harness detects a missed cross-chunk repair. The model results leave chunk size and overlap undecided. The longest measured delay came from diarization draining at Stop, before any of the measured text calls.

## 3. Replay the real pipeline

1. Replay `scripts/multispeaker.wav` at recording cadence into the same mic PCM input used by capture-time Whisper and live Nemotron-3. Drain both workers at Stop and run production transcript assembly and speaker stamping. Save raw Whisper lines, the diarization ranges, and the stamped lines alongside the run timings. Check line order and timestamps, the final tail, speaker changes, and the saved Note against the assembled output.
2. Feed those exact stamped lines to the whole-transcript and chunked text arms. Compare discourse repair and speaker repair independently, then exercise both jobs through the complete assembly path. Use the raw indexed lines for speaker repair so deletions in the readable view cannot change label ownership. Compare each final output with the same reviewed reference.
3. Measure the scheduling change separately. Compare chunks processed after Stop with the same chunks released when their text and required context become available in real time. Use ASR text alone to choose cuts for both scheduling arms because final speaker stamps arrive after Stop. Keep speaker repair after diarization flush and stamping. If testing full-WAV Whisper as a control, reuse the same live diarization ranges and score the changed ASR text separately. Upload’s offline Nemotron profile changes a second variable.
4. Exercise fail-open with a missing diarizer, failed live ASR that triggers full-WAV fallback, and an invalid or delayed text response. Verify that the Note still saves with the expected fallback and that partial live repairs are discarded if their source lines are superseded. Add a mic-plus-system-audio check for `In`/`Out` channel labels.

### Verified pipeline tests

59 Rust unit tests passed across transcript assembly, streaming transcription, speaker alignment, and diarization. The ignored real-model unit smoke test remained skipped. The real-model benchmark above used the meeting WAV to exercise the capture workers and assembly directly.

The text model ran after transcript assembly in this benchmark. A timing comparison that schedules text repair during capture still needs a model/prompt that reliably clears the repair and content gates. The benchmark did not exercise the desktop Note-save path or measure release-build memory. Capture-time ASR jobs and the CLI retrieval index have separate chunking rules under ADR-0016 and ADR-0015.

## One decision per repeated phrase

Run `python3 -B scripts/eval_local_decisions.py /tmp/scribefloat-local-decisions.json` with the same local Qwen 0.5B. The detector proposed 12 adjacent repeats of one to four words. Qwen saw up to six words on each side and chose KEEP or DELETE. Code applied the decision to the first copy, then stripped spoken fillers. A deterministic control also checked punctuation and protected real Yes/No/Okay answers.

| Method | Repairs | Content checks |
| --- | ---: | ---: |
| Delete every candidate, then strip fillers | (re-score after filler gold update) | (re-score) |
| Qwen decision | 6/22 | 60/61 |
| Deterministic rule | 7/22 | 61/61 |
| Rule plus Qwen approval | 6/22 | 61/61 |

Qwen wanted to shorten the emphatic “for sure, for sure” and kept the stutter “it’ll be it’ll be.” The rule handled both on this fixture. Historical numbers above were measured under an older “keep fillers” gold; re-run against the current filler-deleting gold before citing them. The detector only considers adjacent repeats within a turn. Earlier full-transcript and chunk rewrite prompts scored 0 repairs.

For speaker repair, Qwen saw one short target turn and up to two neighboring turns on each side, with a choice of KEEP or an existing neighboring label. It chose KEEP for every one of the 15 eligible turns on each control, preserving all clean labels and correcting 0/5 injected errors.

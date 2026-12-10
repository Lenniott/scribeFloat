---
title: Research — latency budget and prompt fit
labels: [wayfinder:research]
status: open
assignee:
blocked_by: []
parent: MAP.md
---

## Question

Does the draft system prompt (or an off-the-shelf cleanup FT prompt) produce
acceptable polish on the lesson-plan sample and the edge cases, and can chunked
inference stay off the Dictate critical path for long captures?

## Need

- Run the [lesson-plan sample](../research/sample-lesson-plan.md) through 1–2
  candidate models offline (CLI is fine).
- Measure: cold load, warm prefix, per-chunk latency for ~200–400 word chunks,
  and a short (~5 s) Dictate where no ASR overlap exists.
- Score faithfulness: word-count ≤ input; no answered commands; British
  spelling; list/paragraph behaviour; self-correction removal.
- Decide whether stock FT + short prompt is enough, or custom prompt +
  validator / later fine-tune is required.

## Acceptance

- Numbers and qualitative scores recorded under `research/`.
- Recommendation: stock FT vs custom prompt vs “park until fine-tune effort.”

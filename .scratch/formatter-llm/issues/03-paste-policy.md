---
title: Decide — Dictate paste policy for polish
labels: [wayfinder:grilling]
status: open
assignee:
blocked_by: ["01-model-runtime-shortlist.md", "02-latency-and-prompt-fit.md"]
parent: MAP.md
---

## Question

When polish cannot fully overlap (short Dictate, formatter still running at
Stop), what should the user get?

## Options

A. **Wait for polish** — simple mental model; adds latency on short clips.
B. **Paste deterministic cleanup first** — never slower than today; polish only
   when ready (clipboard replace is risky if user already pasted elsewhere).
C. **Toggle** — “Polish Dictate” off by default until measured; on = A or
   chunk-overlapped wait for long clips only.

## Acceptance

- Human-chosen option recorded on the map under Decisions so far.
- If building proceeds, ADR notes paste policy + “segments stay raw.”

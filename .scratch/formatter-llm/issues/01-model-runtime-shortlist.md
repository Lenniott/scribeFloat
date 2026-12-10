---
title: Research — model and runtime shortlist
labels: [wayfinder:research]
status: open
assignee:
blocked_by: []
parent: MAP.md
---

## Question

Which local runtime and which ≤~1 GB GGUF (or equivalent) should a prototype
use for Dictate polish on macOS (primary) and Windows?

## Need

- Runtime that embeds in the Tauri/Rust process or a tightly controlled helper
  (llama.cpp via a Rust binding is the obvious peer to whisper-rs; confirm crate
  maturity / Metal / Vulkan or CPU paths).
- Model: Apache-2.0 preferred; dictation-cleanup fine-tune preferred over raw
  instruct; injection resistance mandatory for paste. Must be evaluated on
  discourse repair (false starts / “And no” corrections), not um-stripping alone
  — see `research/sample-discourse-repair.md`.
- Load once, keep system-prompt KV warm across chunk calls.
- Fail-open path if load/inference fails.

## Acceptance

- Written shortlist of 2–3 models + one recommended runtime, with license,
  approximate size, and “why / why not.”
- Explicit note on GPU contention with Whisper Metal.

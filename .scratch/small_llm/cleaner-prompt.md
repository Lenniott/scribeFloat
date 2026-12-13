# Transcript cleaner prompt (module only)

Default prompt lives in `src/lib/prompts/transcriptCleaner.ts`.

## Intent (not built yet)

1. **Settings** — editable cleaner prompt, seeded from `DEFAULT_TRANSCRIPT_CLEANER_PROMPT`.
2. **Note transcript** — “Copy with prompt” uses `composeTranscriptCleanerPayload(transcript, prompt)` so the user can paste into an external LLM.
3. Later: same prompt string can feed a local small-LLM job; fail-open stays deterministic cleanup.

## Explicitly out of this change

- No Settings UI
- No Note “Copy with prompt” button
- No CLI / Ollama / invoke wiring

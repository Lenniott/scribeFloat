# ADR-0018: Notes are stored in SQLite in the app data folder

**Status:** Binding
**Wayfinder:** transcript-search-foundation

## Context

Notes lived in two places: an append-only `{save_folder}/history.jsonl` (one JSON line per write, tombstones for deletes, compacted at startup) and per-note sidecar files under `{save_folder}/.notes/{id}/` for the editor's title, written body and tags. Every write path had to know which of the two it touched, tags were written to a sidecar that the Notes list never read back, and adding search would have meant a third store kept in sync with both.

Fast search, tags and export (see `.scratch/transcript-search-foundation/PRD.md`) all want one queryable store. ADR-0007 pointed the other way (a readable folder per Note) but was never implemented beyond the interim `.notes/` sidecars.

The default save folder is `~/Documents/transcripts_scribefloat/`, which on many Macs is synced by iCloud. A SQLite file in a synced folder can be corrupted or duplicated as conflict copies.

## Decision

**Notes are stored in one SQLite database, `notes.sqlite`, in the OS app data folder** (the same folder as `config.json`). It is the only authoritative copy of a Note's fields: title, written body, segments, speakers and tags.

- One row per Note. The `HistoryRecord` JSON is the row's content; `kind` and `created_at` are generated columns derived from it for ordering and filtering, never written separately.
- Deletes remove the row. There are no tombstones and no compaction.
- Tags are a field on the Note, not a sidecar.
- The save folder keeps only files a person might open directly: kept audio, failure salvage and exports.
- **Search indexes live in the same database and copy no text.** A full-text index stores word positions and pointers (`note`, line index) back to the Note, per ADR-0015. It is written in the same transaction as the Note, so the two cannot disagree. Snippets and exports read the Note.
- **One change signal.** `HistoryService` publishes a `NoteChange` (created, updated, deleted) after every committed write. Anything that reacts to Note writes (today: the bridge to the `note://` window events) subscribes there; write sites do not notify anyone themselves.
- **Import is one-way, once per folder, and only by the app.** The first time the app uses a save folder, its `history.jsonl` and `.notes/` sidecars are imported on a background thread in batches, with progress and failures shown in Notes; a failed import is retried on request or next launch. The CLI never imports. Notes already in the database are skipped and the original files stay in place as a backup. The app never adds to `history.jsonl` again; the one exception is deleting a Note, which also removes its lines and sidecar folder from every imported folder so deleted text does not linger.

## Consequences

- **Easier:** one write path. Search, tags, filters and export become queries over one store, and a search index can be kept in step inside the same transaction as the write.
- **Easier:** notes no longer depend on which save folder is selected. Changing the save folder moves where audio and exports go; it does not hide existing notes.
- **Harder / accepted:** notes are no longer readable without the app. Export (one Note, the filtered view, or all Notes as a Markdown folder) is how a person gets their notes out.
- **Harder / accepted:** backing up the save folder alone no longer backs up notes. The app data folder must be included.
- **Amends ADR-0007:** per-note folders, if built, hold audio and attachments only, not the Note's text or metadata.
- **Privacy:** no change in what is stored or where it goes. Data stays local; `PRIVACY.md` lists the new location.

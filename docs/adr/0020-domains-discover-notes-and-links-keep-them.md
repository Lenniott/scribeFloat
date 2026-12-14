# ADR-0020 — Domains discover Notes and links keep them

**Status** Binding

A Domain is a named, saved search in the app's SQLite Note store. Its description is for people. Each semantic concept has its own stable ID, example text and passage filters. This revises the folder design in [ADR-0005](0005-knowledge-layer-stored-as-markdown-not-database.md) for Note discovery.

- Build previews changes to keywords, concepts, similarity, date range and speaker count. Save persists the definition. Exact keyword phrases use the full-text index. Semantic matches qualify when their cosine similarity meets the cutoff. Review returns all qualifying Notes, grouped by Note.
- Each concept can include or exclude passages by named speaker or capture method. Selecting a speaker and Dictate matches either. This covers unlabeled dictations. Passage filters apply to that concept.
- Link and Reject apply to the whole Note in one Domain. Both screens use the same decision. Editing a definition preserves decisions. Manual assignment can override a rejection. Automatic acceptance is deferred.
- Within a Domain, each concept shows qualifying passages from linked Notes with their attribution and timestamps where available. Concept overlap shows pairwise embedding similarity and how many distinct passages support both concepts.
- Manual Keep and links independently protect a Note. Removing the last link starts a fresh holding period if manual Keep is off. The default holding period is seven days. Existing libraries can review and bulk-keep Notes before enabling automatic expiry. Enabling starts a fresh holding period.
- Delete and automatic expiry move a Note to Trash. Restore brings back its decisions and restarts its holding period. After the configured Trash duration (default thirty days), maintenance permanently removes the Note, its decisions and derived search data. Maintenance runs in the desktop app.
- Successful transcription removes app-owned staging audio. Uploaded originals and explicit recording-only saves belong to the user.

The app and CLI share the Rust Domain module. SQLite stores definitions in `domains`, one decision per Domain and Note in `domain_decisions`, and independent Keep and Trash state in `note_lifecycle`. Passage evidence is computed from the selected database's source spans and vectors.

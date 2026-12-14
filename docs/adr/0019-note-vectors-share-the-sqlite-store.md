# ADR-0019: Note vectors share the SQLite store

**Status:** Partially implemented

**Wayfinder:** Note search

The desktop and CLI share speaker-aware chunking, the bundled BGE Small English v1.5 model and the SQLite vector index. The database selected by the caller scopes both Notes and vectors. A passage keeps its source offsets and transcript line range. Text and speaker labels resolve from the Note.

The store invalidates affected vectors when written text or transcript sources change. A background worker backfills active Notes and indexes subsequent changes. Publication checks the source revision in a transaction. CLI search uses the same path. Full-text search and manual Domain assignment are available during indexing.

## Relational source storage to test

The current write path serializes the entire Note on a title, tag, or transcript edit and replaces its full-text index entries. For this migration, revise the JSON row design in ADR-0018 so SQLite can write metadata independently and select transcript lines directly. Keep the existing Note shape at the Rust module interface where callers need the assembled record.

| Table | Stored data |
| --- | --- |
| `notes` | Stable Note ID, title, kind, creation time, and Note metadata |
| `note_sources` | Source ID, Note ID, kind, order, and revision. A written Source holds its body here. |
| `note_speakers` | Note-scoped speaker ID and display label |
| `transcript_lines` | Stable line ID, Source ID, order, start and end times, text, and optional speaker ID |
| `note_tags` | Note-to-tag assignments |
| `search_chunks` | Derived Source span, speaker ID, and embedding |

Each transcript line has one canonical text row. Index line order by Source and filterable chunks by speaker. Full-text hits and vector hits resolve to source rows. Keep speaker identity scoped to a Note unless a separate feature defines cross-Note identity. A speaker rename updates the display label on its speaker row. Changing a line's speaker can invalidate the affected chunks. Validate that the migration preserves transcript line order, timestamps, speaker labels, written bodies and tags on the database copy.

## Query shape to test

SQLite can select candidate chunks by speaker and Note before the search module scores their embeddings. After scoring, resolve text and timestamps for the returned hits by reading only the lines in their ranges. A display-name change reuses the embeddings. A correction that moves a speaker boundary requires rechunking the affected spans.

Return the matching span along with neighboring turns for context. Short replies can depend on an adjacent question. Test whether finding the question and following the neighboring speaker span improves retrieval of those replies. Keep attribution attached to the returned lines.

Start by measuring exact scoring of the filtered embeddings on the database copy. Compare with the existing chunker on speaker attribution and answer retrieval, including short replies and long turns. Record candidate counts and query latency before choosing a dedicated vector index.

Exercise the migration on a database copy. Verify that rebuilding and searching one copy leaves the live database untouched, that both entry points return the same search results, and that edits and deletes invalidate the correct vectors even when inference is in flight.

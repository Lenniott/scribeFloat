# ADR-0019: Note vectors share the SQLite store

**Status:** Aspirational  
**Wayfinder:** small_llm / Note metadata and vector search

The desktop app and CLI already share Note access and full-text search through `HistoryService`. The CLI's vector search still reads an index in the save folder, with copied transcript text, that is rebuilt by an explicit command. In particular, `--db` selects the Notes for `index build`, while `search` and `context` read vectors by save folder.

Store derived Note vectors in `notes.sqlite`, in rows tied to the Note and the source spans they represent. Resolve result text from the Note using those references. Desktop commands and CLI commands call the same core Note and search modules. The database selected by the caller scopes both Notes and their vectors. See [ADR-0015](0015-whisper-line-is-the-transcript-atom.md) and [ADR-0018](0018-notes-stored-in-sqlite-in-app-data.md).

- Bundle a local embedding model with the app. Use the same model for Note text, search queries, and tag descriptions. Record the model and chunking versions for derived vectors so they can be rebuilt when either changes. The existing BGE Small model is the candidate to verify for packaging.
- Form transcript chunks from adjacent lines by the same speaker. Target 300 content tokens and allow up to 400 to finish a line. Split an oversized line to respect the cap. Keep unknown speakers distinct from known speakers. Retrieve neighboring lines for display.
- Commit Note writes and mark changed source text for indexing in the shared write path. Compute vectors in the background after save. Publish them only if the indexed source version still matches. Invalidate stale results on a source edit and remove vector rows when a Note is deleted. Title and tag edits can update filters and displayed metadata without re-embedding source text.
- Backfill existing Notes from SQLite. Use the same indexing code for backfill, background updates, and CLI rebuilds. Keep full-text search available as vectors are populated.
- Move CLI `search` and `context` to the selected database before retiring reads and writes of the file-based index.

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

CREATE TABLE domains (
    id TEXT PRIMARY KEY NOT NULL,
    definition TEXT NOT NULL CHECK(json_valid(definition))
);
CREATE TABLE domain_decisions (
    domain_id TEXT NOT NULL REFERENCES domains(id) ON DELETE CASCADE,
    note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
    decision TEXT NOT NULL CHECK(decision IN ('linked','rejected')),
    decided_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY(domain_id, note_id)
);
CREATE INDEX decisions_by_note ON domain_decisions(note_id,decision);
CREATE TABLE note_lifecycle (
    note_id TEXT PRIMARY KEY REFERENCES notes(id) ON DELETE CASCADE,
    manual_keep INTEGER NOT NULL DEFAULT 0,
    unkept_since INTEGER NOT NULL DEFAULT (unixepoch()),
    trashed_at INTEGER
);
INSERT INTO note_lifecycle(note_id) SELECT id FROM notes;
CREATE TRIGGER new_note_lifecycle AFTER INSERT ON notes BEGIN
    INSERT INTO note_lifecycle(note_id) VALUES(new.id);
END;
CREATE TABLE retention_policy (
    id INTEGER PRIMARY KEY CHECK(id=1),
    holding_days INTEGER NOT NULL DEFAULT 7 CHECK(holding_days > 0),
    trash_days INTEGER NOT NULL DEFAULT 30 CHECK(trash_days > 0),
    enabled INTEGER NOT NULL DEFAULT 0
);
INSERT INTO retention_policy(id) VALUES(1);
CREATE TABLE indexed_notes (
    note_id TEXT PRIMARY KEY REFERENCES notes(id) ON DELETE CASCADE,
    version TEXT NOT NULL
);
CREATE TABLE search_chunks (
    note_id TEXT NOT NULL REFERENCES indexed_notes(note_id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL,
    passage TEXT NOT NULL,
    embedding BLOB NOT NULL,
    PRIMARY KEY(note_id,ordinal)
);
CREATE TRIGGER invalidate_note_vectors AFTER UPDATE OF record ON notes
WHEN json_extract(old.record,'$.segments','$.speaker_blocks','$.written_content') <>
     json_extract(new.record,'$.segments','$.speaker_blocks','$.written_content') BEGIN
    DELETE FROM indexed_notes WHERE note_id=new.id;
END;

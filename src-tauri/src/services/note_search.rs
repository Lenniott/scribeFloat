//! Full-text search over Notes (ADR-0018).
//!
//! `note_search` is a contentless FTS5 table: it stores word positions only, never text.
//! Each row's rowid points back into a Note: `(note key << PART_BITS) | part`, where a part
//! is the title+tags, one transcript line (ADR-0015 segment index) or one written paragraph.
//! [`note_parts`] is the only place that decides how a Note splits into parts; indexing and
//! snippets both read it, so they cannot drift apart.

use crate::types::HistoryRecord;
use anyhow::Result;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::HashMap;

const PART_BITS: u32 = 20;
const PART_MASK: i64 = (1 << PART_BITS) - 1;
const TITLE_PART: i64 = 0;
const LINE_BASE: i64 = 1;
const WRITTEN_BASE: i64 = 1 << (PART_BITS - 1);
const SNIPPET_MAX_CHARS: usize = 220;
const SNIPPET_LEAD_CHARS: usize = 60;
/// Part rows scanned per query; enough to rank a few hundred Notes.
const PART_SCAN_LIMIT: i64 = 2_000;

pub const CREATE_TABLE_SQL: &str = "CREATE VIRTUAL TABLE note_search USING fts5(
    title, tags, body,
    content = '',
    contentless_delete = 1,
    tokenize = 'unicode61 remove_diacritics 2',
    prefix = '2 3'
)";

/// Where a search hit landed inside its Note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "index", rename_all = "lowercase")]
pub enum PartRef {
    Title,
    /// Index into `HistoryRecord::segments`.
    Line(usize),
    /// Index of a blank-line-separated paragraph in `written_content`.
    Written(usize),
}

impl PartRef {
    fn code(self) -> i64 {
        match self {
            PartRef::Title => TITLE_PART,
            PartRef::Line(i) => LINE_BASE + i as i64,
            PartRef::Written(i) => WRITTEN_BASE + i as i64,
        }
    }

    fn from_code(code: i64) -> Self {
        if code == TITLE_PART {
            PartRef::Title
        } else if code >= WRITTEN_BASE {
            PartRef::Written((code - WRITTEN_BASE) as usize)
        } else {
            PartRef::Line((code - LINE_BASE) as usize)
        }
    }
}

struct NotePart {
    part: PartRef,
    title: String,
    tags: String,
    body: String,
}

fn written_paragraphs(content: &str) -> impl Iterator<Item = (usize, String)> + '_ {
    content
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .enumerate()
        .map(|(i, p)| (i, p.to_string()))
}

fn note_parts(record: &HistoryRecord) -> Vec<NotePart> {
    let mut parts = vec![NotePart {
        part: PartRef::Title,
        title: record.title.clone(),
        tags: record.tags.join(" "),
        body: String::new(),
    }];
    let body = |part, text: String| NotePart {
        part,
        title: String::new(),
        tags: String::new(),
        body: text,
    };
    if let Some(content) = record.written_content.as_deref() {
        parts.extend(
            written_paragraphs(content)
                .take_while(|(i, _)| (*i as i64) < WRITTEN_BASE)
                .map(|(i, p)| body(PartRef::Written(i), p)),
        );
    }
    parts.extend(
        record
            .segments
            .iter()
            .enumerate()
            .take_while(|(i, _)| LINE_BASE + (*i as i64) < WRITTEN_BASE)
            .filter(|(_, s)| !s.text.trim().is_empty())
            .map(|(i, s)| body(PartRef::Line(i), s.text.trim().to_string())),
    );
    parts
}

fn part_text(record: &HistoryRecord, part: PartRef) -> Option<String> {
    match part {
        PartRef::Title => Some(record.title.clone()),
        PartRef::Line(i) => record.segments.get(i).map(|s| s.text.trim().to_string()),
        PartRef::Written(i) => record
            .written_content
            .as_deref()
            .and_then(|c| written_paragraphs(c).nth(i).map(|(_, p)| p)),
    }
}

fn row_range(note_key: i64) -> (i64, i64) {
    let base = note_key << PART_BITS;
    (base, base + PART_MASK)
}

pub fn unindex_note(conn: &Connection, note_key: i64) -> Result<()> {
    let (lo, hi) = row_range(note_key);
    conn.execute(
        "DELETE FROM note_search WHERE rowid BETWEEN ?1 AND ?2",
        params![lo, hi],
    )?;
    Ok(())
}

/// Replace a Note's index rows. Call inside the transaction that writes the Note.
pub fn reindex_note(conn: &Connection, note_key: i64, record: &HistoryRecord) -> Result<()> {
    unindex_note(conn, note_key)?;
    let mut insert = conn.prepare_cached(
        "INSERT INTO note_search (rowid, title, tags, body) VALUES (?1, ?2, ?3, ?4)",
    )?;
    let (base, _) = row_range(note_key);
    for part in note_parts(record) {
        insert.execute(params![
            base | part.part.code(),
            part.title,
            part.tags,
            part.body
        ])?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Term {
    words: Vec<String>,
    prefix: bool,
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Split user input into terms: `"quoted phrases"` stay together, bare words stand alone,
/// and a trailing bare word is a prefix (the user is still typing it).
fn parse_query(input: &str) -> Vec<Term> {
    let mut terms = Vec::new();
    let mut rest = input;
    while let Some(start) = rest.find(|c: char| !c.is_whitespace()) {
        rest = &rest[start..];
        let (raw, quoted, next) = if let Some(after) = rest.strip_prefix('"') {
            let end = after.find('"').unwrap_or(after.len());
            (&after[..end], true, after.get(end + 1..).unwrap_or(""))
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            (&rest[..end], false, &rest[end..])
        };
        let words = words(raw);
        if !words.is_empty() {
            terms.push(Term {
                words,
                prefix: !quoted && next.is_empty(),
            });
        }
        rest = next;
    }
    terms
}

fn fts_expression(terms: &[Term]) -> String {
    terms
        .iter()
        .map(|t| {
            let phrase = format!("\"{}\"", t.words.join(" "));
            if t.prefix {
                phrase + "*"
            } else {
                phrase
            }
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SnippetPiece {
    pub text: String,
    pub hit: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct NoteSearchHit {
    pub id: String,
    /// bm25 rank of the best part; lower is better.
    pub rank: f64,
    pub part: PartRef,
    pub snippet: Vec<SnippetPiece>,
}

fn is_hit(word: &str, terms: &[Term]) -> bool {
    let word = word.to_lowercase();
    terms.iter().any(|t| {
        t.words.iter().enumerate().any(|(i, w)| {
            let last = i + 1 == t.words.len();
            word == *w || (t.prefix && last && word.starts_with(w.as_str()))
        })
    })
}

/// A window of `text` around the first matching word, split into highlighted pieces.
fn snippet(text: &str, terms: &[Term]) -> Vec<SnippetPiece> {
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut tokens: Vec<(usize, &str, bool)> = Vec::new();
    let mut start = None;
    for (i, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        match (start, c.is_alphanumeric()) {
            (None, true) => start = Some(i),
            (Some(s), false) => {
                let word = &text[s..i];
                tokens.push((s, word, is_hit(word, terms)));
                start = None;
            }
            _ => {}
        }
    }
    let first_hit = tokens.iter().find(|(_, _, hit)| *hit).map(|(i, _, _)| *i);
    let mut from = first_hit
        .map(|i| {
            text[..i]
                .char_indices()
                .rev()
                .nth(SNIPPET_LEAD_CHARS)
                .map_or(0, |(j, _)| j)
        })
        .unwrap_or(0);
    if from > 0 {
        from = text[from..].find(' ').map_or(from, |s| from + s + 1);
    }
    let to = text[from..]
        .char_indices()
        .nth(SNIPPET_MAX_CHARS)
        .map_or(text.len(), |(j, _)| from + j);

    let mut pieces: Vec<SnippetPiece> = Vec::new();
    let mut push = |s: &str, hit: bool| {
        if s.is_empty() {
            return;
        }
        match pieces.last_mut() {
            Some(last) if last.hit == hit => last.text.push_str(s),
            _ => pieces.push(SnippetPiece {
                text: s.to_string(),
                hit,
            }),
        }
    };
    if from > 0 {
        push("…", false);
    }
    let mut cursor = from;
    for (i, word, hit) in tokens {
        if !hit || i < from || i + word.len() > to {
            continue;
        }
        push(&text[cursor..i], false);
        push(word, true);
        cursor = i + word.len();
    }
    push(&text[cursor..to], false);
    if to < text.len() {
        push("…", false);
    }
    pieces
}

/// Notes matching `query`, best first. `records` resolves note ids to their current content
/// for snippets.
pub fn search(
    conn: &Connection,
    records: &HashMap<String, HistoryRecord>,
    query: &str,
    limit: usize,
) -> Result<Vec<NoteSearchHit>> {
    let terms = parse_query(query);
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare_cached(
        "SELECT n.id, s.rowid, s.rank FROM (
             SELECT rowid, bm25(note_search, 10.0, 5.0, 1.0) AS rank
             FROM note_search WHERE note_search MATCH ?1
             ORDER BY rank LIMIT ?2
         ) AS s
         JOIN notes AS n ON n.key = s.rowid >> ?3
         ORDER BY s.rank",
    )?;
    let rows = stmt.query_map(
        params![fts_expression(&terms), PART_SCAN_LIMIT, PART_BITS],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, f64>(2)?,
            ))
        },
    )?;
    let mut hits: Vec<NoteSearchHit> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for row in rows {
        let (id, rowid, rank) = row?;
        if !seen.insert(id.clone()) {
            continue;
        }
        let Some(record) = records.get(&id) else {
            continue;
        };
        let part = PartRef::from_code(rowid & PART_MASK);
        let text = part_text(record, part).unwrap_or_default();
        hits.push(NoteSearchHit {
            snippet: snippet(&text, &terms),
            id,
            rank,
            part,
        });
        if hits.len() >= limit {
            break;
        }
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Segment;

    fn term(words: &[&str], prefix: bool) -> Term {
        Term {
            words: words.iter().map(|w| w.to_string()).collect(),
            prefix,
        }
    }

    #[test]
    fn parse_query_handles_phrases_prefix_and_punctuation() {
        assert_eq!(parse_query("   "), vec![]);
        assert_eq!(parse_query("onboa"), vec![term(&["onboa"], true)]);
        assert_eq!(
            parse_query("onboarding "),
            vec![term(&["onboarding"], false)]
        );
        assert_eq!(
            parse_query("\"Exact Phrase\" rollout"),
            vec![term(&["exact", "phrase"], false), term(&["rollout"], true)]
        );
        assert_eq!(
            parse_query("don't -- ok"),
            vec![term(&["don", "t"], false), term(&["ok"], true)]
        );
        assert_eq!(
            parse_query("\"unterminated"),
            vec![term(&["unterminated"], false)]
        );
    }

    #[test]
    fn fts_expression_quotes_every_term() {
        let terms = parse_query("say \"hello world\" fo");
        assert_eq!(
            fts_expression(&terms),
            "\"say\" AND \"hello world\" AND \"fo\"*"
        );
    }

    #[test]
    fn part_codes_roundtrip() {
        for part in [
            PartRef::Title,
            PartRef::Line(0),
            PartRef::Line(41),
            PartRef::Written(3),
        ] {
            assert_eq!(PartRef::from_code(part.code()), part);
        }
    }

    #[test]
    fn note_parts_cover_title_written_and_lines() {
        let mut rec = HistoryRecord::from_written("Plan".into());
        rec.tags = vec!["work".into()];
        rec.written_content = Some("First para.\n\n\n\nSecond para.".into());
        rec.segments = vec![Segment::new(0, 1, "  "), Segment::new(1, 2, "spoken line")];
        let parts: Vec<PartRef> = note_parts(&rec).iter().map(|p| p.part).collect();
        assert_eq!(
            parts,
            vec![
                PartRef::Title,
                PartRef::Written(0),
                PartRef::Written(1),
                PartRef::Line(1)
            ]
        );
        assert_eq!(
            part_text(&rec, PartRef::Written(1)).as_deref(),
            Some("Second para.")
        );
        assert_eq!(
            part_text(&rec, PartRef::Line(1)).as_deref(),
            Some("spoken line")
        );
    }

    #[test]
    fn snippet_highlights_whole_words_and_prefixes() {
        let terms = parse_query("onboa");
        let pieces = snippet("We discussed Onboarding and boarding.", &terms);
        let hits: Vec<&str> = pieces
            .iter()
            .filter(|p| p.hit)
            .map(|p| p.text.as_str())
            .collect();
        assert_eq!(hits, vec!["Onboarding"]);
        let joined: String = pieces.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(joined, "We discussed Onboarding and boarding.");
    }

    #[test]
    fn snippet_windows_long_text_around_the_match() {
        let long = format!("{} needle {}", "word ".repeat(100), "tail ".repeat(100));
        let pieces = snippet(&long, &parse_query("needle "));
        let joined: String = pieces.iter().map(|p| p.text.as_str()).collect();
        assert!(joined.starts_with('…'));
        assert!(joined.ends_with('…'));
        assert!(joined.contains("needle"));
        assert!(joined.chars().count() <= SNIPPET_MAX_CHARS + 2);
    }
}

/// All Notes containing this keyword or phrase. FTS rows resolve to indexed Note keys.
pub(crate) fn matching_note_ids(conn: &Connection, keyword: &str) -> Result<Vec<String>> {
    let words = words(keyword);
    if words.is_empty() {
        return Ok(vec![]);
    }
    let mut stmt=conn.prepare("SELECT DISTINCT n.id FROM note_search f JOIN notes n ON n.key=(f.rowid >> ?2)
        JOIN note_lifecycle l ON l.note_id=n.id WHERE note_search MATCH ?1 AND l.trashed_at IS NULL")?;
    let rows = stmt.query_map(
        params![format!("\"{}\"", words.join(" ")), PART_BITS],
        |r| r.get(0),
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

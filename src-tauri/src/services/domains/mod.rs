//! A Domain owns a saved search. A decision belongs to a (Domain, Note)
//! pair. Passage matches are computed evidence and never create decisions.
mod review;
use super::history::HistoryService;
use crate::types::HistoryKind;
use anyhow::{ensure, Result};
pub use review::Review;
mod workspace;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
pub use workspace::DomainWorkspace;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Domain {
    pub id: String,
    pub name: String,
    pub description: String,
    pub keywords: Vec<String>,
    pub concepts: Vec<Concept>,
    pub threshold: f32,
    pub from_date: Option<chrono::NaiveDate>,
    pub to_date: Option<chrono::NaiveDate>,
    pub min_speakers: Option<usize>,
    pub max_speakers: Option<usize>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Concept {
    pub id: String,
    pub text: String,
    pub scope: Scope,
    pub speakers: Vec<String>,
    pub captures: Vec<HistoryKind>,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    All,
    Include,
    Exclude,
}

impl Concept {
    fn accepts(&self, speaker: Option<&str>, capture: HistoryKind) -> bool {
        let selected = self.captures.contains(&capture)
            || speaker.is_some_and(|s| {
                self.speakers
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(s))
            });
        match self.scope {
            Scope::All => true,
            Scope::Include => selected,
            Scope::Exclude => !selected,
        }
    }
}
impl Domain {
    fn validate(&self) -> Result<()> {
        ensure!(!self.id.trim().is_empty(), "Missing domain ID");
        ensure!(
            (0.0..=1.0).contains(&self.threshold),
            "Similarity must be between 0 and 1"
        );
        ensure!(
            !matches!((self.from_date,self.to_date),(Some(a),Some(b)) if a>b),
            "End date precedes start date"
        );
        ensure!(
            !matches!((self.min_speakers,self.max_speakers),(Some(a),Some(b)) if a>b),
            "Check speaker count range"
        );
        let mut ids = HashSet::new();
        for c in &self.concepts {
            ensure!(
                !c.id.is_empty() && ids.insert(&c.id),
                "Concept IDs must be unique"
            );
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Linked,
    Rejected,
}
impl Decision {
    fn as_str(self) -> &'static str {
        match self {
            Self::Linked => "linked",
            Self::Rejected => "rejected",
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Membership {
    pub domain_id: String,
    pub note_id: String,
    pub decision: Decision,
}

#[derive(Serialize)]
pub struct Catalog {
    pub domains: Vec<Domain>,
    pub decisions: Vec<Membership>,
}

pub fn catalog(history: &HistoryService) -> Result<Catalog> {
    history.read_store(|conn| {
        let mut stmt = conn.prepare("SELECT definition FROM domains ORDER BY json_extract(definition,'$.name') COLLATE NOCASE,id")?;
        let mut rows = stmt.query([])?;
        let mut domains = Vec::new();
        while let Some(row) = rows.next()? {
            domains.push(serde_json::from_str(&row.get::<_, String>(0)?)?);
        }
        let mut stmt = conn.prepare("SELECT domain_id,d.note_id,decision FROM domain_decisions d JOIN note_lifecycle l USING(note_id) WHERE l.trashed_at IS NULL")?;
        let decisions = stmt
            .query_map([], |row| {
                Ok(Membership {
                    domain_id: row.get(0)?,
                    note_id: row.get(1)?,
                    decision: if row.get::<_, String>(2)? == "linked" { Decision::Linked } else { Decision::Rejected },
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Catalog { domains, decisions })
    })
}

pub fn save(history: &HistoryService, domain: &Domain) -> Result<()> {
    domain.validate()?;
    ensure!(!domain.name.trim().is_empty(), "Name this domain");
    ensure!(
        domain.concepts.iter().all(|c| !c.text.trim().is_empty()),
        "Enter text for each concept"
    );
    history.read_store(|conn| {
        conn.execute("INSERT INTO domains(id,definition) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET definition=excluded.definition", params![domain.id, serde_json::to_string(domain)?])?;
        Ok(())
    })
}

pub fn decide(
    history: &HistoryService,
    domain_id: &str,
    note_id: &str,
    decision: Option<Decision>,
) -> Result<()> {
    history.read_store(|conn| {
        let tx = conn.unchecked_transaction()?;
        ensure!(tx.query_row("SELECT EXISTS(SELECT 1 FROM note_lifecycle WHERE note_id=?1 AND trashed_at IS NULL)", [note_id], |r| r.get::<_, bool>(0))?, "Note is unavailable");
        let linked_before = has_links(&tx, note_id)?;
        if let Some(value) = decision {
            tx.execute(
                "INSERT INTO domain_decisions(domain_id,note_id,decision) VALUES(?1,?2,?3)
              ON CONFLICT(domain_id,note_id) DO UPDATE SET decision=excluded.decision,decided_at=unixepoch()",
                params![domain_id, note_id, value.as_str()],
            )?;
        } else {
            tx.execute("DELETE FROM domain_decisions WHERE domain_id=?1 AND note_id=?2", params![domain_id, note_id])?;
        }
        if linked_before && !has_links(&tx, note_id)? {
            tx.execute("UPDATE note_lifecycle SET unkept_since=unixepoch() WHERE note_id=?1 AND manual_keep=0", [note_id])?;
        }
        tx.commit()?;
        Ok(())
    })
}
pub(crate) fn has_links(conn: &rusqlite::Connection, note_id: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM domain_decisions WHERE note_id=?1 AND decision='linked')",
        [note_id],
        |r| r.get(0),
    )?)
}
#[cfg(test)]
mod tests;

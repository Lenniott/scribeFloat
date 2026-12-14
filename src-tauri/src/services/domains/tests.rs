use super::review::review;
use super::*;
use crate::services::context_search::EmbeddingProvider;
use crate::services::history::retention::Policy;
use crate::types::{HistoryRecord, Segment};

struct SameVector;
impl EmbeddingProvider for SameVector {
    fn model_id(&self) -> &'static str {
        "fixture"
    }
    fn token_offsets(&self, text: &str) -> Result<Vec<(usize, usize)>> {
        Ok(text.match_indices(' ').map(|(i, _)| (i, i + 1)).collect())
    }
    fn embed_documents(&mut self, docs: &[String]) -> Result<Vec<Vec<f32>>> {
        Ok(vec![vec![1.0]; docs.len()])
    }
    fn embed_query(&mut self, _: &str) -> Result<Vec<f32>> {
        Ok(vec![1.0])
    }
}
fn domain() -> Domain {
    serde_json::from_value(serde_json::json!({
        "id":"ux","name":"Product UX","description":"Human description","threshold":0.9,"keywords":["settings"],
        "concepts":[{"id":"users","text":"Finding settings","scope":"exclude","speakers":["Ben"],"captures":["dictate"]},
        {"id":"all","text":"Finding controls","scope":"all","speakers":[],"captures":[]},
        {"id":"mine","text":"My feedback","scope":"include","speakers":["Ben"],"captures":["dictate"]}]
    }))
    .unwrap()
}

#[test]
fn review_scopes_passages_and_persists_whole_note_decisions() {
    let folder = tempfile::tempdir().unwrap();
    let db = folder.path().join("notes.sqlite");
    let store = HistoryService::with_database(&db);
    let mut note = HistoryRecord::from_written("Interview".to_owned());
    note.segments = vec![
        Segment::new(0, 1000, "Where did you look?"),
        Segment::new(1000, 2000, "Settings were hidden"),
    ];
    note.segments[0].speaker = Some("Ben".into());
    note.segments[1].speaker = Some("Pat".into());
    let id = store.append("", note).unwrap();
    let dictation = store
        .append(
            "",
            HistoryRecord::from_dictate(
                &[Segment::new(0, 900, "Settings again")],
                "Settings again",
                "tiny".into(),
            ),
        )
        .unwrap();
    let mut domain = domain();
    save(&store, &domain).unwrap();
    let results = |store: &HistoryService, domain: &Domain| {
        serde_json::to_value(review(store, domain, Some(&mut SameVector)).unwrap()).unwrap()
    };
    assert_eq!(
        results(&store, &domain)["suggestions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    for n in [&dictation, &id] {
        decide(&store, "ux", n, Some(Decision::Linked)).unwrap();
    }
    drop(store);
    let store = HistoryService::with_database(&db);
    let view = results(&store, &domain);
    let evidence = view["evidence"].as_array().unwrap();
    assert_eq!(
        evidence
            .iter()
            .filter(|e| e["conceptId"] == "users")
            .count(),
        1
    );
    assert!(evidence.iter().any(|e| e["conceptId"] == "users"
        && e["speaker"] == "Pat"
        && e["text"] == "Settings were hidden"));
    assert_eq!(
        evidence.iter().filter(|e| e["conceptId"] == "mine").count(),
        2
    );
    assert_eq!(view["overlap"][0]["shared"], 1);
    decide(&store, "ux", &id, Some(Decision::Rejected)).unwrap();
    domain.threshold = 0.0;
    save(&store, &domain).unwrap();
    let view = results(&store, &domain);
    assert!(view["suggestions"].as_array().unwrap().is_empty());
    assert!(view["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .all(|e| e["noteId"] == dictation));
    decide(&store, "ux", &id, None).unwrap();
    assert_eq!(results(&store, &domain)["suggestions"][0]["noteId"], id);
}

#[test]
fn manual_keep_last_link_trash_and_restore_obey_independent_lifetimes() {
    let folder = tempfile::tempdir().unwrap();
    let store = HistoryService::with_database(folder.path().join("notes.sqlite"));
    let id = store
        .append("", HistoryRecord::from_written("Settings feedback".into()))
        .unwrap();
    store
        .configure_retention(Policy {
            enabled: true,
            holding_days: 7,
            trash_days: 30,
        })
        .unwrap();
    let mut d = domain();
    for name in ["one", "two"] {
        d.id = name.into();
        save(&store, &d).unwrap();
        decide(&store, name, &id, Some(Decision::Linked)).unwrap();
    }
    let age = || {
        store
            .read_store(|c| {
                c.execute("UPDATE note_lifecycle SET unkept_since=0", [])?;
                Ok(())
            })
            .unwrap()
    };
    age();
    decide(&store, "one", &id, None).unwrap();
    store.sweep_to_trash().unwrap();
    assert!(store.get("", &id).unwrap().is_some());
    decide(&store, "two", &id, None).unwrap();
    assert!(store.library().unwrap().notes[0].unkept_since > 0);
    store
        .set_manual_keep(std::slice::from_ref(&id), true)
        .unwrap();
    decide(&store, "one", &id, Some(Decision::Linked)).unwrap();
    decide(&store, "one", &id, None).unwrap();
    age();
    store.sweep_to_trash().unwrap();
    assert!(store.get("", &id).unwrap().is_some());
    store
        .set_manual_keep(std::slice::from_ref(&id), false)
        .unwrap();
    age();
    store.sweep_to_trash().unwrap();
    assert!(store.search("", "settings", 10).unwrap().is_empty());
    store.restore(&id).unwrap();
    assert_eq!(store.search("", "settings", 10).unwrap().len(), 1);
    decide(&store, "two", &id, Some(Decision::Linked)).unwrap();
    store.trash(&id).unwrap();
    assert!(catalog(&store).unwrap().decisions.is_empty());
    store.restore(&id).unwrap();
    assert_eq!(catalog(&store).unwrap().decisions.len(), 1);
    store.trash(&id).unwrap();
    assert!(store.purge_expired("", &id).unwrap().is_none());
    store
        .read_store(|c| {
            c.execute("UPDATE note_lifecycle SET trashed_at=0", [])?;
            Ok(())
        })
        .unwrap();
    assert!(store.purge_expired("", &id).unwrap().is_some());
    assert!(store.library().unwrap().notes.is_empty());
}

#[test]
fn edited_source_cannot_publish_its_old_embedding() {
    struct EditDuringInference<'a>(&'a HistoryService, String);
    impl EmbeddingProvider for EditDuringInference<'_> {
        fn model_id(&self) -> &'static str {
            SameVector.model_id()
        }
        fn token_offsets(&self, text: &str) -> Result<Vec<(usize, usize)>> {
            SameVector.token_offsets(text)
        }
        fn embed_query(&mut self, text: &str) -> Result<Vec<f32>> {
            SameVector.embed_query(text)
        }
        fn embed_documents(&mut self, docs: &[String]) -> Result<Vec<Vec<f32>>> {
            self.0
                .update_written_content("", &self.1, "The revised passage.")?;
            SameVector.embed_documents(docs)
        }
    }

    let folder = tempfile::tempdir().unwrap();
    let store = HistoryService::with_database(folder.path().join("notes.sqlite"));
    let mut note = HistoryRecord::from_written("Draft".to_owned());
    note.written_content = Some("The original passage.".to_owned());
    let id = store.append("", note).unwrap();
    let mut writer = EditDuringInference(&store, id.clone());
    crate::services::vector_index::refresh(&store, &mut writer).unwrap();
    assert!(crate::services::vector_index::passages(&store, &SameVector)
        .unwrap()
        .is_empty());
    crate::services::vector_index::refresh(&store, &mut SameVector).unwrap();
    store.update_title("", &id, "Final").unwrap();
    let passages = crate::services::vector_index::passages(&store, &SameVector).unwrap();
    assert_eq!(passages.len(), 1);
    assert_eq!(passages[0].0.text, "The revised passage.");
    assert_eq!(passages[0].0.note_title, "Final");
}

#[test]
fn review_rebuilds_legacy_passage_rows() {
    let folder = tempfile::tempdir().unwrap();
    let store = HistoryService::with_database(folder.path().join("notes.sqlite"));
    let mut note = HistoryRecord::from_written("Settings".into());
    note.written_content = Some("The settings are hard to find.".into());
    let id = store.append("", note).unwrap();
    let definition = domain();
    save(&store, &definition).unwrap();
    decide(&store, &definition.id, &id, Some(Decision::Linked)).unwrap();

    store.read_store(|conn| {
        conn.execute(
            "INSERT INTO indexed_notes(note_id, version) VALUES (?1, 'speaker-chunks-v1/fixture')",
            [&id],
        )?;
        conn.execute(
            "INSERT INTO search_chunks(note_id, ordinal, passage, embedding) VALUES (?1, 0, ?2, ?3)",
            rusqlite::params![id, r#"{"text":"The settings are hard to find."}"#, 1.0_f32.to_le_bytes()],
        )?;
        Ok(())
    }).unwrap();

    let result = review(&store, &definition, Some(&mut SameVector)).unwrap();
    assert!(!result.evidence.is_empty());
    assert_eq!(catalog(&store).unwrap().decisions.len(), 1);
}

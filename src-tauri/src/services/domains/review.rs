use super::{Decision, Domain};
use crate::services::{
    context_search::{cosine_similarity, EmbeddingProvider},
    history::HistoryService,
    note_search, vector_index,
};
use anyhow::Result;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Serialize, Default)]
pub struct Review {
    pub suggestions: Vec<Suggestion>,
    pub evidence: Vec<Evidence>,
    pub overlap: Vec<Overlap>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    note_id: String,
    score: Option<f32>,
    keywords: Vec<String>,
    passage: Option<Evidence>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    concept_id: String,
    chunk_id: String,
    note_id: String,
    text: String,
    before: Option<String>,
    after: Option<String>,
    speaker: Option<String>,
    start_ms: Option<i64>,
    score: f32,
}
#[derive(Serialize)]
pub struct Overlap {
    left: String,
    right: String,
    similarity: f32,
    shared: usize,
}

/// Preview an unsaved definition without changing the saved Domain or its decisions.
/// Keywords independently qualify Notes. The slider applies to cosine similarity.
pub fn review(
    history: &HistoryService,
    domain: &Domain,
    mut provider: Option<&mut dyn EmbeddingProvider>,
) -> Result<Review> {
    domain.validate()?;
    let catalog = super::catalog(history)?;
    let decisions: HashMap<_, _> = catalog
        .decisions
        .into_iter()
        .filter(|d| d.domain_id == domain.id)
        .map(|d| (d.note_id, d.decision))
        .collect();
    let mut suggestions: HashMap<String, Suggestion> = HashMap::new();
    let notes = history.list("")?;
    let eligible: HashSet<_> = notes
        .iter()
        .filter(|n| {
            let day = n
                .created_at
                .get(..10)
                .and_then(|s| s.parse::<chrono::NaiveDate>().ok());
            let speakers: HashSet<_> = n
                .segments
                .iter()
                .filter_map(|s| s.speaker.as_deref())
                .chain(n.speaker_blocks.iter().map(|b| b.label.as_str()))
                .collect();
            domain.from_date.is_none_or(|d| day.is_some_and(|x| x >= d))
                && domain.to_date.is_none_or(|d| day.is_some_and(|x| x <= d))
                && domain.min_speakers.is_none_or(|v| speakers.len() >= v)
                && domain.max_speakers.is_none_or(|v| speakers.len() <= v)
        })
        .map(|n| n.id.as_str())
        .collect();
    for keyword in domain
        .keywords
        .iter()
        .map(|k| k.trim())
        .filter(|k| !k.is_empty())
    {
        for id in history.read_store(|conn| note_search::matching_note_ids(conn, keyword))? {
            if !eligible.contains(id.as_str()) || decisions.contains_key(&id) {
                continue;
            }
            suggestions
                .entry(id.clone())
                .or_insert_with(|| Suggestion {
                    note_id: id,
                    score: None,
                    keywords: Vec::new(),
                    passage: None,
                })
                .keywords
                .push(keyword.to_owned());
        }
    }
    let mut result = Review::default();
    let concepts: Vec<_> = domain
        .concepts
        .iter()
        .filter(|c| !c.text.trim().is_empty())
        .collect();
    if !concepts.is_empty() {
        let model = provider
            .take()
            .ok_or_else(|| anyhow::anyhow!("Search model is unavailable"))?;
        vector_index::refresh(history, model)?;
        let queries = concepts
            .iter()
            .map(|c| model.embed_query(c.text.trim()))
            .collect::<Result<Vec<_>>>()?;
        let mut evidence_ids = vec![HashSet::new(); concepts.len()];
        for (chunk, vector) in vector_index::passages(history, model)? {
            let decision = decisions.get(&chunk.note_id);
            if decision == Some(&Decision::Rejected)
                || (decision.is_none() && !eligible.contains(chunk.note_id.as_str()))
            {
                continue;
            }
            for (i, c) in concepts.iter().enumerate() {
                if !c.accepts(chunk.speaker.as_deref(), chunk.capture()) {
                    continue;
                }
                let score = cosine_similarity(&queries[i], &vector);
                if score < domain.threshold {
                    continue;
                }
                let evidence = Evidence {
                    concept_id: c.id.clone(),
                    chunk_id: chunk.id.clone(),
                    note_id: chunk.note_id.clone(),
                    speaker: chunk.speaker.clone(),
                    start_ms: chunk.start_ms,
                    text: chunk.text.clone(),
                    before: chunk.before.clone(),
                    after: chunk.after.clone(),
                    score,
                };
                if decision == Some(&Decision::Linked) {
                    evidence_ids[i].insert(chunk.id.clone());
                    result.evidence.push(evidence);
                } else {
                    let entry =
                        suggestions
                            .entry(chunk.note_id.clone())
                            .or_insert_with(|| Suggestion {
                                note_id: chunk.note_id.clone(),
                                score: None,
                                keywords: Vec::new(),
                                passage: None,
                            });
                    if entry.score.is_none_or(|s| score > s) {
                        entry.score = Some(score);
                        entry.passage = Some(evidence);
                    }
                }
            }
        }
        for (i, left) in concepts.iter().enumerate() {
            for (j, right) in concepts.iter().enumerate().skip(i + 1) {
                result.overlap.push(Overlap {
                    left: left.id.clone(),
                    right: right.id.clone(),
                    similarity: cosine_similarity(&queries[i], &queries[j]),
                    shared: evidence_ids[i].intersection(&evidence_ids[j]).count(),
                });
            }
        }
    }
    result.evidence.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.chunk_id.cmp(&b.chunk_id))
    });
    result.suggestions = suggestions.into_values().collect();
    result.suggestions.sort_by(|a, b| {
        b.score
            .unwrap_or_default()
            .total_cmp(&a.score.unwrap_or_default())
            .then_with(|| b.keywords.len().cmp(&a.keywords.len()))
            .then_with(|| a.note_id.cmp(&b.note_id))
    });
    Ok(result)
}

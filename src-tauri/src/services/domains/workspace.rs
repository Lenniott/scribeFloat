use super::*;
use crate::services::context_search::{bundled_embedding_dir, FastEmbedProvider};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
pub struct DomainWorkspace {
    pub history: Arc<HistoryService>,
    resources: Option<PathBuf>,
    model: Mutex<Option<FastEmbedProvider>>,
}
impl DomainWorkspace {
    pub fn new(history: Arc<HistoryService>, resources: Option<PathBuf>) -> Self {
        Self {
            history,
            resources,
            model: Mutex::default(),
        }
    }
    pub fn preview(&self, domain: &Domain) -> Result<Review> {
        if domain.concepts.iter().all(|c| c.text.trim().is_empty()) {
            return review::review(&self.history, domain, None);
        }
        self.with_model(|model| review::review(&self.history, domain, Some(model)))
    }
    pub fn refresh_if_needed(&self) -> anyhow::Result<()> {
        if crate::services::vector_index::pending(&self.history)? {
            self.with_model(|model| crate::services::vector_index::refresh(&self.history, model))?;
        }
        Ok(())
    }
    fn with_model<T>(
        &self,
        f: impl FnOnce(&mut FastEmbedProvider) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let mut model = self
            .model
            .lock()
            .map_err(|_| anyhow::anyhow!("Search model is unavailable"))?;
        if model.is_none() {
            *model = Some(FastEmbedProvider::bundled(&bundled_embedding_dir(
                self.resources.as_deref(),
            )?)?);
        }
        f(model.as_mut().unwrap())
    }
}

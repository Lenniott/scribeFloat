use anyhow::{bail, Context, Result};
use scribefloat_lib::services::{
    domains::{self, Decision, Domain, DomainWorkspace},
    history::HistoryService,
};
use std::sync::Arc;

/// CLI and desktop use the same definitions, decisions, and review implementation.
pub(super) fn run(history: Arc<HistoryService>, args: &[String]) -> Result<()> {
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    match args.as_slice() {
        ["list"] => println!("{}", serde_json::to_string_pretty(&domains::catalog(&history)?)?),
        ["save", path] => {
            let domain: Domain = serde_json::from_slice(&std::fs::read(path)?)?;
            domains::save(&history, &domain)?;
            println!("{}", domain.id);
        }
        ["review", id] => {
            let domain = domains::catalog(&history)?.domains.into_iter()
                .find(|d| d.id == *id).context("Domain not found")?;
            let result = DomainWorkspace::new(history, None).preview(&domain)?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        [action, domain_id, note_id] => {
            let decision = match *action {
                "link" => Some(Decision::Linked),
                "reject" => Some(Decision::Rejected),
                "unlink" | "undo" => None,
                _ => bail!("Unknown Domain decision"),
            };
            domains::decide(&history, domain_id, note_id, decision)?;
        }
        _ => bail!("Use domain list, save <json-file>, review <id>, or link|reject|unlink|undo <domain-id> <note-id>"),
    }
    Ok(())
}

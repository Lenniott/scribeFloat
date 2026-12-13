use anyhow::{anyhow, Context, Result};
use scribefloat_lib::services::context_search::{
    build_index, default_model_cache_dir, export_context_pack, search_index, FastEmbedProvider,
    SearchOptions,
};
use scribefloat_lib::services::history::{default_app_data_dir, HistoryService, NOTES_DB_FILE};
use scribefloat_lib::services::note_search::NoteSearchHit;
use scribefloat_lib::types::Config;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_help();
        return Ok(());
    }

    let app_data = default_app_data_dir();
    let save_folder = take_option_value(&mut args, "--save-folder")
        .or_else(|| app_data.as_deref().and_then(configured_save_folder))
        .unwrap_or_else(|| Config::default().save_folder);
    let db = take_option_value(&mut args, "--db")
        .map(PathBuf::from)
        .or_else(|| app_data.map(|dir| dir.join(NOTES_DB_FILE)));

    match args.first().map(String::as_str) {
        Some("index") => run_index(&args[1..], &save_folder, db),
        Some("search") => run_search(&args[1..], &save_folder, db),
        Some("context") => run_context(&args[1..], &save_folder, db),
        Some("find") => run_find(&args[1..], &save_folder, db),
        Some(other) => Err(anyhow!("unknown command `{other}`")),
        None => Err(anyhow!("missing command")),
    }
}

/// The save folder the app is using, read from its `config.json` without modifying it.
fn configured_save_folder(app_data: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(app_data.join("config.json")).ok()?;
    let config: Config = serde_json::from_str(&raw).ok()?;
    Some(config.save_folder)
}

/// Open the app's note store read-side: the CLI never imports legacy files and never creates
/// a store the app has not made yet.
fn open_notes(db: Option<PathBuf>) -> Result<Arc<HistoryService>> {
    let db = db.ok_or_else(|| anyhow!("cannot locate notes.sqlite; pass --db <path>"))?;
    if !db.exists() {
        return Err(anyhow!(
            "no note store at {}; open ScribeFloat once so it can set up your notes, or pass --db <path>",
            db.display()
        ));
    }
    let history = HistoryService::with_database(db);
    history.disable_legacy_import();
    Ok(history)
}

fn run_find(args: &[String], save_folder: &str, db: Option<PathBuf>) -> Result<()> {
    let mut args = args.to_vec();
    let limit = match take_option_value(&mut args, "--limit") {
        Some(limit) => limit
            .parse::<usize>()
            .with_context(|| format!("invalid --limit `{limit}`"))?,
        None => 20,
    };
    if args.is_empty() {
        return Err(anyhow!("find requires a query"));
    }
    // A finished word on the command line is not still being typed: no prefix match.
    let query = format!("{} ", args.join(" "));
    let history = open_notes(db)?;
    let highlight = std::io::stdout().is_terminal();
    for hit in history.search(save_folder, &query, limit)? {
        let Some(record) = history.get(save_folder, &hit.id)? else {
            continue;
        };
        let date = record.created_at.get(..10).unwrap_or(&record.created_at);
        println!(
            "{date}\t{}\t{}\t{}",
            record.title,
            record.id,
            render_snippet(&hit, highlight)
        );
    }
    Ok(())
}

fn render_snippet(hit: &NoteSearchHit, highlight: bool) -> String {
    hit.snippet
        .iter()
        .map(|piece| {
            if piece.hit && highlight {
                format!("\x1b[1m{}\x1b[0m", piece.text)
            } else {
                piece.text.clone()
            }
        })
        .collect()
}

fn run_index(args: &[String], save_folder: &str, db: Option<PathBuf>) -> Result<()> {
    match args.first().map(String::as_str) {
        Some("build") => {
            let history = open_notes(db)?;
            let mut provider = provider(save_folder)?;
            let manifest = build_index(&history, save_folder, &mut provider)?;
            println!(
                "indexed {} chunks with {} ({})",
                manifest.chunk_count, manifest.model_id, manifest.generated_at
            );
            Ok(())
        }
        Some(other) => Err(anyhow!("unknown index command `{other}`")),
        None => Err(anyhow!("missing index command; use `index build`")),
    }
}

fn run_search(args: &[String], save_folder: &str, db: Option<PathBuf>) -> Result<()> {
    let mut args = args.to_vec();
    let query = take_query(&mut args)?;
    let options = parse_search_options(query, &mut args)?;
    let mut provider = provider(save_folder)?;
    let history = db
        .filter(|path| path.exists())
        .map(|path| open_notes(Some(path)))
        .transpose()?;
    let results = search_index(history.as_deref(), save_folder, &mut provider, &options)?;
    for result in results {
        let timestamp = timestamp_label(result.start_ms, result.end_ms)
            .map(|ts| format!(" {ts}"))
            .unwrap_or_default();
        println!(
            "{:.3}\t{}{}\t{}\t{}",
            result.score.total, result.note_title, timestamp, result.note_id, result.snippet
        );
        if let Some(speaker) = result.speaker {
            println!("  Speaker: {speaker}");
        }
        if let Some(line) = result.context_before {
            println!("  Before: {line}");
        }
        if let Some(line) = result.context_after {
            println!("  After: {line}");
        }
    }
    Ok(())
}

fn run_context(args: &[String], save_folder: &str, db: Option<PathBuf>) -> Result<()> {
    let mut args = args.to_vec();
    let query = take_option_value(&mut args, "--query")
        .or_else(|| take_option_value(&mut args, "-q"))
        .ok_or_else(|| anyhow!("context requires --query <text>"))?;
    let out = take_option_value(&mut args, "--out")
        .or_else(|| take_option_value(&mut args, "-o"))
        .ok_or_else(|| anyhow!("context requires --out <path>"))?;
    let options = parse_search_options(query, &mut args)?;
    let mut provider = provider(save_folder)?;
    let history = db
        .filter(|path| path.exists())
        .map(|path| open_notes(Some(path)))
        .transpose()?;
    let results = export_context_pack(
        history.as_deref(),
        save_folder,
        &mut provider,
        &options,
        &PathBuf::from(&out),
    )?;
    println!("wrote {out} with {} chunks", results.len());
    Ok(())
}

fn provider(save_folder: &str) -> Result<FastEmbedProvider> {
    FastEmbedProvider::new_verified(default_model_cache_dir(save_folder))
}

fn parse_search_options(query: String, args: &mut Vec<String>) -> Result<SearchOptions> {
    let mut options = SearchOptions::new(query);
    if let Some(limit) = take_option_value(args, "--limit") {
        options.limit = limit
            .parse::<usize>()
            .with_context(|| format!("invalid --limit `{limit}`"))?;
    }
    if let Some(since) = take_option_value(args, "--since") {
        options.since_days = Some(parse_since_days(&since)?);
    }
    if let Some(tag) = take_option_value(args, "--tag") {
        options.tag = Some(tag);
    }
    if !args.is_empty() {
        return Err(anyhow!("unexpected arguments: {}", args.join(" ")));
    }
    Ok(options)
}

fn take_query(args: &mut Vec<String>) -> Result<String> {
    if let Some(query) =
        take_option_value(args, "--query").or_else(|| take_option_value(args, "-q"))
    {
        return Ok(query);
    }
    if args.is_empty() || args[0].starts_with('-') {
        return Err(anyhow!("search requires a query"));
    }
    Ok(args.remove(0))
}

fn take_option_value(args: &mut Vec<String>, flag: &str) -> Option<String> {
    let idx = args.iter().position(|arg| arg == flag)?;
    args.remove(idx);
    if idx >= args.len() {
        return None;
    }
    Some(args.remove(idx))
}

fn parse_since_days(value: &str) -> Result<i64> {
    let trimmed = value.trim();
    let number = trimmed
        .strip_suffix('d')
        .unwrap_or(trimmed)
        .parse::<i64>()
        .with_context(|| format!("invalid --since `{value}`; use a day count like 90d"))?;
    Ok(number)
}

fn timestamp_label(start_ms: Option<i64>, end_ms: Option<i64>) -> Option<String> {
    let start = start_ms?;
    let end = end_ms.unwrap_or(start);
    Some(format!("[{}-{}]", format_ms(start), format_ms(end)))
}

fn format_ms(ms: i64) -> String {
    let total_secs = (ms / 1000).max(0);
    format!("{:02}:{:02}", total_secs / 60, total_secs % 60)
}

fn print_help() {
    println!(
        "scribefloat-cli local note search\n\n\
Usage:\n  \
scribefloat-cli [--db <notes.sqlite>] find <words> [--limit 20]\n  \
scribefloat-cli [--save-folder <path>] [--db <notes.sqlite>] index build\n  \
scribefloat-cli [--save-folder <path>] search <query> [--limit 20] [--since 90d] [--tag tag]\n  \
scribefloat-cli [--save-folder <path>] context --query <query> --out <path> [--limit 12] [--since 90d] [--tag tag]\n\n\
find      Fast keyword search over the app's notes (no AI). Every word must match;\n          \
quote a phrase for the shell, e.g. find '\"next quarter\"'. Prints date, title, id, snippet.\n\
index/search/context  AI context search (BGE embeddings) over a separate vector index.\n\n\
Defaults come from the app: notes.sqlite and the save folder in config.json, both in the\n\
app data folder. The CLI only reads notes; open the app once to set them up.\n"
    );
}

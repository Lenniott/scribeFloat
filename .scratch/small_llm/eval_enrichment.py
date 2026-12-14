#!/usr/bin/env python3
"""Eval three small-LLM enrichment jobs: title, domain, concept (style A).

Run from repo root (Ollama required unless --dry-run):
  python3 -B .scratch/small_llm/eval_enrichment.py /tmp/enrichment-eval.json
  python3 -B .scratch/small_llm/eval_enrichment.py /tmp/enrichment-eval.json --jobs title,domain
  python3 -B .scratch/small_llm/eval_enrichment.py /tmp/enrichment-eval.json --model qwen3:0.6b
"""
from __future__ import annotations

import argparse
import json
import re
import sys
import time
from pathlib import Path
from urllib.error import URLError
from urllib.request import Request

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from eval_transcript_chunks import LOCAL_OPENER, OLLAMA  # noqa: E402
from score_multispeaker import has, norm  # noqa: E402

SCRATCH = Path(__file__).resolve().parent
SCRIPTS = ROOT / "scripts"
BODY_CHAR_CAP = 3500
# Concept needs less context: long notes push tiny models into multi-sentence summaries.
CONCEPT_BODY_CHAR_CAP = 1400

TITLE_SCHEMA = {
    "type": "object",
    "properties": {"title": {"type": "string"}},
    "required": ["title"],
}
DOMAIN_SCHEMA = {
    "type": "object",
    "properties": {
        "name": {"type": "string"},
        "description": {"type": "string"},
        "keywords": {"type": "array", "items": {"type": "string"}},
    },
    "required": ["name", "description", "keywords"],
}
CONCEPT_SCHEMA = {
    "type": "object",
    "properties": {"text": {"type": "string", "maxLength": 120}},
    "required": ["text"],
}

TITLE_PROMPT = """Name this note with a short title about the TOPIC discussed.
Rules:
- at most 8 words
- prefer words like competitors, tier, stage, competitive when they fit
- do NOT use people's names
- do NOT use meeting/exercise/company/agenda/update as the whole idea
- do NOT list product feature names alone (CD, Configurator, Monitor) without the competitive topic
Return JSON only: {{"title":"..."}}.

Note:
{body}
"""

DOMAIN_PROMPT = """From this note, propose a saved-search knowledge area.
Fields:
- name: at most 6 words naming the TOPIC (e.g. competitive analysis). NEVER set name to "domain" or "Domain".
- description: one sentence (6–40 words) about what notes in this area cover. Do NOT define what a knowledge area is.
- keywords: 2–8 short phrases from the note (competitors, tier-one, stages, tools named in the note).
Return JSON only: {{"name":"...","description":"...","keywords":["...","..."]}}.

Note:
{body}
"""

def build_concept_prompt(domain_name: str, body: str) -> str:
    """Style A: one paraphrase / topic sentence for Domain search (BGE seed)."""
    return f"""Domain: {domain_name}

Write ONE topic sentence that names the main idea in these notes.
This sentence becomes a semantic search seed — short beats complete.

Must:
- 8 to 16 words only
- include how/we/by/for/about (a relation, not a label)
- stay faithful to the notes

Must not:
- summarize the whole meeting
- list companies, stages, or features
- use more than one sentence

Return JSON only: {{"text":"..."}}.

Notes:
{body}
"""


def read_json(path: Path) -> dict:
    return json.loads(path.read_text())


def note_body_from_gold(gold: dict, char_cap: int = BODY_CHAR_CAP) -> str:
    parts = [t["text"].strip() for t in gold["turns"] if t.get("text", "").strip()]
    body = " ".join(parts)
    if len(body) > char_cap:
        body = body[: char_cap - 1].rsplit(" ", 1)[0] + "…"
    return body


def ollama_json(model: str, prompt: str, schema: dict, num_predict: int = 96) -> dict:
    body = {
        "model": model,
        "prompt": prompt,
        "stream": False,
        "format": schema,
        "options": {"temperature": 0, "seed": 42, "num_predict": num_predict},
    }
    # Thinking models burn num_predict on chain-of-thought and return an empty
    # `response` unless think is disabled (same trap as gemma4).
    if model.startswith(("gemma4:", "qwen3")):
        body["think"] = False
    request = Request(OLLAMA, json.dumps(body).encode(), {"Content-Type": "application/json"})
    with LOCAL_OPENER.open(request, timeout=180) as response:
        result = json.load(response)
    return json.loads(result["response"])


def word_count(text: str) -> int:
    return len(text.split())


def score_title(pred: str, rule: dict) -> dict:
    return {
        "title_mentions_topic": any(has(pred, x) for x in rule["must_mention_any"]),
        "title_length": 0 < word_count(pred) <= rule["max_words"],
        "title": pred,
    }


def score_domain(pred: dict, rule: dict) -> dict:
    name, desc, kws = pred.get("name", ""), pred.get("description", ""), pred.get("keywords") or []
    accepted = {norm(x) for x in rule["keywords"]["accept"]}
    lo, hi = rule["keywords"]["count"]
    return {
        "name_mentions_topic": any(has(name, x) for x in rule["name"]["must_mention_any"]),
        "name_length": 0 < word_count(name) <= rule["name"]["max_words"],
        "description_mentions_topic": any(has(desc, x) for x in rule["description"]["must_mention_any"]),
        "description_length": rule["description"]["min_words"]
        <= word_count(desc)
        <= rule["description"]["max_words"],
        "keyword_count": lo <= len(kws) <= hi,
        "keywords_on_topic": sum(norm(x) in accepted for x in kws) >= rule["keywords"]["min_accepted"],
        "domain": {"name": name, "description": desc, "keywords": kws},
    }


def score_concept(pred: str, rule: dict) -> dict:
    words = word_count(pred)
    # Heuristic for "not a bare noun phrase": prefer a verb-ish token or relation word.
    has_relation = bool(
        re.search(
            r"\b(how|how we|we|that|which|for|about|across|by|when|where|whether)\b",
            pred,
            re.I,
        )
    )
    return {
        "concept_mentions_topic": any(has(pred, x) for x in rule["must_mention_any"]),
        "concept_length": rule["min_words"] <= words <= rule["max_words"],
        "concept_has_relation": has_relation,
        "text": pred,
    }


def all_pass(checks: dict) -> bool:
    return all(v is True for k, v in checks.items() if k not in {"title", "domain", "text"})


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--model", default="qwen3:0.6b-q4")
    parser.add_argument(
        "--jobs",
        default="title,domain,concept",
        help="Comma list: title,domain,concept",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Score gold strings only (no Ollama); concept skipped if gold text is TODO",
    )
    args = parser.parse_args()
    jobs = [j.strip() for j in args.jobs.split(",") if j.strip()]

    multi = read_json(SCRIPTS / "multispeaker.gold.json")
    gold = read_json(SCRATCH / "enrichment.gold.json")
    rubric = read_json(SCRATCH / "enrichment.rubric.json")
    body = note_body_from_gold(multi)
    domain_name = gold["domain"]["name"]

    report: dict = {
        "model": args.model,
        "jobs": jobs,
        "dry_run": args.dry_run,
        "body_chars": len(body),
        "results": {},
        "seconds": 0.0,
    }
    start = time.monotonic()

    try:
        if "title" in jobs:
            if args.dry_run:
                pred = {"title": gold["title"]}
            else:
                pred = ollama_json(
                    args.model,
                    TITLE_PROMPT.format(body=body),
                    TITLE_SCHEMA,
                    num_predict=32,
                )
            checks = score_title(pred.get("title", ""), rubric["title"])
            report["results"]["title"] = {"pass": all_pass(checks), "checks": checks}

        if "domain" in jobs:
            if args.dry_run:
                pred = gold["domain"]
            else:
                pred = ollama_json(
                    args.model,
                    DOMAIN_PROMPT.format(body=body),
                    DOMAIN_SCHEMA,
                    num_predict=160,
                )
            checks = score_domain(pred, rubric["domain"])
            report["results"]["domain"] = {"pass": all_pass(checks), "checks": checks}

        if "concept" in jobs:
            concept_gold = gold["concept"]["text"]
            if args.dry_run:
                if concept_gold.startswith("TODO"):
                    report["results"]["concept"] = {
                        "pass": False,
                        "checks": {"skipped": "gold concept text still TODO"},
                    }
                else:
                    checks = score_concept(concept_gold, rubric["concept"])
                    report["results"]["concept"] = {"pass": all_pass(checks), "checks": checks}
            else:
                concept_body = note_body_from_gold(multi, CONCEPT_BODY_CHAR_CAP)
                prompt = build_concept_prompt(domain_name, concept_body)
                pred = ollama_json(args.model, prompt, CONCEPT_SCHEMA, num_predict=36)
                checks = score_concept(pred.get("text", ""), rubric["concept"])
                report["results"]["concept"] = {"pass": all_pass(checks), "checks": checks}
    except (URLError, TimeoutError, json.JSONDecodeError, ValueError) as exc:
        report["error"] = str(exc)
        report["seconds"] = time.monotonic() - start
        args.output.write_text(json.dumps(report, indent=2) + "\n")
        print(json.dumps(report, indent=2))
        return 1

    report["seconds"] = time.monotonic() - start
    args.output.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))
    failed = [name for name, block in report["results"].items() if not block.get("pass")]
    return 1 if failed or report.get("error") else 0


if __name__ == "__main__":
    raise SystemExit(main())

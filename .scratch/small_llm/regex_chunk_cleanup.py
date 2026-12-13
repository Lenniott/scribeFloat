#!/usr/bin/env python3
"""Playground: static regex vs LLM-authored regex on ≤400-char chunks.

Run from repo root:
  python3 -B .scratch/small_llm/regex_chunk_cleanup.py /tmp/regex-eval.json
  python3 -B .scratch/small_llm/regex_chunk_cleanup.py /tmp/regex-eval.json --model smollm2:360m
  python3 -B .scratch/small_llm/regex_chunk_cleanup.py /tmp/regex-eval.json --methods noop,adjacent_repeat,repeat_rule,strip_fillers

Gold rule (multispeaker-eval.md): delete abandoned restarts/stutters AND spoken fillers
(um/uh/like/you know/I mean/yeah/mhm/mm). Keep emphatic repeats and real Yes/No/Okay/Right.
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
from eval_local_decisions import (  # noqa: E402
    FILLERS,
    allowed_repeat,
    repeats,
    strip_filler_words,
)
from eval_transcript_chunks import LOCAL_OPENER, OLLAMA  # noqa: E402
from score_multispeaker import is_subsequence, norm, score  # noqa: E402

SCRIPTS = ROOT / "scripts"
MAX_CHARS = 400

# Static patterns that catch common discourse glitches without needing an LLM.
# Applied once per chunk; fail-open if the result invents/reorders words.
STATIC_PATTERNS = [
    # Immediate 1–4 word adjacent repeats: "it'll be it'll be" / "Aside aside"
    re.compile(r"\b((?:[\w']+)(?:\s+[\w']+){0,3})\s+\1\b", re.IGNORECASE),
    # "X, sorry, Y" mid-correction (keep Y's side by deleting ", sorry," + prior token is harder;
    # only strip the apology marker when flanked by commas).
    re.compile(r",\s*sorry\s*,", re.IGNORECASE),
]

# Hand patterns for common non-adjacent restarts seen in the multispeaker gold.
# These are development-set patterns — useful as a regex ceiling, not a ship claim.
FALSE_START_PATTERNS = [
    # "I was I mean," → keep "I mean,"
    re.compile(r"(?i)\bI was (?=I mean\b)"),
    # "My guess was or my understanding" → keep "My understanding"
    re.compile(r"(?i)\bMy guess was or (?=my\b)"),
    # "for uh for X" / "has uh has uh" already partly covered by adjacent_repeat after
    # normalizing; also catch "for uh for "
    re.compile(r"(?i)\bfor uh (?=for\b)"),
    # "your your" covered by adjacent; "on what's because" → "because" (fixture-specific)
    re.compile(r"(?i)\bon what's (?=because\b)"),
    # "if they're not if they don't are not" → prefer later attempt roughly
    re.compile(r"(?i)\bif they're not if they don't (?=are not\b)"),
    # "those some of those" / "Some like some of them"
    re.compile(r"(?i)\bthose (?=some of those\b)"),
    re.compile(r"(?i)\bSome like (?=some of them\b)"),
    # "the way without" → "without" (fixture)
    re.compile(r"(?i)\bthe way (?=without\b)"),
    # "that it's a somebody" → "that somebody"
    re.compile(r"(?i)\bit's a (?=somebody\b)"),
    # "uh for if if the" → drop leading "uh for " before "if if"
    re.compile(r"(?i)\buh for (?=if\b)"),
    # "be not none" → "be none"
    re.compile(r"(?i)\bnot (?=none\b)"),
    # "add a I think" → "add." is punctuation rewrite; approximate by deleting " a I think" only when followed by "you asked"
    re.compile(r"(?i)\badd a (?=I think you asked\b)"),
]

REGEX_PROMPT = """You write ONE Python regex that matches at most six words to DELETE from this transcript chunk.
Prefer a literal escaped phrase over a broad pattern. Do not match the whole chunk.
Delete: accidental stutters, abandoned restarts, mid-sentence corrections, or spoken fillers
(um, uh, like, you know, I mean, yeah, mhm, mm).
KEEP: emphatic repeats, unfinished endings, real Yes/No/Okay/Right answers, all other content words.
If nothing should be deleted, return an empty regex.
Return JSON only: {{"regex":"<pattern or empty>","flags":"i"}}
Chunk:\n{chunk}\n"""

LITERAL_PROMPT = """Quote ONE exact contiguous span of at most six words to delete from this spoken transcript chunk.
Copy characters exactly from the chunk. Delete an accidental stutter, abandoned restart, replaced wording,
or spoken filler (um/uh/like/you know/I mean/yeah/mhm). Keep deliberate emphasis and real Yes/No answers.
If nothing should be deleted, return an empty string.
Return JSON only: {{"delete":"<exact span or empty>"}}
Chunk:\n{chunk}\n"""


def read_json(path: Path):
    return json.loads(path.read_text())


def chunk_text(text: str, max_chars: int = MAX_CHARS) -> list[str]:
    """Split on sentence-ish boundaries, then hard-wrap at word boundaries."""
    if len(text) <= max_chars:
        return [text]
    pieces: list[str] = []
    # Prefer .!? followed by space; fall back to whole text.
    spans = re.split(r"(?<=[.!?])\s+", text)
    buf = ""
    for span in spans:
        if not span:
            continue
        candidate = f"{buf} {span}".strip() if buf else span
        if len(candidate) <= max_chars:
            buf = candidate
            continue
        if buf:
            pieces.append(buf)
            buf = ""
        if len(span) <= max_chars:
            buf = span
            continue
        words = span.split()
        cur: list[str] = []
        for w in words:
            trial = " ".join(cur + [w])
            if cur and len(trial) > max_chars:
                pieces.append(" ".join(cur))
                cur = [w]
            else:
                cur.append(w)
        if cur:
            buf = " ".join(cur)
    if buf:
        pieces.append(buf)
    return pieces or [text]


def deletion_safe(original: str, candidate: str) -> bool:
    ow, cw = norm(original).split(), norm(candidate).split()
    return len(cw) <= len(ow) and is_subsequence(cw, ow)


MAX_LLM_DELETE_WORDS = 6


def too_aggressive(original: str, cleaned: str, deleted_words: int | None = None) -> str | None:
    """Reject edits that wipe the chunk or remove more than a short abandoned span."""
    ow, cw = original.split(), cleaned.split()
    removed = len(ow) - len(cw) if deleted_words is None else deleted_words
    if removed <= 0:
        return None
    if removed > MAX_LLM_DELETE_WORDS:
        return "too_many_words"
    if not cw and any(norm(w) not in FILLERS and norm(w) not in {"yes", "no", "okay", "right"} for w in ow):
        return "emptied_chunk"
    if len(ow) >= 4 and removed / len(ow) > 0.35:
        return "too_large_fraction"
    return None


def apply_regex(text: str, pattern: str, flags: str = "i") -> tuple[str, str | None]:
    if not pattern or not pattern.strip():
        return text, None
    flag_bits = 0
    if "i" in (flags or "").lower():
        flag_bits |= re.IGNORECASE
    try:
        compiled = re.compile(pattern, flag_bits)
    except re.error as err:
        return text, f"compile_error:{err}"
    # Only the first match — small models often emit `\b\w+\b` and would nuke everything.
    match = compiled.search(text)
    if not match:
        return text, "no_match"
    span = match.group(0)
    cleaned = (text[: match.start()] + text[match.end() :]).strip()
    cleaned = " ".join(cleaned.split())
    if not deletion_safe(text, cleaned):
        return text, "unsafe_edit"
    if err := too_aggressive(text, cleaned, len(span.split())):
        return text, err
    return cleaned, None


def apply_literal_delete(text: str, phrase: str) -> tuple[str, str | None]:
    phrase = (phrase or "").strip()
    if not phrase:
        return text, None
    words, target = text.split(), phrase.split()
    if not target:
        return text, None
    if len(target) > MAX_LLM_DELETE_WORDS:
        return text, "too_many_words"
    cleaned = None
    if phrase in text:
        cleaned = " ".join(text.replace(phrase, "", 1).split())
    else:
        for i in range(len(words) - len(target) + 1):
            if words[i : i + len(target)] == target:
                cleaned = " ".join(words[:i] + words[i + len(target) :])
                break
    if cleaned is None:
        return text, "literal_miss"
    if not deletion_safe(text, cleaned):
        return text, "unsafe_edit"
    if err := too_aggressive(text, cleaned, len(target)):
        return text, err
    return cleaned, None


def adjacent_repeat(text: str) -> str:
    cleaned = text
    for _ in range(4):
        nxt = STATIC_PATTERNS[0].sub(r"\1", cleaned)
        nxt = " ".join(nxt.split())
        if nxt == cleaned or not deletion_safe(text, nxt):
            break
        cleaned = nxt
    # apology comma marker
    nxt = STATIC_PATTERNS[1].sub(",", cleaned)
    nxt = " ".join(nxt.split())
    if not deletion_safe(text, nxt):
        nxt = cleaned
    # Fillers are in-scope for gold; strip after structural deletes.
    nxt = strip_filler_words(nxt)
    return nxt if deletion_safe(text, nxt) else text


def false_start_regex(text: str) -> str:
    cleaned = adjacent_repeat(text)
    for pattern in FALSE_START_PATTERNS:
        nxt = pattern.sub("", cleaned)
        nxt = " ".join(nxt.split())
        if deletion_safe(text, nxt):
            cleaned = nxt
    cleaned = strip_filler_words(cleaned)
    return cleaned if deletion_safe(text, cleaned) else text


def repeat_rule(text: str) -> str:
    words = text.split()
    removed = {
        j
        for i, n in repeats(words)
        if allowed_repeat(words, i, n)
        for j in range(i, i + n)
    }
    return strip_filler_words(" ".join(w for i, w in enumerate(words) if i not in removed))


def strip_fillers(text: str) -> str:
    return strip_filler_words(text)


def ollama_json(model: str, prompt: str, schema: dict, num_predict: int = 120) -> dict:
    body = {
        "model": model,
        "prompt": prompt,
        "stream": False,
        "format": schema,
        "options": {"temperature": 0, "seed": 42, "num_predict": num_predict},
    }
    if model.startswith("gemma4:"):
        body["think"] = False
    request = Request(OLLAMA, json.dumps(body).encode(), {"Content-Type": "application/json"})
    with LOCAL_OPENER.open(request, timeout=120) as response:
        raw = json.load(response)["response"]
    return json.loads(raw) if isinstance(raw, str) else raw


def warm(model: str) -> None:
    ollama_json(model, 'Say {"ok":true}', {"type": "object", "properties": {"ok": {"type": "boolean"}}, "required": ["ok"]}, 8)


def llm_literal_once(chunk: str, model: str) -> tuple[str, dict]:
    start = time.perf_counter()
    ans = None
    try:
        ans = ollama_json(
            model,
            LITERAL_PROMPT.format(chunk=chunk),
            {"type": "object", "properties": {"delete": {"type": "string"}}, "required": ["delete"]},
        )
        out, err = apply_literal_delete(chunk, ans.get("delete", ""))
    except (URLError, TimeoutError, json.JSONDecodeError, KeyError, ValueError) as exc:
        out, err = chunk, f"llm_error:{exc}"
    return out, {
        "method": "llm_literal",
        "seconds": time.perf_counter() - start,
        "chunk": chunk,
        "answer": ans,
        "error": err,
        "output": out,
    }


def llm_regex_once(chunk: str, model: str) -> tuple[str, dict]:
    start = time.perf_counter()
    ans = None
    try:
        ans = ollama_json(
            model,
            REGEX_PROMPT.format(chunk=chunk),
            {
                "type": "object",
                "properties": {
                    "regex": {"type": "string"},
                    "flags": {"type": "string"},
                },
                "required": ["regex"],
            },
        )
        out, err = apply_regex(chunk, ans.get("regex", ""), ans.get("flags", "i"))
    except (URLError, TimeoutError, json.JSONDecodeError, KeyError, ValueError) as exc:
        out, err = chunk, f"llm_error:{exc}"
    return out, {
        "method": "llm_regex",
        "seconds": time.perf_counter() - start,
        "chunk": chunk,
        "answer": ans,
        "error": err,
        "output": out,
    }


def process_chunk(method: str, chunk: str, model: str, trace: list) -> str:
    if method == "noop":
        return chunk
    if method == "adjacent_repeat":
        return adjacent_repeat(chunk)
    if method == "false_start_regex":
        return false_start_regex(chunk)
    if method == "repeat_rule":
        return repeat_rule(chunk)
    if method == "strip_fillers":
        return strip_fillers(chunk)
    if method == "adjacent_then_fillers":
        return strip_fillers(adjacent_repeat(chunk))
    if method == "llm_literal":
        out, row = llm_literal_once(chunk, model)
        trace.append(row)
        return out
    if method == "llm_regex":
        out, row = llm_regex_once(chunk, model)
        trace.append(row)
        return out
    if method == "rule_then_literal":
        # Deterministic adjacent-repeat first; LLM only proposes one extra short span.
        base = repeat_rule(chunk)
        out, row = llm_literal_once(base, model)
        row = {**row, "method": method, "after_rule": base}
        trace.append(row)
        return out
    raise ValueError(f"unknown method {method}")


def run_method(method: str, turns: list, model: str) -> dict:
    out_turns = []
    trace: list = []
    t0 = time.perf_counter()
    for turn in turns:
        chunks = chunk_text(turn["text"], MAX_CHARS)
        cleaned_chunks = [process_chunk(method, c, model, trace) for c in chunks]
        text = " ".join(cleaned_chunks)
        text = " ".join(text.split())
        if not deletion_safe(turn["text"], text):
            text = turn["text"]
            trace.append({"method": method, "turn": turn["index"], "error": "turn_unsafe_rollback"})
        out_turns.append({**turn, "text": text})
    return {
        "turns": out_turns,
        "trace": trace,
        "seconds": time.perf_counter() - t0,
        "chunk_calls": sum(1 for row in trace if "chunk" in row),
    }


def summarize(method: str, arm: dict, rubric, gold, base) -> dict:
    scored = score(rubric, {"turns": arm["turns"]}, gold, base)
    return {
        "method": method,
        "seconds": round(arm["seconds"], 3),
        "chunk_calls": arm["chunk_calls"],
        "gates": scored["gates"],
        "repairs_made": scored.get("repairs_made"),
        "content_kept": scored.get("content_kept"),
        "errors": [t for t in arm["trace"] if t.get("error")],
        "sample_edits": [
            {
                "index": b["index"],
                "before": b["text"],
                "after": o["text"],
            }
            for b, o in zip(base["turns"], arm["turns"])
            if norm(b["text"]) != norm(o["text"])
        ][:8],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--model", default="qwen2.5:0.5b")
    parser.add_argument(
        "--methods",
        default="noop,adjacent_repeat,false_start_regex,repeat_rule,strip_fillers,adjacent_then_fillers,llm_literal,llm_regex,rule_then_literal",
    )
    parser.add_argument("--skip-llm", action="store_true")
    args = parser.parse_args()

    base = read_json(SCRIPTS / "multispeaker.baseline.json")
    gold = read_json(SCRIPTS / "multispeaker.gold.json")
    rubric = read_json(SCRIPTS / "multispeaker.rubric.json")

    methods = [m.strip() for m in args.methods.split(",") if m.strip()]
    if args.skip_llm:
        methods = [m for m in methods if not m.startswith("llm_")]

    # Chunking sanity for the fixture.
    chunk_stats = []
    for turn in base["turns"]:
        chunks = chunk_text(turn["text"], MAX_CHARS)
        chunk_stats.append(
            {
                "index": turn["index"],
                "chars": len(turn["text"]),
                "chunks": len(chunks),
                "chunk_lens": [len(c) for c in chunks],
            }
        )

    report = {
        "model": args.model,
        "max_chars": MAX_CHARS,
        "note": (
            "Gold deletes stutters/restarts and fillers. "
            "LLM arms ask for a deletion regex or literal span per ≤400-char chunk."
        ),
        "chunk_stats": chunk_stats,
        "arms": {},
        "summaries": [],
    }

    needs_llm = any(m.startswith("llm_") for m in methods)
    if needs_llm:
        try:
            warm(args.model)
        except Exception as exc:  # noqa: BLE001 — report and continue offline arms
            report["ollama_error"] = str(exc)
            methods = [m for m in methods if not m.startswith("llm_")]

    for method in methods:
        arm = run_method(method, base["turns"], args.model)
        report["arms"][method] = {
            "seconds": arm["seconds"],
            "chunk_calls": arm["chunk_calls"],
            "trace": arm["trace"],
            "turns": arm["turns"],
        }
        report["summaries"].append(summarize(method, arm, rubric, gold, base))

    # Drop full turn text from on-disk arms to keep the file smaller; keep sample + score.
    slim = {
        **report,
        "arms": {
            name: {
                "seconds": arm["seconds"],
                "chunk_calls": arm["chunk_calls"],
                "errors": [t for t in arm["trace"] if t.get("error")],
                "llm_traces": [t for t in arm["trace"] if t.get("answer") is not None][:20],
            }
            for name, arm in report["arms"].items()
        },
    }
    # Still write a scoreable artifact for the best non-curiosity arm.
    for name in ("repeat_rule", "adjacent_repeat", "llm_literal", "llm_regex", "noop"):
        if name in report["arms"]:
            slim["best_scoreable"] = {
                "method": name,
                "doc": {"turns": report["arms"][name]["turns"], "after": {"title": "", "tags": []}},
            }
            break

    args.output.write_text(json.dumps(slim, indent=2))
    print(json.dumps({"model": args.model, "summaries": slim["summaries"]}, indent=2))


if __name__ == "__main__":
    main()

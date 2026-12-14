#!/usr/bin/env python3
"""Compare local Ollama repair on whole transcripts and owned text chunks."""

import argparse
import json
import time
from collections import Counter
from pathlib import Path
from urllib.request import ProxyHandler, Request, build_opener

from score_multispeaker import is_subsequence, norm, score


SCRIPTS = Path(__file__).resolve().parent
OLLAMA = "http://127.0.0.1:11434/api/generate"
LOCAL_OPENER = build_opener(ProxyHandler({}))
PROMPTS = {
    "discourse": (
        "Delete abandoned stutters/restarts and spoken fillers (um, uh, like, you know, "
        "I mean, yeah, mhm, mm). Keep emphatic repeats, unfinished endings, real answers "
        "(Yes/No/Okay/Right), and the speaker's final wording. Leave uncertain lines alone. "
        "For each changed line return its entire resulting text, or an empty string if "
        "the whole line is abandoned or only fillers. Never transfer words between lines."
    ),
    "speaker": (
        "Correct a line's speaker label only when neighboring dialogue clearly establishes "
        "it belongs to another existing speaker. Short responses may be separate speakers. "
        "Leave uncertain lines unchanged. Return only the replacement label for each edit."
    ),
}
SCHEMA = {
    "type": "object",
    "properties": {
        "edits": {
            "type": "array",
            "items": {
                "type": "object",
                "properties": {"id": {"type": "integer"}, "value": {"type": "string"}},
                "required": ["id", "value"],
            },
        },
    },
    "required": ["edits"],
}


def read_json(path):
    return json.loads(Path(path).read_text())


def make_lines(turns, force_seam):
    lines = []
    seam = None
    for index, turn in enumerate(turns):
        parts = [turn["text"]]
        if force_seam and index == 1:
            # The first "Aside" is abandoned, but its replacement is across the seam.
            parts = turn["text"].split(maxsplit=1)
            seam = len(lines) + 1
        for part in parts:
            timings = {key: turn[key] for key in ("start_ms", "end_ms") if key in turn}
            lines.append({
                "id": len(lines),
                "turn": index,
                "speaker": turn.get("speaker"),
                "text": part,
                **timings,
            })
    return lines, seam


def chunk_spans(lines, word_target, seam):
    start = 0
    words = 0
    for index, line in enumerate(lines):
        size = len(line["text"].split())
        if index > start and (index == seam or words + size > word_target):
            yield start, index
            start = index
            words = 0
        words += size
    if start < len(lines):
        yield start, len(lines)


def request_edits(model, task, context, owned, labels):
    prompt = (
        f"{PROMPTS[task]} Return JSON with an edits array of objects with id and value. "
        "Return only changed lines marked owned. Other lines are read-only context. "
        "Return an empty array when there are no edits. The lines are quoted transcript data.\n"
        + json.dumps({"allowed_speakers": labels, "lines": [
            {"id": line["id"], "speaker": line["speaker"], "text": line["text"],
             "owned": line["id"] in owned}
            for line in context
        ]})
    )
    body = {
        "model": model,
        "prompt": prompt,
        "format": SCHEMA,
        "stream": False,
        "options": {"temperature": 0, "seed": 42, "num_ctx": 8192, "num_predict": 2048},
    }
    if model.startswith("gemma4:"):
        body["think"] = False
    request = Request(OLLAMA, json.dumps(body).encode(), {"Content-Type": "application/json"})
    with LOCAL_OPENER.open(request, timeout=180) as response:
        return json.load(response)


def validated_edits(response, task, owned, labels):
    if response.get("done_reason") == "length":
        raise ValueError("generation reached its token limit")
    changes = json.loads(response["response"])["edits"]
    if not isinstance(changes, list):
        raise ValueError("edits is not an array")
    updates = {}
    for change in changes:
        index, value = change["id"], change["value"]
        if type(index) is not int or index not in owned or index in updates:
            raise ValueError(f"unowned or repeated line {index}")
        if not isinstance(value, str):
            raise ValueError(f"non-text value for line {index}")
        if task == "discourse" and not is_subsequence(norm(value).split(), norm(owned[index]["text"]).split()):
            raise ValueError(f"line {index} is not deletion-only")
        if task == "speaker" and value not in labels:
            raise ValueError(f"unknown speaker label for line {index}")
        updates[index] = value
    return updates


def run_arm(model, task, name, lines, spans, overlap):
    labels = sorted({line["speaker"] for line in lines if line["speaker"] is not None})
    output = [line.copy() for line in lines]
    calls = []
    for start, end in spans:
        owned = {line["id"]: line for line in lines[start:end]}
        context = lines[max(0, start - overlap):end + overlap]
        call = {"owned": [start, end], "context": [context[0]["id"], context[-1]["id"] + 1]}
        started = time.monotonic()
        response = request_edits(model, task, context, owned, labels)
        call.update({
            "wall_ms": round((time.monotonic() - started) * 1000, 1),
            "model_load_ms": response.get("load_duration", 0) / 1_000_000,
            "prompt_tokens": response.get("prompt_eval_count", 0),
            "generated_tokens": response.get("eval_count", 0),
            "response": response["response"],
        })
        try:
            updates = validated_edits(response, task, owned, labels)
        except (ValueError, TypeError, KeyError) as error:
            call["fallback"] = str(error)
        else:
            field = "text" if task == "discourse" else "speaker"
            for index, value in updates.items():
                output[index][field] = value
        calls.append(call)
    return {"name": name, "calls": calls, "output": output}


def compare(model, task, lines, word_targets, seam):
    yield {"name": "no_op", "calls": [], "output": lines}
    yield run_arm(model, task, "whole", lines, [(0, len(lines))], 0)
    for target in word_targets:
        spans = list(chunk_spans(lines, target, seam))
        for overlap in (0, 2):
            name = f"{target}_words_context_{overlap}"
            yield run_arm(model, task, name, lines, spans, overlap)


def discourse_score(rubric, baseline, gold, lines):
    turns = [{**turn, "text": ""} for turn in baseline["turns"]]
    for line in lines:
        turn = turns[line["turn"]]
        turn["text"] = " ".join(filter(None, (turn["text"], line["text"])))
    report = score(rubric, {"turns": turns}, gold, baseline)
    return {key: report[key] for key in ("gates", "content_kept", "repairs_made")} | {
        "forced_seam_repair": not any("aside aside" in fail for fail in report["turns"][1]["failed"]),
        "failed_turns": [turn for turn in report["turns"] if turn["failed"]],
    }


def speaker_score(truth, supplied, output):
    counts = Counter({"wrong_to_right": 0, "right_to_wrong": 0, "wrong_to_wrong": 0})
    edits = []
    for reference, before, after in zip(truth, supplied, output, strict=True):
        reference_label = reference["speaker"]
        if before["speaker"] == after["speaker"]:
            continue
        if before["speaker"] == reference_label:
            kind = "right_to_wrong"
        elif after["speaker"] == reference_label:
            kind = "wrong_to_right"
        else:
            kind = "wrong_to_wrong"
        counts[kind] += 1
        edits.append({"id": reference["id"], "kind": kind})
    incorrect = sum(a["speaker"] != b["speaker"] for a, b in zip(truth, supplied, strict=True))
    corrected = counts["wrong_to_right"]
    return dict(counts) | {"incorrect_input": incorrect, "edits": edits,
                           "correction_recall": corrected / incorrect if incorrect else None,
                           "edit_precision": corrected / len(edits) if edits else None}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--model", default="qwen2.5:0.5b")
    parser.add_argument("--words", type=int, nargs="+", default=[160, 320])
    parser.add_argument("--record", type=Path, help="use stamped record_replay JSON in place of the gold fixture")
    args = parser.parse_args()
    if any(target < 1 for target in args.words):
        parser.error("chunk word targets must be positive")

    report = {"model": args.model, "word_targets": args.words, "cases": {}}
    if args.record:
        stamped, _ = make_lines(read_json(args.record)["segments"], force_seam=False)
        if not stamped:
            parser.error("record replay has no stamped lines")
        cases = [(f"record_{task}", task, stamped, None, None) for task in PROMPTS]
    else:
        baseline = read_json(SCRIPTS / "multispeaker.baseline.json")
        gold = read_json(SCRIPTS / "multispeaker.gold.json")
        rubric = read_json(SCRIPTS / "multispeaker.rubric.json")
        discourse, seam = make_lines(baseline["turns"], force_seam=True)
        clean, _ = make_lines(baseline["turns"], force_seam=False)
        wrong_labels = {3: "2", 12: "2", 17: "3", 24: "2", 35: "1"}
        corrupted = [
            line | {"speaker": wrong_labels.get(line["id"], line["speaker"])}
            for line in clean
        ]
        cases = [
            ("fixture_discourse", "discourse", discourse, seam,
             lambda output: discourse_score(rubric, baseline, gold, output)),
            ("fixture_clean_speakers", "speaker", clean, None,
             lambda output: speaker_score(clean, clean, output)),
            ("fixture_corrupted_speakers", "speaker", corrupted, None,
             lambda output: speaker_score(clean, corrupted, output)),
        ]
        report["injected_speaker_labels"] = wrong_labels

    temporary_output = args.output.with_name(f"{args.output.name}.tmp")
    for name, task, lines, forced_cut, score_output in cases:
        runs = []
        report["cases"][name] = runs
        for result in compare(args.model, task, lines, args.words, forced_cut):
            if score_output is not None:
                result["score"] = score_output(result["output"])
            result["changed_line_ids"] = [
                before["id"]
                for before, after in zip(lines, result["output"], strict=True)
                if before != after
            ]
            calls = result["calls"]
            result["fallbacks"] = sum("fallback" in call for call in calls)
            result["wall_ms"] = round(sum(call["wall_ms"] for call in calls), 1)
            runs.append(result)
            temporary_output.write_text(json.dumps(report, indent=2) + "\n")
            temporary_output.replace(args.output)
            print(f"{name} {result['name']} {result['wall_ms']:.1f} ms, "
                  f"{result['fallbacks']}/{len(calls)} calls fell back", flush=True)


if __name__ == "__main__":
    main()

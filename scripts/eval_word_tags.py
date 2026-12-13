"""Evaluate word-level removal suggestions on the multispeaker text fixture."""
import argparse
import json
import re
from pathlib import Path
from urllib.request import Request

from eval_transcript_chunks import LOCAL_OPENER, OLLAMA, SCRIPTS, read_json
from score_multispeaker import score


def tag(words, start, end, model):
    owned = words[start:end]
    prompt = (
        "Annotate a speech transcript. K = keep this word. X = delete this word "
        "(abandoned restart/stutter, or spoken filler: um uh like yeah mhm you know I mean). "
        "Keep deliberate emphasis, real Yes/No/Okay answers, and uncertain content words. "
        "Give one letter per target word. "
        "Example: we meet Tuesday sorry Thursday => KKXXK. "
        "Example: that sounds um very good => KKXK. "
        "Example: that sounds very very good => KKKKK.\n"
        f"Before: {' '.join(words[max(0,start-8):start])}\n"
        f"Target: {' '.join(owned)}\nAfter: {' '.join(words[end:end+8])}"
    )
    pattern = f"[KX]{{{len(owned)}}}"
    body = {"model": model, "prompt": prompt, "stream": False,
            "format": {"type": "string", "pattern": f"^{pattern}$"},
            "options": {"temperature": 0, "seed": 42, "num_predict": 32}}
    if model.startswith("gemma4:"):
        body["think"] = False
    with LOCAL_OPENER.open(Request(OLLAMA, json.dumps(body).encode(),
                                   {"Content-Type": "application/json"}), timeout=120) as response:
        result = json.load(response)
    try:
        mask = json.loads(result["response"])
    except ValueError:
        mask = None
    if isinstance(mask, str) and re.fullmatch(pattern, mask):
        return mask, False
    return "K" * len(owned), True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--model", default="qwen2.5:0.5b")
    args = parser.parse_args()
    base = read_json(SCRIPTS / "multispeaker.baseline.json")
    turns, suggestions = [], []
    calls = fallbacks = 0
    for turn in base["turns"]:
        words = turn["text"].split()
        kept = []
        for start in range(0, len(words), 8):
            end = min(start + 8, len(words))
            mask, fallback = tag(words, start, end, args.model)
            calls += 1
            fallbacks += fallback
            for index, label in enumerate(mask, start):
                if label == "X":
                    suggestions.append([turn["index"], index, words[index]])
                else:
                    kept.append(words[index])
        turns.append(turn | {"text": " ".join(kept)})
    result = score(read_json(SCRIPTS / "multispeaker.rubric.json"), {"turns": turns},
                   read_json(SCRIPTS / "multispeaker.gold.json"), base)
    summary = {key: result[key] for key in ("repairs_made", "content_kept", "gates")}
    summary.update(calls=calls, fallbacks=fallbacks, flagged=len(suggestions))
    args.output.write_text(json.dumps({"model": args.model, "summary": summary,
                                       "suggestions": suggestions}, indent=2))
    print(summary)


if __name__ == "__main__":
    main()

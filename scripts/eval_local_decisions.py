"""Small local-model decisions over fixed edit candidates. Run from the repo root."""
import argparse
import json
import re
import time
from pathlib import Path
from urllib.request import Request

from eval_transcript_chunks import LOCAL_OPENER, OLLAMA, SCRIPTS, read_json
from score_multispeaker import norm, score


def choose(model, question, options):
    body = {"model": model, "prompt": question, "stream": False,
            "format": {"type": "string", "enum": options},
            "options": {"temperature": 0, "seed": 42, "num_predict": 12}}
    if model.startswith("gemma4:"):
        body["think"] = False
    request = Request(OLLAMA, json.dumps(body).encode(), {"Content-Type": "application/json"})
    with LOCAL_OPENER.open(request, timeout=120) as response:
        result = json.load(response)
    answer = json.loads(result["response"])
    if answer not in options:
        raise ValueError(f"Unexpected answer {answer!r}")
    return answer


def repeats(words):
    index = 0
    while index < len(words):
        for size in range(min(4, (len(words) - index) // 2), 0, -1):
            first = words[index:index + size]
            second = words[index + size:index + 2 * size]
            if list(map(norm, first)) == list(map(norm, second)):
                yield index, size
                index += 2 * size
                break
        else:
            index += 1


# Spoken fillers / discourse markers — delete these in discourse cleanup.
# Real answers (yes/no/okay/right) are not fillers.
FILLERS = {"uh", "um", "mhm", "mm", "yeah", "like"}
FILLER_PHRASES = (("you", "know"), ("i", "mean"))


def allowed_repeat(words, index, size):
    phrase = norm(" ".join(words[index:index + size]))
    # Pure filler repeats can go; emphatic/answer repeats stay.
    if phrase in {"yes", "no", "right", "okay"}:
        return False
    if phrase in FILLERS or phrase in {"you know", "i mean"}:
        return True
    boundary = words[index + size - 1]
    if boundary.endswith(",") and (phrase in {"this", "i", "your"} or norm(boundary) in FILLERS):
        return True
    return not re.search(r"[^\w']$", boundary)


def is_filler_token(word):
    return norm(word) in FILLERS


def strip_filler_words(text):
    """Delete filler tokens and multi-word filler phrases; preserve other words."""
    words = text.split()
    out = []
    i = 0
    while i < len(words):
        pair = None
        if i + 1 < len(words):
            pair = (norm(words[i]), norm(words[i + 1]))
        if pair in FILLER_PHRASES:
            i += 2
            continue
        if is_filler_token(words[i]):
            i += 1
            continue
        out.append(words[i])
        i += 1
    return " ".join(out)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--model", default="qwen2.5:0.5b")
    args = parser.parse_args()
    base = read_json(SCRIPTS / "multispeaker.baseline.json")
    gold = read_json(SCRIPTS / "multispeaker.gold.json")
    rubric = read_json(SCRIPTS / "multispeaker.rubric.json")
    arms = {key: [] for key in ("model", "delete_all", "rule", "rule_and_model")}
    decisions = []
    start = time.monotonic()
    for turn in base["turns"]:
        words = turn["text"].split()
        drops = {key: set() for key in arms}
        for index, size in repeats(words):
            phrase = " ".join(words[index:index + size])
            excerpt = " ".join(words[max(0, index-6):index+2*size+6])
            answer = choose(args.model, f"Spoken excerpt: {excerpt}\nRepeated phrase: {phrase}\n"
                            "Is the first copy an accidental stutter or filler? DELETE for a stutter/filler. "
                            "KEEP for deliberate emphasis or a real yes/no/okay answer.", ["KEEP", "DELETE"])
            # A pause or sentence boundary between copies can carry emphasis.
            rule = allowed_repeat(words, index, size)
            decisions.append([turn["index"], phrase, answer, rule])
            for key, apply in (("model", answer == "DELETE"), ("delete_all", True),
                               ("rule", rule), ("rule_and_model", rule and answer == "DELETE")):
                if apply:
                    drops[key].update(range(index, index + size))
        for key in arms:
            # Always strip fillers after repeat decisions — fillers are in-scope deletions.
            repaired = " ".join(w for i, w in enumerate(words) if i not in drops[key])
            arms[key].append(turn | {"text": strip_filler_words(repaired)})
    report = {"model": args.model, "decisions": decisions, "arms": {}, "repair_seconds": time.monotonic()-start}
    for key, turns in arms.items():
        result = score(rubric, {"turns": turns}, gold, base)
        report["arms"][key] = {k: result[k] for k in ("gates", "repairs_made", "content_kept")}
    # Same five injected errors as the earlier speaker benchmark. Ask only on
    # short turns where a neighbor supplies a different existing label.
    for case, injections in (("clean", {}), ("corrupted", {3:"2",12:"2",17:"3",24:"2",35:"1"})):
        turns = [t | {"speaker": injections.get(t["index"], t["speaker"])} for t in base["turns"]]
        edits = []
        calls = 0
        for i, turn in enumerate(turns):
            if len(turn["text"].split()) > 8:
                continue
            window = turns[max(0,i-2):i+3]
            alternatives = sorted({t["speaker"] for t in window} - {turn["speaker"]})
            if not alternatives:
                continue
            prompt = "\n".join(f"{'TARGET' if t['index']==i else 'Context'} speaker {t['speaker']}: {t['text'][:120]}" for t in window)
            answer = choose(args.model, prompt + "\nWho said TARGET? Return KEEP unless the dialogue clearly identifies a different speaker.",
                            ["KEEP", *alternatives])
            calls += 1
            if answer != "KEEP":
                edits.append([i, turn["speaker"], answer, base["turns"][i]["speaker"]])
        report[case] = {"calls":calls, "edits":edits, "fixed":sum(a==g for _,_,a,g in edits),
                        "damaged":sum(b==g for _,b,_,g in edits)}
    args.output.write_text(json.dumps(report, indent=2))
    print(json.dumps({k:v for k,v in report.items() if k not in ("decisions",)},indent=2))


if __name__ == "__main__":
    main()

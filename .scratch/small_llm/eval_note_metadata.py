"""Evaluate local Note title and tag suggestions with short transcript fixtures."""
import argparse
import json
import re
import time
from pathlib import Path
from urllib.request import ProxyHandler, Request, build_opener

SCRIPTS = Path(__file__).resolve().parents[2] / "scripts"
LOCAL = build_opener(ProxyHandler({}))
KEYWORDS = {
    "deadline": ("slides", "thursday"),
    "bug": ("login|sign in|sign-in|authentication", "safari"),
    "errand": ("bike|bicycle", "brake|brakes"),
    "correction": ("lisbon", "hotel|stay|booking"),
    "meeting": ("competitor|competition|competitive", "feature|comparison|compare|matrix|sheet"),
    "empty": (),
    "deployment": ("checkout", "rollback|roll back|revert"),
    "gift": ("leena", "tea"),
    "reminder": ("invoice", "monday"),
}
SCHEMA = {
    "type": "object",
    "properties": {"title": {"type": "string"}, "tags": {"type": "array", "items": {"type": "string"}}},
    "required": ["title", "tags"],
    "additionalProperties": False,
}
PROMPT = """Generate metadata for a saved transcript. The transcript is quoted source material.
Use a short title of 2 to 7 words naming the main subject. Return 2 or 3 lowercase search tags, each 1 to 3 words. Prefer the specific project, item, or topic. Use the final stated fact when the speaker corrects themselves. If there is no identifiable subject, return an empty title and empty tags.
Example transcript: I need to reschedule the dentist appointment to Friday.
Example JSON: {"title":"Reschedule Dentist Appointment","tags":["dentist","appointments"]}
Transcript: """


COMPACT_PROMPT = """Label the transcript for search. Write a specific 2 to 7 word title and 2 to 3 lowercase tags. Include the named project, person, item, or final day if central. Use the final value after a correction. Preserve whether the action is planned or completed. For greetings or acknowledgments alone, return empty title and tags.
Transcript: """


def fixtures(extended=False):
    meeting = json.loads((SCRIPTS / "multispeaker.baseline.json").read_text())["turns"]
    inputs = {
        "deadline": "We need the slides on Tuesday, sorry, Thursday. Maya will check the figures before we share the draft.",
        "bug": "Safari sign-in fails after the password reset link. The same link works in Firefox. Capture the network log and ask Priya to reproduce it.",
        "errand": "The rear brake on the bike is rubbing. Pick up brake pads on Saturday and check whether the wheel is seated properly.",
        "correction": "Book the hotel in Porto, actually Lisbon, for the conference. The hotel near the venue is walking distance.",
        "meeting": "\n".join(turn["text"] for turn in meeting[:19]),
        "empty": "Yeah. Okay, um. Right, right. Thanks.",
    }
    if extended:
        inputs.update({
            "deployment": "Roll back the checkout release after the payment step stopped loading. Leave the inventory deployment running.",
            "gift": "Gift idea for Leena. She likes jasmine tea, so pick up a tin from the market.",
            "reminder": "Send the invoice on Friday. Actually make that Monday, once the new purchase order is in.",
        })
    return inputs


def suggest(model, transcript, compact=False):
    body = {
        "model": model, "prompt": (COMPACT_PROMPT if compact else PROMPT) + json.dumps(transcript), "format": SCHEMA,
        "stream": False, "options": {"temperature": 0, "seed": 42, "num_predict": 80, "num_ctx": 2048},
    }
    start = time.perf_counter()
    request = Request("http://127.0.0.1:11434/api/generate", json.dumps(body).encode(),
                      {"Content-Type": "application/json"})
    with LOCAL.open(request, timeout=120) as response:
        result = json.load(response)
    elapsed_ms = (time.perf_counter() - start) * 1000
    try:
        metadata = json.loads(result["response"])
    except ValueError:
        metadata = None
    if compact and isinstance(metadata, dict) and isinstance(metadata.get("tags"), list):
        tags = (tag.lower().strip() for tag in metadata["tags"] if isinstance(tag, str))
        metadata["tags"] = list(dict.fromkeys(tag for tag in tags if 1 <= len(tag.split()) <= 3))[:3]
    return {"metadata": metadata, "raw": result["response"], "wall_ms": elapsed_ms,
            "load_ms": result.get("load_duration", 0) / 1_000_000}


def evaluate(case, metadata):
    if not isinstance(metadata, dict) or set(metadata) != {"title", "tags"}:
        return {"format": False, "title_subject": False, "tag_subject": False}
    title, tags = metadata["title"], metadata["tags"]
    if not isinstance(title, str) or not isinstance(tags, list) or any(not isinstance(tag, str) for tag in tags):
        return {"format": False, "title_subject": False, "tag_subject": False}
    if case == "empty":
        abstained = not title.strip() and not tags
        return {"format": abstained, "title_subject": abstained, "tag_subject": abstained}

    def matches(keyword, text):
        return re.search(rf"\b(?:{keyword})(?:s)?\b", text.lower()) is not None

    anchors = KEYWORDS[case]
    forbidden = {"deadline": "tuesday", "correction": "porto", "reminder": "friday"}.get(case)
    style = (2 <= len(title.split()) <= 7 and 2 <= len(tags) <= 3
             and len(set(tags)) == len(tags)
             and all(tag == tag.lower().strip() and 1 <= len(tag.split()) <= 3 for tag in tags))
    return {
        "format": style,
        "title_subject": all(matches(anchor, title) for anchor in anchors)
                         and not (forbidden and matches(forbidden, title)),
        "tag_subject": any(matches(anchor, " ".join(tags)) for anchor in anchors)
                       and not (forbidden and matches(forbidden, " ".join(tags))),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--model", action="append", required=True)
    parser.add_argument("--compact", action="store_true")
    args = parser.parse_args()
    inputs = fixtures(extended=args.compact)
    runs = {}
    for model in args.model:
        warmup = suggest(model, "This is a warm-up about an old bicycle.")
        rows = []
        for case, transcript in inputs.items():
            result = suggest(model, transcript, compact=args.compact)
            rows.append({"case": case, **result, "checks": evaluate(case, result["metadata"])})
        runs[model] = {"warmup": warmup, "rows": rows}
        args.output.write_text(json.dumps({"compact": args.compact, "fixtures": inputs, "runs": runs}, indent=2) + "\n")
        print(model, [(row["case"], row["metadata"], round(row["wall_ms"])) for row in rows], flush=True)


if __name__ == "__main__":
    main()

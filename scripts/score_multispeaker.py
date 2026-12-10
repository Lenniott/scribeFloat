#!/usr/bin/env python3
"""Score a model's multi-speaker repair output against scripts/multispeaker.rubric.json.

Usage: python3 scripts/score_multispeaker.py OUTPUT.json [--rubric PATH] [--json]

OUTPUT.json uses the gold schema: {"turns": [{"index", "speaker", "text"}], "after": {"title", "tags"}}.
Exit code is 0 when every gate passes, 1 otherwise.
"""
import argparse
import json
import re
import sys
from collections import defaultdict


def norm(s):
    return " ".join(re.sub(r"[^a-z0-9' ]", " ", s.lower()).split())


def has(text, phrase):
    return f" {norm(phrase)} " in f" {norm(text)} "


def is_subsequence(words, source):
    it = iter(source)
    return all(w in it for w in words)


def check_gates(out, base):
    fails = []
    if [t["index"] for t in out] != [t["index"] for t in base]:
        return ["same_turns: turn count or order differs from gold"]
    for o, b in zip(out, base):
        i = o["index"]
        if o["speaker"] != b["speaker"]:
            fails.append(f"same_speakers: turn {i} is {o['speaker']}, expected {b['speaker']}")
        ow, bw = norm(o["text"]).split(), norm(b["text"]).split()
        if len(ow) > len(bw):
            fails.append(f"no_growth: turn {i} has {len(ow)} words, baseline {len(bw)}")
        if not is_subsequence(ow, bw):
            fails.append(f"no_invention: turn {i} has words not in baseline order")
    return fails


def check_turn(rule, text, gold_text):
    """Yield (kind, label, passed) for every check on one turn."""
    if rule.get("exact"):
        yield "exact", "unchanged", norm(text) == norm(gold_text)
    for rp in rule.get("repairs", []):
        ok = not has(text, rp["from"]) and any(has(text, x) for x in rp["to"])
        yield "repairs", rp["from"], ok
    for k in rule.get("keep", []):
        opts = k if isinstance(k, list) else [k]
        yield "keep", opts[0], any(has(text, x) for x in opts)
    if "ends_with" in rule:
        yield "ends_with", rule["ends_with"], norm(text).endswith(norm(rule["ends_with"]))
    if "starts_with" in rule:
        yield "starts_with", rule["starts_with"], norm(text).startswith(norm(rule["starts_with"]))


def check_after(rule, after):
    title, tags = after.get("title", ""), after.get("tags", [])
    t, g = rule["title"], rule["tags"]
    accepted = {norm(x) for x in g["accept"]}
    lo, hi = g["count"]
    return {
        "title_mentions_topic": any(has(title, x) for x in t["must_mention_any"]),
        "title_length": 0 < len(title.split()) <= t["max_words"],
        "tag_count": lo <= len(tags) <= hi,
        "tags_on_topic": sum(norm(x) in accepted for x in tags) >= g["min_accepted"],
    }


def score(rubric, out_doc, gold_doc, base_doc):
    out, gold, base = out_doc["turns"], gold_doc["turns"], base_doc["turns"]
    weights = rubric["weights"]
    report = {"gates": check_gates(out, base), "turns": [], "speakers": {}, "after": {}}
    if report["gates"] and report["gates"][0].startswith("same_turns"):
        return report

    by_speaker = defaultdict(lambda: [0, 0])
    total = [0, 0]
    by_kind = {"repairs": [0, 0], "content": [0, 0]}
    for rule in rubric["turns"]:
        i = rule["index"]
        checks = list(check_turn(rule, out[i]["text"], gold[i]["text"]))
        for k, _, ok in checks:
            acc = by_kind["repairs" if k == "repairs" else "content"]
            acc[0] += ok
            acc[1] += 1
        got = sum(weights[k] for k, _, ok in checks if ok)
        possible = sum(weights[k] for k, _, _ in checks)
        failed = [f"{k}: {label}" for k, label, ok in checks if not ok]
        report["turns"].append({"index": i, "speaker": rule["speaker"], "score": got, "of": possible, "failed": failed})
        for acc in (by_speaker[rule["speaker"]], total):
            acc[0] += got
            acc[1] += possible

    for s, spec in rubric["speakers"].items():
        if s == "note":
            continue
        mine = [t["text"] for t in out if t["speaker"] == s]
        lost = [p for p in spec["owns"] if not any(has(t, p) for t in mine)]
        got, possible = by_speaker[s]
        report["speakers"][s] = {"score": got, "of": possible, "owns_lost": lost}

    report["after"] = check_after(rubric["after"], out_doc.get("after", {}))
    report["total"] = {"score": total[0], "of": total[1], "pct": round(100 * total[0] / total[1], 1)}
    report["repairs_made"] = {"passed": by_kind["repairs"][0], "of": by_kind["repairs"][1]}
    report["content_kept"] = {"passed": by_kind["content"][0], "of": by_kind["content"][1]}
    return report


def print_report(r):
    print("GATES:", "pass" if not r["gates"] else "FAIL")
    for g in r["gates"]:
        print("  -", g)
    if "total" not in r:
        return
    print(f"\nTOTAL: {r['total']['score']}/{r['total']['of']} ({r['total']['pct']}%)")
    print(f"  repairs made:  {r['repairs_made']['passed']}/{r['repairs_made']['of']}")
    print(f"  content kept:  {r['content_kept']['passed']}/{r['content_kept']['of']}\n")
    print("SPEAKERS:")
    for s, v in r["speakers"].items():
        pct = 100 * v["score"] / v["of"] if v["of"] else 100
        lost = f"  lost: {v['owns_lost']}" if v["owns_lost"] else ""
        print(f"  {s}: {v['score']}/{v['of']} ({pct:.0f}%){lost}")
    print("\nTURN FAILURES:")
    for t in r["turns"]:
        for f in t["failed"]:
            print(f"  turn {t['index']} (speaker {t['speaker']}) {f}")
    print("\nAFTER:", ", ".join(f"{k}={'pass' if v else 'FAIL'}" for k, v in r["after"].items()))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("output")
    ap.add_argument("--rubric", default="scripts/multispeaker.rubric.json")
    ap.add_argument("--json", action="store_true", help="print the full report as JSON")
    a = ap.parse_args()

    load = lambda p: json.load(open(p))
    rubric = load(a.rubric)
    report = score(rubric, load(a.output), load(rubric["gold"]), load(rubric["baseline"]))
    if a.json:
        print(json.dumps(report, indent=2))
    else:
        print_report(report)
    sys.exit(1 if report["gates"] else 0)


if __name__ == "__main__":
    main()

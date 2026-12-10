#!/usr/bin/env python3
"""Score diarization ranges against scripts/multispeaker.baseline.json turns.

For each baseline turn with duration > 0, pick the diarization speaker with
max time-overlap (same idea as speaker_align.rs). Then find the best
permutation of model slots → baseline speaker ids and report accuracy.
"""
from __future__ import annotations

import itertools
import json
import sys
from collections import Counter, defaultdict
from pathlib import Path


def load_baseline(path: Path):
    doc = json.loads(path.read_text())
    turns = []
    for t in doc["turns"]:
        start, end = int(t["start_ms"]), int(t["end_ms"])
        if end <= start:
            continue  # zero-length backchannels can't be aligned by overlap
        turns.append(
            {
                "index": t["index"],
                "speaker": str(t["speaker"]),
                "start_ms": start,
                "end_ms": end,
                "text": t["text"],
            }
        )
    return turns


def assign_turns(turns, ranges):
    """Return list of (turn, predicted_speaker_id|None)."""
    out = []
    for turn in turns:
        best_id, best_ov = None, 0
        for r in ranges:
            ov = max(0, min(turn["end_ms"], r["end_ms"]) - max(turn["start_ms"], r["start_ms"]))
            if ov > best_ov:
                best_ov, best_id = ov, int(r["speaker_id"])
        out.append((turn, best_id if best_ov > 0 else None))
    return out


def best_mapping(pairs):
    """Hungarian-lite via brute force: baseline speakers are few (≤8)."""
    base_ids = sorted({t["speaker"] for t, _ in pairs})
    pred_ids = sorted({p for _, p in pairs if p is not None})
    if not pred_ids:
        return {}, 0, len(pairs)

    # Pad pred space so we can leave some baseline speakers unmapped.
    # Try all injections from base_ids onto pred_ids (or subsets).
    best_map, best_correct = {}, -1
    # Map each baseline speaker to a unique pred id when possible.
    n = len(base_ids)
    # If more baseline speakers than pred slots, allow many→one? No —
    # Sortformer/Nemotron slots are unique; under-count means some gold speakers
    # share a slot. Score that as forced collision: map multiple gold → same pred.
    if len(pred_ids) >= n:
        for perm in itertools.permutations(pred_ids, n):
            mapping = dict(zip(base_ids, perm))  # gold → pred
            correct = sum(1 for t, p in pairs if p is not None and mapping[t["speaker"]] == p)
            if correct > best_correct:
                best_correct, best_map = correct, mapping
    else:
        # Too few model slots: assign each gold speaker a pred slot (with replacement
        # only after all slots used — actually allow any function gold→pred).
        for combo in itertools.product(pred_ids, repeat=n):
            mapping = dict(zip(base_ids, combo))
            correct = sum(1 for t, p in pairs if p is not None and mapping[t["speaker"]] == p)
            if correct > best_correct:
                best_correct, best_map = correct, mapping
    return best_map, best_correct, len(pairs)


def invert(mapping):
    return {v: k for k, v in mapping.items()}


def report(name, path, turns):
    doc = json.loads(Path(path).read_text())
    ranges = doc["ranges"]
    pairs = assign_turns(turns, ranges)
    mapping, correct, total = best_mapping(pairs)
    pred_to_gold = invert(mapping)
    unlabeled = sum(1 for _, p in pairs if p is None)
    model_speakers = sorted({r["speaker_id"] for r in ranges})
    gold_speakers = sorted({t["speaker"] for t in turns})

    # Per-gold-speaker recall under best mapping
    per = defaultdict(lambda: {"ok": 0, "n": 0})
    rows = []
    for t, p in pairs:
        per[t["speaker"]]["n"] += 1
        mapped = mapping.get(t["speaker"])
        ok = p is not None and p == mapped
        if ok:
            per[t["speaker"]]["ok"] += 1
        rows.append(
            {
                "index": t["index"],
                "gold": t["speaker"],
                "pred": p,
                "mapped_pred": mapped,
                "ok": ok,
                "start_ms": t["start_ms"],
                "end_ms": t["end_ms"],
                "text": t["text"][:70],
            }
        )

    print(f"\n=== {name} ===")
    print(f"ranges: {len(ranges)}  model_slots_used: {model_speakers}")
    print(f"baseline turns scored: {total} (skipped zero-duration)")
    print(f"gold speakers: {gold_speakers}")
    print(f"best gold→pred map: {mapping}")
    print(f"turn accuracy: {correct}/{total} = {correct / total:.1%}")
    print(f"unlabeled turns: {unlabeled}")
    print("per-speaker:")
    for sp in gold_speakers:
        s = per[sp]
        rate = s["ok"] / s["n"] if s["n"] else 0
        print(f"  speaker {sp}: {s['ok']}/{s['n']} = {rate:.1%}")
    misses = [r for r in rows if not r["ok"]]
    if misses:
        print(f"misses ({len(misses)}):")
        for r in misses[:12]:
            print(
                f"  turn {r['index']:>2} gold={r['gold']} pred={r['pred']} "
                f"want_pred={r['mapped_pred']}  {r['text']!r}"
            )
        if len(misses) > 12:
            print(f"  ... +{len(misses) - 12} more")
    return {
        "name": name,
        "accuracy": correct / total if total else 0,
        "correct": correct,
        "total": total,
        "slots": model_speakers,
        "mapping": mapping,
        "unlabeled": unlabeled,
    }


def main():
    root = Path(__file__).resolve().parents[2]
    baseline = root / "scripts" / "multispeaker.baseline.json"
    turns = load_baseline(baseline)
    results = []
    for name, path in zip(sys.argv[1::2], sys.argv[2::2]):
        results.append(report(name, path, turns))
    if len(results) >= 2:
        print("\n=== summary ===")
        for r in results:
            print(
                f"{r['name']}: {r['correct']}/{r['total']} ({r['accuracy']:.1%}) "
                f"slots={r['slots']}"
            )


if __name__ == "__main__":
    if len(sys.argv) < 3 or len(sys.argv) % 2 == 0:
        print(
            "usage: score_vs_baseline.py <name> <ranges.json> [<name> <ranges.json> ...]",
            file=sys.stderr,
        )
        sys.exit(2)
    main()
"""Compare title-only and described tag vectors on a small labeled fixture."""
import argparse
import json
import random
import sqlite3
import statistics
import time
from pathlib import Path

import numpy as np
import onnxruntime as ort
from tokenizers import Tokenizer

TAGS = {
    "Mental health": "Psychological wellbeing, mood, anxiety, low mood, stress, counseling, and emotional coping.",
    "Personal development": "Building habits, goals, skills, confidence, and self-improvement through practice or reflection.",
    "ADHD assessment": "A clinical appointment evaluating attention, executive functioning, impulsivity and history, with diagnosis or care discussion.",
    "Sleep health": "Sleep quality, daytime sleepiness, insomnia, sleep disorders, and sleep routines.",
    "Work planning": "Organizing projects, team responsibilities, deadlines, delivery milestones, and work priorities.",
    "Software engineering": "Implementing software, debugging defects, code review, releases, and system behavior.",
    "Relationships": "Communication, conflict, boundaries, and connection with a partner, family, or friends.",
    "Fitness": "Exercise, strength training, movement goals, physical conditioning, and recovery after workouts.",
    "Personal finance": "Budgeting, saving, debt, household expenses, income, and spending decisions.",
}
CASES = [
    ("Mental health", "After a panic attack on the train I called my therapist. We talked about why I've been avoiding trips."),
    ("Mental health", "Mornings have been hard and nothing feels enjoyable. My counselor and I discussed ways to get support."),
    ("Personal development", "I want to become a better listener. I'll practice asking one follow-up question before giving advice and review how it went each week."),
    ("Personal development", "I'm working on a morning reading habit. Two pages before checking my phone, then increase it after a month."),
    ("Sleep health", "I keep waking at three and can't get back to sleep. I tracked my bedtime and naps to show the sleep clinic."),
    ("Work planning", "We need the design review before the end of the sprint. Maya owns the handoff and I'll update the milestone."),
    ("Software engineering", "The new checkout endpoint returns 500 if the cart is empty. Add a regression test and patch the handler."),
    ("Relationships", "My partner and I keep talking past each other about weekend plans. We agreed to ask before committing the other person."),
    ("Fitness", "Three sets of squats felt fine, but the last interval was too fast. Keep the same weight next week."),
    ("Personal finance", "Move part of each paycheck into savings and pay the credit card before the statement is due."),
]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model-dir", type=Path, required=True)
    parser.add_argument("--snapshot-dir", type=Path, required=True)
    args = parser.parse_args()
    reference = json.loads((args.snapshot_dir / "longest-transcript-timing.json").read_text())
    snapshot = (args.snapshot_dir / "notes.sqlite").resolve()
    with sqlite3.connect(snapshot.as_uri() + "?mode=ro", uri=True) as db:
        payload, = db.execute("SELECT record FROM notes WHERE id = ?", (reference["note_id"],)).fetchone()
    note = json.loads(payload)
    transcript = " ".join(segment["text"] for segment in note["segments"])

    started = time.perf_counter()
    tokenizer = Tokenizer.from_file(str(args.model_dir / "tokenizer.json"))
    tokens = tokenizer.encode(transcript, add_special_tokens=False).ids
    tokenizer.enable_truncation(max_length=512)
    tokenizer.enable_padding()
    options = ort.SessionOptions()
    options.intra_op_num_threads = 2
    session = ort.InferenceSession(str(args.model_dir / "model_optimized.onnx"),
                                   sess_options=options, providers=["CPUExecutionProvider"])
    fields = {item.name for item in session.get_inputs()}
    load_ms = (time.perf_counter() - started) * 1000

    def embed(texts):
        encoded = tokenizer.encode_batch(texts)
        inputs = {name: np.array([getattr(item, attribute) for item in encoded], dtype=np.int64)
                  for name, attribute in (("input_ids", "ids"), ("attention_mask", "attention_mask"),
                                          ("token_type_ids", "type_ids")) if name in fields}
        vectors = session.run(None, inputs)[0]
        if vectors.ndim == 3:
            vectors = vectors[:, 0, :]
        return vectors / np.linalg.norm(vectors, axis=1, keepdims=True)

    tag_names = list(TAGS)
    tag_vectors = {
        "names": embed(tag_names),
        "descriptions": embed([f"{tag}. {description}" for tag, description in TAGS.items()]),
    }
    runs = [(f"fixture-{i}", expected, [text]) for i, (expected, text) in enumerate(CASES, 1)]
    for seed in (42, 43, 44):
        rng = random.Random(seed)
        excerpts = []
        for third in range(3):
            left = third * len(tokens) // 3
            right = (third + 1) * len(tokens) // 3
            first = rng.randrange(left, right - 300 + 1)
            excerpts.append(tokenizer.decode(tokens[first:first + 300]))
        runs.append((f"longest-{seed}", "ADHD assessment", excerpts))
    results = []
    for case, expected, excerpts in runs:
        timings = []
        for _ in range(5):
            start = time.perf_counter()
            note_vectors = embed(excerpts)
            rankings = {}
            for variant, vectors in tag_vectors.items():
                scores = (note_vectors @ vectors.T).mean(axis=0)
                rankings[variant] = sorted(zip(tag_names, scores.tolist()),
                                           key=lambda pair: pair[1], reverse=True)
            timings.append((time.perf_counter() - start) * 1000)
        results.append({"case": case, "expected": expected, "rankings": rankings,
                        "median_ms": statistics.median(timings)})
    output = args.snapshot_dir / "tag-vector-results.json"
    output.write_text(json.dumps({"tags": TAGS, "fixtures": CASES, "load_ms": load_ms,
                                  "results": results}, indent=2) + "\n")
    for row in results:
        print(row["case"], row["expected"], round(row["median_ms"], 1),
              {name:[tag for tag, _ in ranks[:3]] for name, ranks in row["rankings"].items()})
    print("load_ms", round(load_ms))


if __name__ == "__main__":
    main()

# Multi-speaker eval (discourse repair)

Test set for the small-LLM discourse-repair job on a real 5-speaker meeting. Serves the `gold-eval` todo in [`thoughts.md`](thoughts.md) for Record, and gives `speaker-eval` a no-op control.

## Files

| File | Role |
|---|---|
| `scripts/multispeaker.wav` | Source audio (~4.4 min, 5 speakers) |
| `scripts/multispeaker.baseline.json` | Gemini transcript. Words and speakers as returned. Model **input**. |
| `scripts/multispeaker.gold.json` | Expected repair output. 37 turns, 17 edited, all deletion-only from baseline. |
| `scripts/multispeaker.rubric.json` | Per-turn, per-speaker and title/tags checks, plus weights. |
| `scripts/score_multispeaker.py` | Scorer. Reads the rubric; compares model output to gold and baseline. |

## Gold rule

- Delete only the abandoned words of a stutter or restart in the same turn; keep the speaker's later attempt.
- Never delete fillers (`um`, `uh`, `like`, `you know`, `I mean`, `yeah`, `mhm`), even inside a restart.
- Keep emphatic repeats (`for sure, for sure`), rough grammar (`we're just use`, `a accurate`) and unfinished endings.
- Speakers, turn boundaries and timings never change.
- Compare case- and punctuation-insensitively.

## Run

```bash
python3 scripts/score_multispeaker.py path/to/model_output.json         # readable report
python3 scripts/score_multispeaker.py path/to/model_output.json --json  # full report
```

Output uses the gold schema (`turns[].index/speaker/text`, `after.title/tags`). Exit 1 if any gate fails.

## Reading a result

Read in this order. Do **not** rank models on the total alone: a do-nothing model scores 89.3% because content checks carry 3x weight.

1. **Gates** must pass: same turns, same speakers, no invented words, no turn longer than baseline. A fail means the model is not safe for Record, whatever its score.
2. **Content kept** must be 61/61. Anything less is lost meaning ("pretty but wrong").
3. **Repairs made** (out of 22) is what separates candidates.
4. Per-speaker scores and `owns_lost` show whose words a model drops.

Reference runs:

| Input | Gates | Total | Repairs | Content |
|---|---|---|---|---|
| Gold | pass | 100% | 22/22 | 61/61 |
| Baseline (no-op) | pass | 89.3% | 0/22 | 61/61 |

## Decisions

- **Weights:** keep, exact, ends_with and starts_with = 3; repairs = 1. Losing content is worse than leaving a stutter.
- **Fillers strict:** dropping a filler fails that repair.
- **Speaker labels here are treated as correct.** The speaker-repair pass should be a no-op on this file; any relabel is a false positive.

## Accept-either cases

The rubric accepts both readings for these turns; tighten them only if the rule changes:

- Turn 1: `opportunity that um I think` (keep `that` or not)
- Turn 14: `we tier them. That's when we tier them` (first clause optional)
- Turn 19: `if they are not applicable` or `if they're not applicable`

## Open

- Turns 3 and 15 have zero duration, and turn 3 sits inside turn 2's time range. This doesn't matter for text scoring; fix it before timing-based diarization scoring.
- `speaker-eval` still needs a clip where Sortformer mis-cuts turns. This file only checks that speaker repair leaves correct labels alone.
- No monologue gold yet. `thoughts.md` points at `.scratch/formatter-llm/research/sample-discourse-repair.md`, which isn't in the repo; `scripts/test_cleanup_audio.wav` has no transcript or rubric.

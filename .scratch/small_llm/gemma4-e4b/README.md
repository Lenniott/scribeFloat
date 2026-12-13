# Gemma 4 E4B local transcript benchmarks

Installed Ollama model `gemma4:e4b` (ID `eb2177adf764`), thinking disabled. The replay tests reuse the same frozen Whisper and Nemotron-3 output as the Qwen run. Times cover text processing on this machine.

**Historical note:** The repair/content counts below (e.g. `22` repairs, `61` content) were scored under an older gold that **kept** fillers. Current gold deletes fillers too (`scripts/multispeaker.gold.json` / rubric). Re-run before citing these numbers.

## Five short cleanups

| Method | Matches in each of three runs | Median per excerpt | Median time for all five |
|---|---|---:|---:|
| repeat rule | 3/5, 3/5, 3/5 | 0.33 ms | 0.003 s |
| direct cleanup | 2/5, 2/5, 2/5 | 1110.18 ms | 5.835 s |
| example-led cleanup | 1/5, 1/5, 1/5 | 1211.29 ms | 6.546 s |
| quote one deletion | 1/5, 1/5, 1/5 | 968.32 ms | 4.535 s |
| choose rule edit | 3/5, 3/5, 3/5 | 982.22 ms | 3.142 s |

## Local decisions and word tags

- model: 2/22 repairs, 61/61 content checks.
- delete_all: 7/22 repairs, 60/61 content checks.
- rule: 7/22 repairs, 61/61 content checks.
- rule_and_model: 2/22 repairs, 61/61 content checks.
- Candidate-decision sweep: 11.86 s. Speaker decisions corrected 0/5 injected errors and damaged 1 clean labels on the clean fixture.
- Word tags: 120 windows, 0 fallbacks, 453 flagged words, 0/22 repairs and 10/61 content checks.

## Scored meeting text

| Job | Input | Quality or accepted edits | Fallback calls | Time |
|---|---|---|---:|---:|
| fixture_discourse | no_op | 0/22 repairs, 61/61 content | 0/0 | 0.00 s |
| fixture_discourse | whole | 1/22 repairs, 56/61 content | 0/1 | 52.91 s |
| fixture_discourse | 160_words_context_0 | 3/22 repairs, 56/61 content | 0/7 | 41.37 s |
| fixture_discourse | 160_words_context_2 | 2/22 repairs, 56/61 content | 2/7 | 58.34 s |
| fixture_discourse | 320_words_context_0 | 2/22 repairs, 57/61 content | 0/4 | 44.09 s |
| fixture_discourse | 320_words_context_2 | 0/22 repairs, 59/61 content | 2/4 | 64.89 s |
| fixture_clean_speakers | no_op | 0 corrected, 0 damaged, 0 wrong-to-wrong | 0/0 | 0.00 s |
| fixture_clean_speakers | whole | 0 corrected, 1 damaged, 0 wrong-to-wrong | 0/1 | 23.90 s |
| fixture_clean_speakers | 160_words_context_0 | 0 corrected, 1 damaged, 0 wrong-to-wrong | 0/6 | 37.77 s |
| fixture_clean_speakers | 160_words_context_2 | 0 corrected, 3 damaged, 0 wrong-to-wrong | 1/6 | 52.72 s |
| fixture_clean_speakers | 320_words_context_0 | 0 corrected, 3 damaged, 0 wrong-to-wrong | 0/3 | 28.06 s |
| fixture_clean_speakers | 320_words_context_2 | 0 corrected, 0 damaged, 0 wrong-to-wrong | 3/3 | 36.31 s |
| fixture_corrupted_speakers | no_op | 0 corrected, 0 damaged, 0 wrong-to-wrong | 0/0 | 0.00 s |
| fixture_corrupted_speakers | whole | 0 corrected, 0 damaged, 1 wrong-to-wrong | 0/1 | 20.63 s |
| fixture_corrupted_speakers | 160_words_context_0 | 0 corrected, 1 damaged, 0 wrong-to-wrong | 0/6 | 27.16 s |
| fixture_corrupted_speakers | 160_words_context_2 | 0 corrected, 0 damaged, 3 wrong-to-wrong | 1/6 | 52.59 s |
| fixture_corrupted_speakers | 320_words_context_0 | 0 corrected, 2 damaged, 1 wrong-to-wrong | 0/3 | 24.89 s |
| fixture_corrupted_speakers | 320_words_context_2 | 0 corrected, 0 damaged, 0 wrong-to-wrong | 3/3 | 25.60 s |

## 45-second stamped replay

| Job | Input | Quality or accepted edits | Fallback calls | Time |
|---|---|---|---:|---:|
| record_discourse | no_op | 0 changed lines (unscored) | 0/0 | 0.00 s |
| record_discourse | whole | 3 changed lines (unscored) | 0/1 | 10.42 s |
| record_discourse | 48_words_context_0 | 4 changed lines (unscored) | 0/3 | 15.10 s |
| record_discourse | 48_words_context_2 | 3 changed lines (unscored) | 1/3 | 18.37 s |
| record_speaker | no_op | 0 changed lines (unscored) | 0/0 | 0.00 s |
| record_speaker | whole | 0 changed lines (unscored) | 0/1 | 6.80 s |
| record_speaker | 48_words_context_0 | 0 changed lines (unscored) | 0/3 | 6.90 s |
| record_speaker | 48_words_context_2 | 0 changed lines (unscored) | 0/3 | 11.99 s |

## Full stamped replay

| Job | Input | Quality or accepted edits | Fallback calls | Time |
|---|---|---|---:|---:|
| record_discourse | no_op | 0 changed lines (unscored) | 0/0 | 0.00 s |
| record_discourse | whole | 11 changed lines (unscored) | 0/1 | 51.17 s |
| record_discourse | 320_words_context_0 | 7 changed lines (unscored) | 1/3 | 68.05 s |
| record_discourse | 320_words_context_2 | 6 changed lines (unscored) | 2/3 | 48.68 s |
| record_speaker | no_op | 0 changed lines (unscored) | 0/0 | 0.00 s |
| record_speaker | whole | 1 changed lines (unscored) | 0/1 | 26.45 s |
| record_speaker | 320_words_context_0 | 2 changed lines (unscored) | 0/3 | 58.12 s |
| record_speaker | 320_words_context_2 | 1 changed lines (unscored) | 2/3 | 63.54 s |

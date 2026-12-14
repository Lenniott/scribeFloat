# Regex cleanup evaluation

The harness splits transcript turns into chunks of up to 400 characters and scores deletion strategies against the multispeaker fixture. Deterministic arms cover repeated words and spoken fillers. Optional local-model arms propose literal or regex deletions with fail-open checks.

Run the offline arms from the repository root.

```bash
python3 -B .scratch/small_llm/regex_chunk_cleanup.py /tmp/regex-eval.json --skip-llm
```

The gold fixture removes spoken fillers and abandoned restarts while preserving emphatic repeats and genuine replies. The experiment found that static cleanup covers simple repeats and fillers. Semantic corrections and abandoned intent need context. Treat regex as preprocessing for those simple cases. The app can continue to use its existing cleanup path.

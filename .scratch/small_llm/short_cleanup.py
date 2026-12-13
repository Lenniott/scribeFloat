"""Run from repo root: python3 -B .scratch/small_llm/short_cleanup.py OUTPUT.json"""
import argparse
import json
import sys
import time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from eval_local_decisions import allowed_repeat, repeats, strip_filler_words
from eval_transcript_chunks import LOCAL_OPENER, OLLAMA, Request
from score_multispeaker import norm

parser = argparse.ArgumentParser()
parser.add_argument("output", type=Path)
parser.add_argument("--model", default="qwen2.5:0.5b")
args = parser.parse_args()

turns = json.loads(Path("scripts/multispeaker.baseline.json").read_text())["turns"]
cases = [
    ("repeat", turns[0]["text"], "cleaned and just, sit on them and it'll be great."),
    ("question", turns[21]["text"], "Okay. And do we need to add a line item for GitLab as well? Because I think that's missing over here."),
    ("emphasis", turns[27]["text"], "for sure, for sure."),
    ("restart", turns[6]["text"], "I thought we were going to be using those competitors to compare against. So I just wanted your input because I saw"),
    ("correction", "We need the slides on Tuesday, sorry, Thursday. Can you send the draft to Maya first? She'll check the figures before we share it.", "We need the slides on Thursday. Can you send the draft to Maya first? She'll check the figures before we share it."),
]
instruction = (
    "Clean this spoken transcript. Delete abandoned wording, accidental repeats, and spoken fillers "
    "(um, uh, like, you know, I mean, yeah, mhm). Keep deliberate emphasis, unfinished endings, and "
    "real Yes/No/Okay answers. Return only the cleaned text."
)

def ask(prompt, schema=None):
    body = {"model":args.model, "prompt":prompt, "stream":False,
            "options":{"temperature":0,"seed":42,"num_predict":180}}
    if args.model.startswith("gemma4:"):
        body["think"] = False
    if schema:
        body["format"] = schema
    with LOCAL_OPENER.open(Request(OLLAMA,json.dumps(body).encode(),{"Content-Type":"application/json"}),timeout=90) as response:
        answer = json.load(response)["response"].strip()
    return json.loads(answer) if schema else answer

def rule(text):
    words = text.split()
    removed = {j for i, n in repeats(words) if allowed_repeat(words, i, n)
               for j in range(i, i + n)}
    return strip_filler_words(" ".join(w for i, w in enumerate(words) if i not in removed))

def run(method,text):
    if method == "repeat rule":
        return rule(text)
    if method == "direct cleanup":
        return ask(instruction+"\nTranscript: "+text)
    if method == "example-led cleanup":
        return ask(instruction+"\nInput: We ship Friday, sorry, Monday.\nOutput: We ship Monday.\nInput: It it works.\nOutput: It works.\nInput: Really, really good.\nOutput: Really, really good.\nInput: "+text+"\nOutput:")
    if method == "quote one deletion":
        phrase = ask(
            "Quote one exact contiguous span to delete for an accidental repeat, abandoned restart, "
            "or spoken filler. Keep deliberate emphasis and real Yes/No answers. "
            "Return an empty string if none.\n" + text,
            {"type": "string"},
        )
        words, target = text.split(), phrase.split()
        for i in range(len(words)):
            if target and words[i:i+len(target)] == target:
                return " ".join(words[:i]+words[i+len(target):])
        return text
    candidate = rule(text)
    if candidate == text:
        return text
    verdict = ask(f"Choose the more faithful readable transcript. Keep deliberate emphasis. A: {text}\nB: {candidate}",{"type":"string","enum":["A","B"]})
    return candidate if verdict=="B" else text

methods=["repeat rule","direct cleanup","example-led cleanup","quote one deletion","choose rule edit"]
ask("Say OK.")  # Exclude model loading.
rows=[]
for trial in range(3):
    for method in methods[trial:]+methods[:trial]:
        for name,text,expected in cases:
            start=time.perf_counter()
            output=run(method,text)
            rows.append(dict(trial=trial,method=method,case=name,seconds=time.perf_counter()-start,
                             output=output,exact=norm(output)==norm(expected)))
args.output.write_text(json.dumps({"model":args.model,"cases":cases,"rows":rows},indent=2))

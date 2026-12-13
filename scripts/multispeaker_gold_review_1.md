# Multispeaker gold review notes

The file’s rule is explicit: **delete restarts / repeated abandoned words in the same turn, and delete spoken fillers** (`um`, `uh`, `like`, `you know`, `I mean`, `yeah`, `mhm`, `mm`); keep rough grammar and cut-off endings; keep emphatic repeats and real Yes/No/Okay/Right answers; **don’t change speakers**.

Against that bar, gold is **minimal ASR cleanup**, not summarization. Edits are deletion-only from baseline:

- Adjacent stutters (`it'll be it'll be`, `Aside aside`, `I I need`, `I'm I'm`)
- Abandoned restarts (`I was I mean` → keep the later attempt; `My guess was or my understanding` → `My understanding`)
- Spoken fillers stripped everywhere they appear
- Filler-only backchannels (`Mhm.`, `Mm.`, `Yeah.`, `Yeah. Yeah.`) become empty turns (slot kept)

Do **not** treat “make it read nice” paraphrases as gold. Invention fails the gates.

# Gold sample: discourse repair (not just fillers)

Canonical target for the formatter. Intended fixture:
`scripts/test_cleanup_audio.wav` — **not in the tree yet** (path named by human;
add when available). The text pair below is the product bar either way.

## Raw

> So I suppose what I'm trying to say is... Hello everyone, what we're going to talk about today is, uh... Um, you know, like, the thing we're going to talk about is, um... Well, I suppose you could say it's about how to clean up audio transcriptions in like a clean way where it just says what you want. And no. In a clean way where it takes out the things you don't want and just leaves in the point.

## Target (exact)

> Hello everyone, what we're going to talk about today is how to clean up audio transcriptions in a clean way where it takes out the things you don't want and just leaves in the point.

## What was removed (by kind)

| Kind | Removed span |
|---|---|
| False-start preamble | `So I suppose what I'm trying to say is...` |
| Abandoned restart + fillers | `uh... Um, you know, like, the thing we're going to talk about is, um...` |
| Hedging restart | `Well, I suppose you could say it's about` |
| Retracted clause + cue | `where it just says what you want. And no.` — including the earlier `in like a clean way` that belongs to that abandoned attempt |
| Pause ellipses | `...` used as think-pauses |
| Particle fillers | remaining `uh` / `Um` / `you know` / hedge-`like` tied to restarts |

## What was kept on purpose

- Opening that the speaker actually delivered to the audience: `Hello everyone…`
- Final corrected meaning only (`takes out the things you don't want…`)
- No paraphrase; no new vocabulary; word count strictly lower

## Product implication

v1 success is **spoken-repair cleanup**: resolve false starts, abandoned
restarts, and explicit corrections (“And no”) into the last committed intent —
then light filler/ellipsis cleanup on what remains. Regex um-stripping cannot
do the repair step. Eval any candidate on this pair first; British spelling and
bullet lists are secondary.

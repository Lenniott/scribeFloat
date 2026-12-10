# Gold sample: discourse repair (not just fillers)

Canonical target for the formatter. Fixture path (when present):
`scripts/test_cleanup_audio.wav` — not in the tree on 2026-12-10; text pair below
is the product bar either way.

## Raw

> So I suppose what I'm trying to say is... Hello everyone, what we're going to talk about today is, uh... Um, you know, like, the thing we're going to talk about is, um... Well, I suppose you could say it's about how to clean up audio transcriptions in like a clean way where it just says what you want. And no. In a clean way where it takes out the things you don't want and just leaves in the point.

## Target

> Hello everyone, what we're going to talk about today is how to clean up audio transcriptions in like a clean way where it takes out the things you don't want and just leaves in the point.

## What was removed (by kind)

| Kind | Removed span |
|---|---|
| False-start preamble | `So I suppose what I'm trying to say is...` |
| Abandoned restart + fillers | `uh... Um, you know, like, the thing we're going to talk about is, um...` |
| Hedging restart | `Well, I suppose you could say it's about` |
| Retracted clause + cue | `where it just says what you want. And no.` |
| Pause ellipses | `...` used as think-pauses |

## What was kept on purpose

- `in like a clean way` — **`like` is content here**, not a filler particle.
- Final corrected meaning only; no paraphrase of “takes out the things you don't want…”
- Word count strictly lower; no new vocabulary.

## Product implication

v1 success is **spoken-repair cleanup**: drop abandoned attempts and keep the
last committed intent, stitched into one readable sentence. Regex um-stripping
cannot do this. Eval any candidate model on this pair before worrying about
British spelling or bullet lists.

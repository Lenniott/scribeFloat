# Sample: lesson-plan dictation (manual polish)

Illustrative only — not model output. Used to stress the draft rules.

## Raw (as provided)

> Okay, I think this is not going to work, so let's try a new one. It's a lesson plan for primary school. We're learning about bones and how they work. So I want an image of a skeleton, which I will ask. The prompt will be something like, "I need..." 10 questions about bones for a primary school class. One of them is going to be asking about a particular bone that we've learned about and for them to point to the bone. I've left an image so you can add that to the document. And we need the information to be less than the amount of questions that we get them to answer. And one thing it should have is the name of bones, so like clavicle, cranium, patella. I can't remember what the real name for the hip bone is, but whatever that is. Olna, humerus, you know. Have two of those, let's say clavicle and patella. And then have a little bit of information about how a bone grows. and a little bit of information about what to do when a bone breaks or how we go about fixing broken bones basically. Not just like go to the doctor but like you know how do we fix a broken bone basically. That and the image is the only kind of bits of information the prompt will be something like... create 12 questions covering the information that we covered about bones for my primary school class. One of the questions needs to, I want the students to be able to point to a skeleton which I've provided where they can point to one of the bones that we've learnt about and we've learnt the atomical names for these bones not the basic names for the bones.
> The content should have some kind of bone jokes inside it. shouldn't have any examples of questions and should have less information than the 12 questions that I want. And... Yeah, the prompt will be something... Oh, I've already said what the prompt is going to be. the guidelines will be something like we want One, what we're expecting to get is, one, two multi-choice questions on bones that does not include the skeleton image, two open questions on what to do with the, what to do when But what happens when you break a bone? Um, you know, one will probably be something like go to the doctor and the other one will be like, um, they will reset the bone and give you a cast or they'll just put a cast on that. So it was like the intermediate questions. And then the expert question would be describe how both bones would grow. Or how bones grow.

## Manual target polish

Okay, I think this is not going to work, so let's try a new one. It's a lesson plan for primary school. We're learning about bones and how they work.

I want an image of a skeleton, which I will ask. The prompt will be something like, "I need..." 10 questions about bones for a primary school class. One of them is going to be asking about a particular bone that we've learned about and for them to point to the bone. I've left an image so you can add that to the document. And we need the information to be less than the amount of questions that we get them to answer. And one thing it should have is the name of bones: clavicle, cranium, patella. I can't remember what the real name for the hip bone is, but whatever that is. Olna, humerus. Have two of those, let's say clavicle and patella. And then have a little bit of information about how a bone grows, and a little bit of information about what to do when a bone breaks or how we go about fixing broken bones basically. Not just go to the doctor but how do we fix a broken bone basically. That and the image is the only kind of bits of information.

The prompt will be something like: create 12 questions covering the information that we covered about bones for my primary school class. One of the questions needs to — I want the students to be able to point to a skeleton which I've provided where they can point to one of the bones that we've learnt about and we've learnt the atomical names for these bones not the basic names for the bones.

The content should have some kind of bone jokes inside it. Shouldn't have any examples of questions and should have less information than the 12 questions that I want.

The guidelines will be something like we want:

- two multi-choice questions on bones that does not include the skeleton image
- open questions on what happens when you break a bone? One will probably be something like go to the doctor and the other one will be they will reset the bone and give you a cast or they'll put a cast on that. So it was the intermediate questions.
- And then the expert question would be describe how bones grow.

## Rule hits in this sample

| Rule | Example |
|---|---|
| Filler removal | `So I want` → `I want`; drop `like` / `you know` / `Um` / `just` where filler |
| Self-correction | Drop “Yeah… Oh, I've already said what the prompt is going to be.” |
| Ellipsis / pause | `something like... create` → `something like: create` |
| Paragraph on topic shift | lesson intro / materials / prompt / jokes / guidelines |
| Lists → bullets | “one, two multi-choice… two open… expert” |
| British spelling | `learnt` kept; no forced US forms |
| Do not invent | Keep `Olna`, `atomical` (Whisper/speaker errors stay unless we add a repair layer) |
| ≤ words | Polished is shorter; punctuation/bullets allowed |

## Chunking note

This sample is one long monologue. Under ADR-0016 it would likely become
multiple ~30 s+ phrases if the speaker paused. Formatter should polish each
phrase independently, then a light stitch (trim double spaces, avoid glued
paragraphs). A subject change mid-phrase still relies on the model’s paragraph
rule; a subject change that lands on a silence boundary gets a free paragraph.

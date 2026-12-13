# ADR-0020: Domains discover Notes and links keep them

**Status:** Aspirational  
**Wayfinder:** Domain search and Note retention design

A Domain is a named topic with a description, optional keywords, optional filters, and a saved similarity cutoff. For Note discovery, store Domains and their decisions in `notes.sqlite`, using the shared core modules from [ADR-0019](0019-note-vectors-share-the-sqlite-store.md). This revises the Domain folder design in [ADR-0005](0005-knowledge-layer-stored-as-markdown-not-database.md) for this workflow.

- Embed the description locally and use the keyword index to help rank matches. Date range, named speakers, and speaker count can restrict candidates. Return all qualifying results, with passage evidence grouped by Note. Moving the cutoff slider previews results immediately. Save persists the cutoff.
- A decision applies to the Domain and whole Note. A user can assign or remove a link from either screen. Rejection stays in effect through edits and cutoff changes until it is undone or the Domain is assigned manually. One Note may be linked to multiple Domains. Automatic acceptance is deferred.
- A manual Keep and an accepted Domain link independently protect a Note from expiry. Removing its last link starts a fresh unkept period if manual Keep is off. Unlinked Notes are visible in the holding area, regular search, and Domain suggestions until they go to Trash.
- Default retention is seven days unkept, then thirty days in Trash. Both durations are configurable. Manual Delete moves a Note to Trash immediately. Trash hides it from ordinary search and Domains while retaining its decisions for restoration. Restoring an unkept Note starts a fresh seven-day period. Permanent deletion removes the Note and its derived search data and Domain decisions.
- Enabling retention for the existing library gives existing unkept Notes a fresh seven-day window and offers a preview and bulk Keep. Recording audio owned by the app is deleted on successful transcription. Remove the setting that allows users to skip that cleanup.

## SQLite shape

`domains` owns the search configuration. A derived description vector is tied to the Domain and model version and refreshed when the description changes. `domain_note_decisions` has one row per Domain and Note with a linked or rejected state and decision time. Passages explain the match when ranking results. Keep state and expiry belong to the Note.

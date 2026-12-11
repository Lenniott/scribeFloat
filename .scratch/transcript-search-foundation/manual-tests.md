# Manual tests: note store, search, tags, export

Run on macOS with a real build (`cargo tauri dev`). Tick each box and add a dated line under **Results** with the build or commit tested. Sections for features not built yet are marked so; fill them in with the PR that builds them.

Paths used below:

- App data: `~/Library/Application Support/com.benjamin.scribefloat-v8/`
- Note store: `<app data>/notes.sqlite`
- Save folder: whatever **Settings → Save folder** shows (default `~/Documents/transcripts_scribefloat/`)

## Before you start

- [ ] Quit the app. Back up the save folder and the app data folder (copy both somewhere safe).
- [ ] Note how many notes the Notes list shows, plus the titles of three notes: one Scribe, one Dictate and one Written note with an edited title and body.

## 1. Migration from `history.jsonl` (SQLite note store PR)

### 1.1 Existing library imports once

- [ ] Start the new build. The window stays responsive while notes import; with a large library, Notes shows "Importing your existing notes… N of M" with a progress bar and the list fills in as batches land.
- [ ] When the import finishes, the notice disappears and the Notes list shows the same number of notes as before.
- [ ] The three notes you wrote down have the same title, body, transcript and speaker names.
- [ ] `notes.sqlite` now exists in the app data folder.
- [ ] `history.jsonl` and `.notes/` are still in the save folder and unchanged (compare file size and modified time with your backup).
- [ ] Quit and restart. The count is unchanged, so nothing was imported twice.

### 1.2 New writes go to the database only

- [ ] Record a short Scribe note, dictate a sentence, and create a Written note with a title and body.
- [ ] All three appear in the Notes list and survive a restart.
- [ ] `history.jsonl` in the save folder did not change.
- [ ] Edit an imported note's title and body, restart, and confirm the edits stuck (not the old imported text).
- [ ] Rename a speaker in an imported Scribe note, restart, and confirm the new name stuck.

### 1.3 Deleting a note

- [ ] Delete a note that existed before the upgrade. It disappears from the list and stays gone after restart.
- [ ] Open the save folder's `history.jsonl` in a text editor and search for that note's title or a phrase from it: no match.
- [ ] Its `.notes/<id>/` folder, if it had one, is gone.
- [ ] If the note kept audio or an exported `.md`, those files are gone too.

### 1.4 Changing the save folder

- [ ] Change the save folder to an empty folder. All existing notes are still listed.
- [ ] Record a note with **Keep audio** on. Its audio lands in the new folder.
- [ ] Change back to the original folder. No duplicates appear.

### 1.5 Fresh install

- [ ] Move the app data folder aside and use an empty save folder. Complete onboarding. The Notes list is empty and recording a note works.
- [ ] Move the app data folder aside again, but this time pick your real save folder during onboarding. The window does not freeze after onboarding; the import notice appears in Notes and your old notes fill in.
- [ ] Restore the app data folder afterwards.

### 1.6 Failure cases

- [ ] With the app quit, make `notes.sqlite` read-only (`chmod 444`). Start the app: it shows an error rather than an empty list that looks like data loss. Restore permissions (`chmod 644`).
- [ ] Add a corrupt line (`{ not json`) to the middle of a backed-up `history.jsonl` in a fresh save folder and start against it: the other notes still import.
- [ ] Import failure is visible: with the app quit, use a fresh app data folder and replace the save folder's `history.jsonl` with a folder of the same name. Start the app: Notes shows "Couldn't import your existing notes" with the reason and a **Retry** button. Put the real file back and press **Retry**: the notes import and the notice goes away.

### 1.7 CLI

- [ ] `scribefloat-cli find onboarding` prints matching notes as `date  title  id  snippet`, with the matched words in bold in a terminal.
- [ ] `scribefloat-cli find '"next quarter"'` matches the phrase only; `find cafe` matches "café".
- [ ] With your save folder set to a non-default location in the app, `scribefloat-cli index build` uses that folder (not `~/Documents/transcripts_scribefloat/`).
- [ ] The CLI never imports: put a `history.jsonl` with a made-up note in the configured save folder, run `find` and `index build`, and confirm that note does not appear in the app afterwards.
- [ ] With no `notes.sqlite` yet (fresh app data folder), `scribefloat-cli find x` says to open ScribeFloat once, and does not create the file.
- [ ] `scribefloat-cli --db /path/to/copy/notes.sqlite find x` uses the copy.
- [ ] Run `find` while the app is open and recording: both keep working.

## 2. Search (note search PR)

Search box at the top of **Notes**.

- [ ] First launch after upgrading: existing notes are searchable straight away (the index is built during the upgrade).
- [ ] Typing a word from a transcript finds that note within about 200 ms of stopping typing.
- [ ] A word from a note's title, a tag, or a written note's body finds it. Title matches are listed first.
- [ ] A partial last word matches (for example `onboa` finds "onboarding"). Accents are ignored (`cafe` finds "café").
- [ ] `"next quarter"` in quotes matches only notes with those words together, in that order.
- [ ] The snippet under each result shows the matching line with the matched words highlighted.
- [ ] Search combines with the type tabs and the tag filter.
- [ ] A query with no matches says `No notes match "…"`. `Esc` clears the box and the full list returns.
- [ ] Edit a note's text or title, go back to Notes and search: the new text is found and the old text is not.
- [ ] Known limit: speaker names are not searchable yet.
- [ ] Delete a note: it no longer appears in results.
- [ ] Record a new note while a search is active: once saved it appears if it matches.
- [ ] Works with Wi-Fi off.
- [ ] Known limit: legacy read-only items (old `.md` transcripts not in the note store, old dictation log entries) do not appear in search results.

### 2.1 Change events still refresh the app

The window-refresh notices now come from one place, so check each write still updates the screen:

- [ ] Dictate a sentence with the Notes list open: it appears without a manual refresh.
- [ ] Finish a Scribe recording and an Upload: each appears in Notes, and the Home stats update.
- [ ] Record into an existing note (attach transcript): the note and the Home stats update.
- [ ] Rename a note and edit its body in the editor: the Notes list shows the new title and excerpt.

## 3. Tags (not built yet)

- [ ] Add, remove and reuse tags on a note. Suggestions come from existing tags.
- [ ] Tags survive restart and appear in the Notes filter panel with correct counts.
- [ ] Tags imported from old `.notes/<id>/meta.json` files show up.
- [ ] Searching for a tag finds the note.

## 4. Export (not built yet)

- [ ] Export one note, the current filtered view, and all notes.
- [ ] Each export is a folder with `index.md` and one Markdown file per note, grouped into month folders.
- [ ] Dictate and Written notes are included. No audio files are included.
- [ ] Each file's front matter has title, type, date, duration, tags and speakers.

## Results

<!-- YYYY-MM-DD, build/commit, tester: which sections passed; failures with steps to reproduce -->

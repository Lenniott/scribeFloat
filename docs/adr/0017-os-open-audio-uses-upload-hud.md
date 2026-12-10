# OS Open With / Dock drop stages Upload popover

**Status:** Binding
**Wayfinder:** OS Open With audio / current product

Opening an audio file with ScribeFloat (Finder/Explorer **Open With**, or dragging one
file onto the Dock icon when it is visible) is an Upload capture: it produces a Note via
the existing `TranscribeController` / `CaptureProfile::Upload` path (ADR-0001, ADR-0003).

**UX:** show a small always-on-top staging popover (`upload-hud`) with the single file,
allow replacing it by dragging another file onto the popover, and wait for **Transcribe**.
Then run the Upload pipeline, briefly show progress, and raise the main Upload Area with
the queue synced. One file at a time — extra paths from a multi-select open are ignored.

This is **not** a Finder Quick Action / Services menu item. macOS does not give apps a
top-level right-click row via file associations; **Open With** and Dock drop are the
OS entry points. Sibling `.txt` beside the source audio is out of scope — the Note (and
optional markdown) is the transcript output, same as in-app Upload.

**Handoff:** after the popover completes, Upload claims results via
`transcribe_take_os_open_handoff` (and a late `upload://queue-sync` emit) so a cold
Upload mount does not miss the finished queue.

**macOS registration:** ScribeFloat appears under **Open With** after a bundled `.app` is
installed (or opened once) so Launch Services reads `CFBundleDocumentTypes` /
`LSItemContentTypes` from `Info.plist`. `cargo tauri dev` does not register. Dock drop
requires a visible Dock icon (main window or staging popover open, or the app kept in
Dock). After rebuilding, if Open With is still missing: open the new `.app` once, or
re-register with `lsregister -f`.

**Not in this decision:** custom Finder Services / Explorer shell extensions, Linux
file associations (out of scope), CLI `transcribe` subcommand, single-instance forwarding
for a second Windows process, multi-file Dock batches, or aborting an in-flight OS-open
job from the popover close button (dismiss hides only).

**Considered alternatives:** silent tray-only convert with no Note (rejected — contradicts
ADR-0001); auto-starting transcription on drop (rejected — user wants an explicit
Transcribe press); sibling `.txt` beside the source (rejected — same as Upload UI);
reusing the Dictate window label/state machine (rejected — would collide with live Dictate).

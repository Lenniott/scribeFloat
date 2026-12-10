# OS Open With audio uses Upload HUD then Upload

**Status:** Binding
**Wayfinder:** OS Open With audio / current product

Opening an audio file with ScribeFloat (Finder/Explorer **Open With**, or an equivalent
file association) is an Upload capture: it produces a Note via the existing
`TranscribeController` / `CaptureProfile::Upload` path (ADR-0001, ADR-0003).

**UX:** show a Dictate-sized always-on-top HUD (`upload-hud`) for progress, auto-start
transcription, then raise the main Upload Area with the queue synced. The HUD is not
the Dictate capture window — it reuses the same geometry and pill chrome only.

**Sibling `.txt`:** optional, off by default (`save_transcript_beside_source`). When on,
Upload also writes `meeting.txt` beside `meeting.m4a`. Independent of
`save_transcripts_as_markdown`. Sidecar write failure must not fail the Note.

**Handoff:** after the HUD completes, Upload claims results via
`transcribe_take_os_open_handoff` (and a late `upload://queue-sync` emit) so a cold
Upload mount does not miss the finished queue.

**macOS registration:** Finder does **not** add a top-level right-click item. ScribeFloat
appears under **Open With** after a bundled `.app` is installed (or opened once) so
Launch Services reads `CFBundleDocumentTypes` / `LSItemContentTypes` from `Info.plist`.
`cargo tauri dev` does not register Open With. After rebuilding, if the app is still
missing: open the new `.app` once, or re-register it with `lsregister -f`.

**Not in this decision:** custom Finder Services / Explorer shell extensions, Linux
file associations (out of scope), CLI `transcribe` subcommand, single-instance forwarding
for a second Windows process, or aborting an in-flight OS-open batch from the HUD close
button (dismiss hides only).

**Considered alternatives:** silent tray-only convert with no Note (rejected — contradicts
ADR-0001); opening Upload queued without auto-start (rejected for Open With — the OS
action should run the job); reusing the Dictate window label/state machine (rejected —
would collide with live Dictate).

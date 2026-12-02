# Mindoo (speech2text-claude)

**Mindoo** is the whole setup: your voice (and, for recodoo, your screen and actions) turned by Claude into
text or a task. Its modes:

- **tidydoo**: a dictation, tidied up.
- **markodoo**: a dictation, as its main ideas in Markdown.
- **recodoo**: a rich recording (voice, screen, input, windows, URLs, files, clipboard). AI1 writes it up as a
  task, a *recodoo* (`recodoo-#####.md`), for AI2.
- (teledoo: when Neuralink succeeds.)

AutoHotkey only has the hotkeys; a Python daemon does the rest. Built 2026-11-27 (an AutoHotkey version first,
then this one), renamed 2026-11-28 (tidy, synthesize and mindoo became tidydoo, markodoo and recodoo; the task
file mindoo-#####.md became recodoo-#####.md). The
Python code is meant to grow into Umodo's Mindoo app (`C:\WORKSPACE\N-ALL\UMOD\Planning.md`, "Mindoos"). The
folder keeps its first name, speech2text-claude, as do the skill and the `S2T_*` / `s2t` code names.

## Keys

**Since 2026-12-01 the daemon is Rust** (`bin\mindoo.exe`, code and plan in `rust\`, `rust\PLAN.md` = status; the
recodoo capture and processing are still the Python scripts until their ports are done, `[recodoo] capture/process`).

| Key | Does |
| --- | --- |
| **CapsLock & Space** | The **Mindoo menu** (again: closes it, or reduces it while something records) |
| **CapsLock & LCtrl** | Starts **tidydoo** at once, with the reduced widget |
| **CapsLock & LWin** | Starts **markodoo** at once, with the reduced widget |
| **CapsLock & LAlt** | Starts **recodoo** at once, with the reduced widget |
| **Esc & Space** | While one runs (or is paused): send it. A recodoo session goes on to AI1. (Was CapsLock & vkC0, which types # again.) |
| **CapsLock & Delete** | While one runs: cancel. Nothing is sent and the Obsidian marker comes out. |
| **CapsLock & Insert** | During recodoo: AI2 by itself on / off. A tooltip says which. |

CapsLock & RAlt is gone: a **right-click on the menu's Send** during a recodoo sends it and starts AI2 right after AI1.

**The selection is context.** Before a mode starts, what is selected in the window in front is copied (Ctrl+C, once the
start keys are let go; in terminals it is read through UI Automation instead, because Ctrl+C would reach the program).
If the clipboard changes, its content goes to the AI as context (tidydoo / markodoo: for names and what "this" means,
never copied into the result; recodoo: `selection.txt` in the session for AI1). Nothing selected: nothing changes. VS
Code and Obsidian copy the current line when nothing is selected; one copied line is taken as "nothing" and the
clipboard is put back. `[selection]` in config.ini.

**The menu** (icons only; hover for a tooltip), top to bottom:
- tidydoo, markodoo, recodoo (choose the mode), and the eye: reduce to the **widget** (45 px; drag it to move it,
  right-click it for the menu again; its border: mint recording, amber starting or paused).
- Model and effort sliders (drag, click or scroll; the arrow button: back to the default): for tidydoo and markodoo
  the model that writes the result, for recodoo **AI2's** (kept in recodoo.json). Defaults from config.ini.
- recodoo only: the project (AUTO = AI1 chooses) and the name (empty = AI1 chooses; click, type, Enter).
- The recording time and the microphone's level.
- Quit (nothing records) / Cancel (two clicks), Start / Pause / Continue, Send (right-click: AI2 right after AI1).
  Pause stops the voice (dictation: the part so far is kept and joined to what follows; recodoo: a voice chunk ends
  and the session's `pause` file tells the capture, which the Python capture doesn't honour yet).

- A start key while a mode runs only shows a tooltip saying what runs and how to stop it.
- When nothing runs, CapsLock & vkC0 types #, as before.
- Blender's own CapsLock & LCtrl / LWin / LAlt / Insert / Delete and ManicTime's CapsLock & LAlt are
  commented out (2026-11-28). DAZ Studio still has its own CapsLock & LWin, and Blender and Premiere a
  CapsLock & vkC0; Mindoo's vkC0, Delete and Insert win over those while a mode runs.
- CapsLock & Esc stays always-on-top.
- CapsLock & Space (the dictation key from 2026-11-27 to 2026-11-28) is free now.
- **Drawdoo** (2026-11-29, `C:\WORKSPACE\UMOD\crates\drawdoo\README.md`): CapsLock & d on / off, CapsLock & f hide /
  show (while on: hidden while held), CapsLock & g on with a new file. Draw circles, rectangles, arrows, lines and
  free-hand lines over the screen during a recodoo to point at things: they end up in the recodoo (see below).
  Mindoo's CapsLock keys keep working while Drawdoo is on.

## Use

**tidydoo / markodoo**
- Recording starts in a hidden chat. A tooltip follows the mouse with the mode and the time. Keyboard and
  mouse work as usual. Speak.
- CapsLock & vkC0: sent. A few seconds later the result is on the clipboard, and a tooltip by the mouse
  shows its first 200 characters for 3 s. After `max_minutes` (10) a forgotten dictation is sent by itself.
- **tidydoo**: misspellings, punctuation, repeated and taken-back sentences fixed (the skill
  `speech2text-claude`).
- **markodoo**: the main ideas, clearly and directly, in Markdown: bullets, nesting, numbered lists,
  `inline code`, code blocks where they help; no headings.
- **In Obsidian** (the key pressed while Obsidian is in front; AdHoc 0.12.0):
  - Insertion: `🎙️N` (markodoo: `📝N`) goes in at the cursor, and the result replaces that marker instead of
    going on the clipboard. Ctrl+Z puts the marker back.
  - Cancelled or empty: the marker goes.
  - Obsidian closed by then: the result goes on the clipboard, and the note gets it when Obsidian opens.
  - No note open, or Reading view: the clipboard, as usual.
- If the work fails, the transcription as dictated goes on the clipboard instead, and the tooltip says so.

**recodoo**
- `🧠 recodoo m:ss 🎙` (🧠⚡ with AI2 by itself) sits in the bottom right corner, kept out of the recording.
  Work and talk as usual: say what you want done, show it.
- Stop with CapsLock & vkC0. A few minutes later a balloon says `Recodoo ready: <PROJECT>__<name>` (a click opens
  the folder).
- The folder: `O:\Mindoos\<PROJECT>__<name>\recodoo-#####.md` is the task written by AI1, with screenshots.
  - Numbers rise across all the folders and are never used twice.
  - PROJECT is one of `[recodoo] projects`: UMOD, META, HPPY, POLO, BIGH, OPNX, or UNKW when uncertain.
- AI2:
  - **Double-click `start-ai2.cmd`** there to hand the task to AI2: a new, visible Claude Code chat named
    `<name>`, in a new tab of the Terminal window with the most tabs, brought to the front (a second or two
    after the double-click: the .cmd's own window closes first).
  - Or, after CapsLock & RAlt (or CapsLock & Insert during the session), AI2 starts by itself. It opens in a
    new tab of the Terminal window with the most tabs. The window comes up for a moment, after 1.5 s without
    a key press; the focus goes back where it was, and the tab selected there before stays selected.
- Captured: voice (hidden chats, as dictation: the polished text), the microphone itself (`voice.flac`, every
  sample), the screen with the mouse pointer (10 fps video), pointer positions, clicks (with the UI element
  under them), keys and the text typed, the window in front, browser addresses, File Explorer's folder and
  selected files (the active tab), the clipboard (text, files, images), and **drawings** made with Drawdoo.
- **Drawdoo during a session**: the drawings are in the screen recording (Drawdoo's points and menus are not), always
  as plain strokes: asking Drawdoo's state with command 20 tells it a recodoo records, so its artistic looks (F5
  glitch pixels, F6 scribbles) are off while it does (`capture.py` waits for that before the recorder starts, and
  sends 21 when it has stopped). The timeline says when the user switched a look on.
  `capture.py` asks Drawdoo for its state 5 times a second (`drawdoo.jsonl`); clicks while it is on are drawing
  gestures ("dd": 1, no UI Automation lookup), and its keys never reach the capture. Afterwards `process.py` takes
  Drawdoo's operations from the session (`drawdoo-ops.jsonl`), each file as it was when the session ended
  (`drawdoos\`, made by `drawdoo.exe --describe`), and writes `drawdoos.md`: every drawing (circle-4, arrow-7...), what
  it looks like and what it points at (the window and UI element under it). The timeline gets ✏️ lines, a frame is
  taken as each shape is finished, and the drawing clicks are left out (`python\recodoo\drawdoo.py`).
  "✏️ active: circle-4" lines (and a list in `drawdoos.md`) say which drawing had the active point when, from
  Drawdoo's `selection` events (the last one before the session too), so AI1 knows what "this shape" meant: the
  point marks are not in the recording.
- After the session, **Whisper** (small, on the less busy GPU) gives every word the time it was said
  (`words.md`, to about 0.1 s); the polished sentences get those times too, and `voice.flac` becomes the
  video's sound track.
- **Keys are logged as typed, passwords included**, except while a program in `no_keys_in` is in front
  (password managers, Windows credential prompts). Treat `O:\Mindoos\raw` as private: it holds your voice too.
  AI1 is told never to copy secrets into a recodoo.
- A session under 3 s is discarded; CapsLock & Delete discards one at any time. `max_minutes` (60) stops a
  session by itself.

## Models, efforts and projects: where they are set

All in `config.ini` (read at each use; models: haiku, sonnet, opus, fable or a full id; efforts: low ... max):

| What | Section and keys | Default |
| --- | --- | --- |
| tidydoo (the hidden chats themselves) | `[tidydoo]` `model`, `effort` | haiku, low |
| markodoo | `[markodoo]` `model`, `effort` | sonnet, medium |
| recodoo AI1 | `[recodoo]` `ai1_model`, `ai1_effort` | opus, xhigh |
| recodoo AI2 | `[recodoo]` `ai2_model`, `ai2_effort` | empty: the account's own default (config.ini: opus, xhigh since 2026-12-01) |
| recodoo projects | `[recodoo]` `projects` (+ a line about a new one in `prompts\recodoo-ai1.md`) | UMOD, META, HPPY, POLO, BIGH, OPNX, UNKW |

The defaults when a key is missing are in `python\s2t\common.py` (`DEFAULTS`). The account is always the one
with the most usage left.

## How it works

- **The daemon** (`python\s2t_daemon.pyw`, `C:\Anaconda\envs\py312\pythonw.exe`, one instance: mutex
  `Local\S2T_Daemon`).
  - Master AHK starts it (`S2T_Send(0)` in its auto-execute section) and posts each hotkey to its hidden window
    (class `S2T_Daemon`, message 0x8531, lParam = Master's window). The commands: 0 hello, 11 tidydoo,
    12 markodoo, 13 recodoo, 14 recodoo + AI2 (they only start one), 16 stop and send, 2 cancel, 15 AI2 by
    itself on / off, 9 quit (1 and 3, the old
    CapsLock & Space and RAlt, still mean 11 and 13).
  - The daemon posts its state back (0x8532: bits 1 dictation recording, 2 recodoo on, 4 waiting for a chat),
    which Master's `#If S2T_RecordingAny()` / `S2T_RecodooOn()` read.
  - No window: S2T_Send starts it with the command.
  - Main thread: the window, tooltips (the same control as AutoHotkey's ToolTip, click-through, excluded from
    screen capture) and a tray balloon. A controller thread does the work (`s2t\daemon.py`).
- **The chats** (`s2t\chats.py`) each run in `conhost.exe --headless`: no window anywhere, so starting one never
  shows or activates anything; ready in ~2 s.
  - Claude Code with `[tidydoo]` model and effort, on the account with the most usage left (100 minus the
    higher of the 5-hour and 7-day figures in `~\.claude-<c|b>\usage\latest.json`).
  - Settings: `settings.json` here (voice hold-to-talk with autoSubmit, notifications off, only the mod in
    `mod\`), `--strict-mcp-config`, and `CLAUDE_CODE_SKIP_PROMPT_HISTORY=1`, so there is no transcript: not
    in /resume, no prompt history.
  - One ready chat is kept (two during recodoo), replaced after 30 min; stuck ones are ended.
- **Recording**: `s2t\hold.py` (a pythonw of its own, standard library only) attaches to the chat's console and
  writes a Space key event into its input every 30 ms until `state\<id>.stop` ("cancel": Esc first). Voice
  mode needs key repeats within 120 ms to start and 200 ms to go on. Nothing goes through Windows' keyboard
  input.
- **The mod** (`mod\hooks\register.tsx`, plugin `s2t-window`) does what `state\<id>.role` says with the
  transcript (the old role names tidy / synthesize / mindoo still work):
  - **tidydoo**: drops the prompt and runs `/speech2text-claude <text>`. The skill
    `~\.claude-c\skills\speech2text-claude` tidies it and Writes `out\clip-<id>.txt`.
  - **markodoo**: one `$.model.complete` (`[markodoo]` model and effort) with `prompts\markodoo.md` (+ the
    misspellings memory) as its system prompt, written to `out\clip-<id>.txt`.
  - **recodoo**: sends nothing; it logs the box as it grows (interim text, as prefix deltas) and the final
    text into `<session>\voice\<id>.jsonl`.
  - Then `/exit`. It allows only the skill, Read, the skill's `cat` and Write into `out\`.
- **Delivery** (`s2t\deliver.py`, every 250 ms): `out\*.txt` to the clipboard with the tooltip, or to AdHoc's
  queue (`s2t\obsidian.py`: `obsidian://adhoc-s2t-mark?...&kind=tidydoo|markodoo`, queue `s2t-replace`).
- **recodoo, recording** (`python\recodoo\`):
  - `session.py` (in the daemon) makes the session folder in the staging dir on C:, writes
    `session.json` (`auto_ai2`, which CapsLock & Insert flips), and starts `recodoo_capture.pyw` and the voice.
    The voice is a ready chat with role recodoo, one per `voice_chunk_minutes` chunk; the next one starts at
    a pause a second before the last one stops.
  - `capture.py`: Raw Input for keys and mouse buttons (delivered to its own window, so it never slows input
    down), pointer polling (30 Hz), the window in front (5 Hz), UI Automation (`uia.py`) for the element
    under each click and the browser's address bar, `explorer.py` for Explorer, and a clipboard listener.
  - `screen.py`: two ffmpeg processes, the screen (ddagrab + h264_nvenc, fallback gdigrab + libx264) to
    `screen.mkv` and the default microphone (DirectShow, matched by its endpoint GUID) to `voice.flac`
    (16 kHz mono). In one process ffmpeg lost about half of the microphone's samples (measured: 2.2-3.2 s kept
    of 5.7 s); alone it keeps them all.
  - Each log's `start:` (wall clock) puts the video and the sound on the session clock. Every stream is JSON
    lines with `t` = ms since the session clock (`capture.json` epoch0).
- **recodoo, processing**: on stop, `recodoo_process.pyw` (`process.py`, a process of its own) runs these steps
  in order:
  1. **Whisper** (`recodoo_words.pyw`, `words.py`, a process of its own): faster-whisper `small` with its VAD
     and word timestamps on `voice.flac`. It runs on the GPU with the memory free that is least busy
     (`nvidia-smi`, then `CUDA_VISIBLE_DEVICES`; the CPU if neither has 2.5 GB free). A word that starts in a
     silence is moved onto the speech onset. Output: `words.jsonl`, `words.md`, `words.json` (~6 s for 40 s
     of speech; on TTS speech with known times: median error 35 ms, 90 % within 82 ms, worst 155 ms).
  2. `transcript.md`: each polished sentence matched to Whisper's words, from its first word's start to its
     last one's end (`[~time]` when nothing matched: the live time).
  3. `timeline.md` (everything in one list, ✏️ the drawings), `drawdoos.md` + `drawdoo-ops.jsonl` + `drawdoos\` (when
     Drawdoo was used), and `frames\` + `frames.md`: screenshots from the video at clicks, finished drawings,
     window changes, the words this / these / those / here, sentences and every 20 s. When several fall
     within 1.5 s, the most exact moment is kept; clicks and those words also get crops around the pointer.
  4. `voice.flac` into `screen.mkv` as its sound track (video copied, so frame times keep their meaning), then
     the move to `O:\Mindoos\raw\<session>`.
  5. **AI1**: `claude -p --model <ai1_model> --effort <ai1_effort> --no-session-persistence --settings
     ai1-settings.json` (no hooks, no mods, no memory) with `prompts\recodoo-ai1.md`. It reads anything and
     writes only into `<raw>\recodoo\` (acceptEdits); no shell or web.
  6. The recodoo folder:
     - `recodoo-#####.md`: one more than the highest number ever given across all of `O:\Mindoos`, kept in
       `O:\Mindoos\.last-recodoo-number`.
     - `screenshots\` (the frames AI1 embedded), AI1's other files, `recodoo.json`, `start-ai2.cmd`,
       `raw stream.lnk`.
  7. If `session.json` says `auto_ai2` (auto-execute), AI2 starts on the recodoo (`recodoo\ai2.py`, running the same
     `ai2.ps1` as `start-ai2.cmd`). If AI1 failed, there is no recodoo and AI2 doesn't start.
- **AI2**: `recodoo\ai2.ps1` runs in a new tab of the busiest Terminal window, opened by `recodoo\ai2.py`: from
  `start-ai2.cmd` through `python\recodoo_ai2.pyw` (the tab left in front; log `state\ai2.log`), or by itself
  after auto-execute (the focus given back).
  - `start-ai2.cmd` used to run `wt -w 0 nt` itself. On 2026-11-28 that crashed Windows Terminal, closing
    every tab: a double-clicked .cmd's own console opens in a Terminal window of its own ("Let Windows
    decide"), which was then "the window used last", closing as the .cmd ended. The .cmd now only starts the
    pyw, which waits for that window to be gone before it opens the tab (tested by a double-click, with a
    dummy AI2). Without the Python, the .cmd opens a new Terminal window instead (`-w new`, no such race).
  - It runs in a profile-loaded pwsh: `claude-<c|b> [--model / --effort from ai2_model / ai2_effort] --name
    <name> "<the recodoo>"`.
  - Its folder is trusted first in both accounts' `.claude.json` (`recodoo\trust.py`: the entry the trust
    dialog writes, unless the folder or one above it is trusted already), so no "Is this a project you trust?"
    dialog stops it (2026-12-01: AI2 in C:\WORKSPACE\UMOD under claude-c). ai2_model / ai2_effort are set
    because the account's default follows the last /model or model hotkey in any chat (that day: Sonnet).
  - The account is the one with the most usage left. Screenshot links are made absolute; a recodoo too long for
    a command line is passed as a pointer to the file.
- **Explorer's active tab**: each Explorer tab is a shell window of its own with the window's HWND. The tab
  shown is the window's first `ShellTabWindowClass` child, and each tab's IShellBrowser (QueryService on its
  IWebBrowser2) answers GetWindow() with its own one (tested with two tabs switched back and forth).

## Files

| Path | What |
| --- | --- |
| `python\s2t_daemon.pyw`, `python\s2t\` | The daemon: `daemon.py` (window, tooltips, controller), `chats.py`, `hold.py`, `deliver.py`, `obsidian.py`, `win.py`, `common.py` |
| `python\recodoo_capture.pyw`, `python\recodoo_process.pyw`, `python\recodoo_words.pyw`, `python\recodoo_ai2.pyw` (start-ai2.cmd), `python\recodoo\` | recodoo: `session.py`, `capture.py`, `screen.py`, `uia.py`, `explorer.py`, `words.py` (Whisper), `process.py`, `ai2.py` (AI2 by itself), `ai2.ps1`, `drawdoo.py` (what Drawdoo drew) |
| `config.ini` | Settings, read at each use (all modes) |
| `settings.json` | The chats' `--settings` (voice, notifications, `CLAUDE_CODE_PLUGIN_DIRS` = `mod\`) |
| `ai1-settings.json` | AI1's `--settings` (no hooks or mods, no auto memory) |
| `prompts\markodoo.md`, `prompts\recodoo-ai1.md` | markodoo's instructions; AI1's instructions (`{{PROJECTS}}` from config.ini) |
| `mod\hooks\register.tsx` | The chats' mod; check with `claude plugin validate mod` |
| `state\<id>.tab / .txt / .role / .stop / .release / .target / .submit` | Per chat: conhost pid; the mod's status and claude pid; tidydoo / markodoo / recodoo; the holder's stop; released; Obsidian marker; a test text the mod takes as if dictated |
| `state\daemon.log`, `state\mod.log`, `state\notify-*.json` | Logs; balloons from the recodoo processing |
| `out\` | Results, picked up and deleted by the daemon |
| `.old\2026-11-27 AHK version\`, `.old\2026-11-28 before tidydoo-markodoo-recodoo\` | The AutoHotkey version; the Python version before the renames |

Elsewhere:
- The skill: `~\.claude-c\skills\speech2text-claude\SKILL.md` (reads the memory
  `voice-transcription-misspellings.md`).
- AutoHotkey: `S2T_*` in `Functions AHK V1.ahk` (section "Mindoo (speech2text-claude): hotkeys to the Python
  daemon"; the AHK version below it in a `/* AHK VERSION */` block), and the hotkeys + `OnMessage(0x8532)` +
  `S2T_Send(0)` in Master.
- AdHoc 0.12.0 (`🎙️N` / `📝N`).
- Sessions: `C:\Users\Anon\AppData\Local\Mindoo\raw` while recording, then `O:\Mindoos\raw`.
- Mindoos: `O:\Mindoos`.

## Notes

- Reprocess a session (e.g. after AI1 failed): `pythonw python\recodoo_process.pyw <raw session folder>`
  (`--again` redoes Whisper, timeline and frames, `--no-ai1` stops before AI1). Whisper alone:
  `python python\recodoo_words.pyw <session folder> [--device cpu|cuda:0|cuda:1]`.
- Whisper's settings are in `config.ini` `[recodoo]`:
  - `whisper_model`: `large-v3` is on disk too, slower and better with names.
  - `whisper_language`: `auto` for other languages.
  - `whisper_align=on`: WhisperX's wav2vec2 alignment instead of Whisper's own word times: steadier, but
    0.1 s late in the test.
- Restart the daemon: post command 9 (or end its pythonw); the next hotkey starts it again. A chat left over
  from a daemon that died is reused, but end the leftover chats after changing the mod (they run the old one).
- `disableAllHooks` in a chat's settings would also turn the mod off (tested); AI1 uses it on purpose.
- Tests without speech: post the commands to the daemon's window, and write `state\<id>.submit` while a chat
  records (it is taken as the transcript). Save and restore every clipboard format around it.

# Mindoo (speech2text-claude)

**Mindoo** is the whole setup: your voice (and, for recodoo, your screen and actions) turned by Claude into
text or a task. Its modes:

- **tidydoo**: a dictation, tidied up.
- **markodoo**: a dictation, as its main ideas in Markdown.
- **recodoo**: a rich recording (voice, screen, input, windows, URLs, files, clipboard). AI1 writes it up as a
  task, a *recodoo* (`recodoo-#####.md`), for AI2.
- (teledoo: when Neuralink succeeds.)

AutoHotkey only has the hotkeys; `bin\mindoo.exe` (Rust) does the rest. Built 2026-11-27 (an AutoHotkey version
first, then Python), renamed 2026-11-28 (tidy, synthesize and mindoo became tidydoo, markodoo and recodoo; the task
file mindoo-#####.md became recodoo-#####.md), ported to Rust 2026-12-01/02 with the menu (code and plan in
`rust\`, `rust\PLAN.md`). Only Whisper's word times are still Python (`python\recodoo_words.pyw`); the old Python is in
`.old\2026-12-02 python before rust process\`.

**Since 2026-12-03 Mindoo is a main app of Umodo** (`C:\WORKSPACE\N-ALL\UMOD\Planning.md`, "Main Apps" and
"Mindoos"): first-party, its own process, not part of the Umodo core, no privileges beyond a user app's. It will
move to Umodo's chrome and SDK once those are mature. Where it is:

- **Code**: its own repository, [Umodo-Mindoo](https://github.com/BigHead-Himself/Umodo-Mindoo) (private), checked
  out on the user's PC in `C:\WORKSPACE\UMOD\apps\mindoo` (inside the Umodo-Core checkout, which ignores `apps\`).
  Its history came along (2026-12-03 it was briefly `apps/mindoo` in the Umodo repository, now Umodo-Core). The
  Rust crate in `rust\` is a Cargo workspace of its own (own `Cargo.lock` and `target\`).
- **Installed** (what runs): `%LOCALAPPDATA%\Umodo\Mindoo` - `bin\mindoo.exe` and the files it runs with, put there by
  `pwsh -File install.ps1` (in this repository), plus its own `state\`, `out\` and `.old\` (earlier versions). The
  daemon finds that folder from its exe (`MINDOO_ROOT` overrides it) and passes it to the chats' mod and to Python.
- **Your settings**: `%APPDATA%\Mindoo\settings.json`, your projects included (`projects`: each with what AI1 is told
  about it). All settings and how they come: [SETTINGS.md](SETTINGS.md). **Your mindoos**: `O:\Mindoos`.

Until then everything was one folder, `C:\Users\Anon\speech2text-claude` (with a local git repository), whose
name the skill and the `S2T_*` / `s2t` code names keep.

**Since 2026-12-26 all its files are in Umodo's file formats** (the folder `formats/` of Umodo-Core describes them; nothing
of the formats before is read): settings are `settings/1`, a session and a finished recodoo `recodoo/1` (`_.recodoo`),
and everything that is recorded `track/1` (`*.tcore`: a line of JSON per record). See "Files of a session" below.

## Keys

| Key | Does |
| --- | --- |
| **CapsLock & Space** | The **Mindoo menu** (again: closes it, or reduces it while something records) |
| **CapsLock & LCtrl** | Starts **tidydoo** at once, with the reduced widget |
| **CapsLock & LWin** | Starts **markodoo** at once, with the reduced widget |
| **CapsLock & LAlt** | Starts **recodoo** at once, with the reduced widget |
| **Esc & Space** | While one runs (or is paused): send it. A recodoo session goes on to AI1. (Was CapsLock & vkC0, which types # again.) Since 2026-12-04 Mindoo's own keyboard hook (`escspace.rs`, set at each start, so before AutoHotkey's): Esc is held back while a mode runs, Space with it sends, Esc alone reaches the program when let go. AutoHotkey's `#If S2T_RecordingAny()` hotkey stays, for when AutoHotkey's hook is first (a reload during a dictation). |
| **CapsLock & Delete** | While one runs: cancel. Nothing is sent and the Obsidian marker comes out. |
| **CapsLock & Insert** | During recodoo: the menu's AI2 at once button on / off. A tooltip says which. |

CapsLock & RAlt is gone, and so is the right-click on the menu's Send (2026-12-28): the menu's **AI2 at once** button says
whether AI2 starts right after AI1.

**The selection is context.** Before a mode starts, what is selected in the window in front is copied (Ctrl+C, once the
start keys are let go; in terminals it is read through UI Automation instead, because Ctrl+C would reach the program).
If the clipboard changes, its content goes to the AI as context (tidydoo / markodoo: for names and what "this" means,
never copied into the result; recodoo: `selection.txt` in the session for AI1). Nothing selected: nothing changes. VS
Code and Obsidian copy the current line when nothing is selected; one copied line is taken as "nothing" and the
clipboard is put back. The settings `selection/…` say which programs do that.

**The menu** (icons only; hover for a tooltip), top to bottom:
- A bevelled bar, two thirds of a row high (2026-12-04; a third before): a free place to drag the menu around (the
  pointer becomes the move arrow). The panel's empty spots drag it too. The rows below are a gap apart (5 px at
  100 %), and the line under the modes has a whole gap above and below it.
- tidydoo, markodoo, recodoo (choose the mode), and the eye: reduce to the **widget** (45 px; drag it to move it,
  right-click it for the menu again; its border: mint recording, amber starting or paused).
- Model and effort sliders (drag, click or scroll; the arrow button: back to the default): for tidydoo and markodoo
  the model that writes the result. Where they start: the settings `tidydoo/model`, `markodoo/model`, ….
- recodoo: a row of on/off buttons, icons only, a row high (2026-12-04; switches with titles before): an
  on button shines orange (OKLCH 0.75 / 0.16 / 60°, `#f6922e`) as the chosen mode's button does in its colour. Their
  last positions are kept in `state\menu.json`.
  - **Dual Stage** (two boxes and an arrow; first position `recodoo/dual-stage`). On: two framed sections,
    purple **AI1: Filter** and mint **AI2: Task** (the titles written upwards in a box along each section's left
    edge), each with its model and effort sliders: AI1 filters the session into a recodoo, AI2 carries it out. Off:
    only the mint section, titled **SOLO AI**, with AI2's sliders: one AI files the recodoo and carries it out in a
    visible chat (see recodoo below), with that model and effort (the processing calls it AI1).
  - **AI2 at once** (a bolt; 2026-12-28; first `recodoo/ai2-at-once`, off). On: AI2 starts by itself, in a new chat, once
    AI1 is done. Off: the recodoo waits, and `recodoo-<PROJECT>__<name>` goes to the clipboard: any chat it is pasted
    into carries it out (see AI2 below). Dimmed unless Dual Stage is on.
  - **Issues** (GitHub's issue mark; first `github/issues`, off). On: AI1 picks the requests worth tracking and
    Mindoo files them as GitHub issues, and recodoo.md takes the GitHub layout (see recodoo below). Dimmed when none
    of the projects has a GitHub repository that files issues (the setting `repositories`).
  - **Screenshots** (a camera; first `github/screenshots`, off). On: the issues carry the
    recodoo's screenshots. Off: Mindoo takes them out of what it files, recodoo.md says "(omitted from GitHub)" under
    each one, and AI1 describes them in words. Dimmed unless Issues is on.
  - **Recording** (a record mark, the last one; 2026-12-04): a pop-up of what screen recordings show, with the same
    settings and nesting as Drawdoo's F6 menu: Record Mindoo (Mindoo's widgets, this menu, the widget and its
    tooltips, in every recorder or none: `recorded.rs`, state\recording.json, off by default as before), Record
    Drawdoo, then what is recorded from Drawdoo (objects, widgets, magnifier), what Drawdoo's magnifier shows and
    what its snips hold. Drawdoo's settings are its own (read and set with its command 30; greyed with "not
    running" when it isn't); greyed rows say what decides them. A switch takes effect from the next frame, also in
    the middle of a recording (nothing pauses). Drawdoo uses Mindoo's commands 30 (Record Mindoo on/off), 31 (ask)
    and 33 (its widgets in / out of the screen copy for a snip), answered at once by the daemon's window.
  The choices go into the session's `_.recodoo` (the AIs under `ai`, the rest under keys that begin with `mindoo:`) and
  the finished recodoo's; they can change until the session is sent.
- recodoo only: a frame with the project (AUTO = AI1 chooses). Its icon, in the list and in the box, says what it is: a
  green book for a project with a repository (the setting `repositories` names it), a grey folder for one
  without, a robot for AUTO.
  - Under a project with a repository (2026-12-26: only there) the **branch** to work on (the branch icon; AUTO = AI
    chooses, New branch = AI names it, or a branch of the project's checkouts: the checked-out one, the default one, the
    other local ones, then the ones only on GitHub, dimmed; `repo · branch` when the project has two repositories; read
    in the background with a `git fetch` at most every `github/fetch-minutes`). Without the box it is AUTO.
  - The **plus button** under it adds another project/branch pair (2026-12-25), so one recodoo can work on several
    projects, or on several branches of one: six pairs at most, fewer when the menu would no longer fit the screen.
    With more than one, each has a button at its right (×) that takes it out.
  - Either half of any pair can be AUTO: what you chose stays as it is, and AI1 chooses only the AUTO halves. An AUTO
    project gets another project the task also works on; when there is none, AI1 leaves that pair out.
- recodoo only: the name (empty = AI1 chooses; click, type, Enter). The pairs and the name belong to one recodoo.
- The recording time and the microphone's level.
- recodoo only, and only while there are any (2026-12-28): **"2 recodoos wait for AI2"**, as wide as the row above. A click
  opens their list above it, the newest on top (the wheel scrolls a long one): each with its name, project and age, a
  button that copies `recodoo-<PROJECT>__<name>`, and one that starts AI2 on it as its `start-ai2.cmd` does. A recodoo
  leaves the list once AI2 has started on it, a chat has taken it over, or its folder is gone; copying alone doesn't
  take it out.
- Quit (nothing records) / Cancel (two clicks), Start / Pause / Continue, Send.
  Pause stops the voice (dictation: the part so far is kept and joined to what follows; recodoo: a voice chunk ends
  and the session's `pause` file pauses the capture: no input, windows or clipboard logged, and the screen and
  microphone recordings stop; they start again as new segments, merged at the end with the paused time left out
  of the video and silent in the sound).

- A start key while a mode runs only shows a tooltip saying what runs and how to stop it.
- CapsLock & vkC0 types # again (always; Mindoo no longer uses it).
- Blender's own CapsLock & LCtrl / LWin / LAlt / Insert / Delete and ManicTime's CapsLock & LAlt are
  commented out (2026-11-28), as are the other uses of CapsLock & Space and Esc & Space (2026-12-01). DAZ Studio
  still has its own CapsLock & LWin; Mindoo's Delete and Insert win over others while a mode runs.
- CapsLock & Esc stays always-on-top.
- **Drawdoo** (2026-11-29, `C:\WORKSPACE\UMOD\crates\drawdoo\README.md`): CapsLock & d on / off, CapsLock & f hide /
  show (while on: hidden while held), CapsLock & g on with a new file. Draw circles, rectangles, arrows, lines and
  free-hand lines over the screen during a recodoo to point at things: they end up in the recodoo (see below).
  Mindoo's CapsLock keys keep working while Drawdoo is on.

## Use

**tidydoo / markodoo**
- Recording starts in a hidden chat. A tooltip follows the mouse with the mode and the time. Keyboard and
  mouse work as usual. Speak.
- Esc & Space (or the menu's Send): sent. A few seconds later the result is on the clipboard, and a tooltip by the mouse
  shows its first 200 characters for 3 s. After `chats/max-minutes` (10) a forgotten dictation is sent by itself.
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
- Send with Esc & Space (or the menu's Send). A few minutes later a balloon says `Recodoo ready: <PROJECT>__<name>`
  (a click opens the folder). The projects and name chosen in the menu win over AI1's; AI1's and AI2's models and
  efforts come from the menu's sliders.
- **Dual Stage off** (the menu's button): no hidden AI1 and no AI2. After Whisper, timeline and frames, AI1 opens as
  a **visible chat** (`scripts\ai1.ps1`, in a new tab of the Terminal window with the most tabs, like AI2's; the
  focus stays where it is; named after the menu's name or `recodoo <date time>`; the menu's SOLO AI model and
  effort, which are AI2's sliders).
  It writes recodoo.md and _.recodoo as the hidden AI1 does, files them with `bin\mindoo.exe process --file <raw>`
  (the same recodoo folder, number, screenshots and start-ai2.cmd; balloon `Recodoo filed`), and then carries the
  task out itself in that chat. The AI2 at once button and CapsLock & Insert have nothing to do then.
- **Your own words** (2026-12-02), in your settings, outside Mindoo's folder so sharing Mindoo never shares them:
  - `triggers` (each with `said`, `means`, `command`): spoken **trigger words**. AI1's prompt lists them
    (`{{TRIGGERS}}` in recodoo-ai1.md); when one is said as an instruction, AI1 puts its name under `mindoo:triggers`
    in its _.recodoo, the finished recodoo's gets that and `commands`, and the chat that carries it out
    starts with the command: AI2's prompt begins with it (`/research-task This is recodoo …`: a slash command takes
    the rest as its arguments); with Dual Stage off, `process --file` prints `command:` lines and AI1 runs them.
  - `recodoo/chat-words`: words put at the end of that chat's prompt, every time, e.g. a word your own hooks react to.
  - `recodoo/chat-start` (2026-12-04): where AI2's chat starts. `project` (the default): the folder AI1 named
    (`folder` of the first of the `places`), so Claude Code's /resume lists it only from there; `default-folder`: always
    `recodoo/default-folder`, the prompt then ending with "The folder to work in: …" (`config::chat_start_dir`,
    `scripts\ai2.ps1`, start-ai2.cmd). The work folder stays in `places` (GitHub's repository is found from it). With
    Dual Stage off the chat already starts in `recodoo/default-folder`.
- **GitHub** (2026-12-02; `rust\src\github.rs`, wording in `prompts\recodoo-github.md`), for the projects of the
  setting `repositories` (each with its `project`, its checkout's `folder`, and `issues`: true, "ask" or false; the
  GitHub CLI `gh`, logged in as you: Mindoo keeps no token):
  - At the start, `git.tcore` in the session: the branch each checkout is on.
  - With Issues on or a branch chosen, AI1's prompt gets a GitHub part (`{{GITHUB}}`): the repositories, their
    branches, and with Issues on the open issues (`open-issues.md`). AI1 adds `"mindoo:github"` to its _.recodoo, `{"repos": [...]}`,
    an entry per project/branch pair (`github::match_entries` puts them together): the repository, its branch choice (`current` / `new:<name>`, for AUTO and New branch) and the requests worth tracking
    (`{"request": 2, "title", "type": Bug | Feature | Task, "later"}`, or `{"request": 3, "existing": 7}` for one
    already open). Small things done in the session only go into commits.
  - **Depersonalized** (2026-12-04): with Issues on, recodoo.md has three parts (`prompts\recodoo-structure.md`,
    `{{STRUCTURE}}` in recodoo-ai1.md; without Issues, the classic title / Context / Requests / Notes):
    - `# Summary`: what the task is and why. Filed (it opens the parent issue).
    - `# Personal Setup` (`## Local`, `## Other requests`, `## Notes`): what is only yours: absolute paths, your own
      tools and files, your routines, speech-recognition fixes, questions for you. Kept thin, never filed; Mindoo's
      GitHub section goes at its end.
      - `## Other requests` (2026-12-28): whatever you asked for that is not work on the repositories (your notes, the
        AI's memory, this PC and your setup, questions). AI2 carries them out too, but no issue, comment or commit
        message mentions them. A request that is both is split.
    - `# GitHub Content`: `## Parent issue: <title>` (the context the requests share) and a `### Request <n>: <title>`
      for every request that is work on the repositories. Filed as written, so AI1 writes it for any reader: no "the user", no paths from this PC
      (relative to the repository, or `%LOCALAPPDATA%`-style), nothing from your notes or memory.
    Whatever is filed (recodoo or gh-i) also goes through `github::depersonalize`: paths inside the checkout become
    relative, another of your checkouts `<repo name>\...`, your profile `%USERPROFILE%` / `%LOCALAPPDATA%` /
    `%APPDATA%` / `%TEMP%`, and any other absolute path but Windows' own folders is shortened to `…\<last part>`
    (listed under `mindoo:github`, `shortened`, and in process.log). The footers no longer say "the user's".
  - After the folder is made, Mindoo files them (`gh issue create`, about a second apart), each in the repository AI1
    listed it under (with several repositories, each has its own parent issue and its own say on asking first): the
    request's section
    (Screenshots on: with its screenshots uploaded; off: without them, and "(omitted from GitHub)" is written under
    each screenshot of the filed parts of recodoo.md), an environment line (Windows, the app's version, branch and
    commit), label `from-recodoo`, the issue type; a parent issue (the Summary and the parent section) with them as
    sub-issues once there are `github/parent-min` (3) new ones, otherwise the Summary and the parent section go
    into each issue in a fold; "existing" ones as a comment on that issue. A public repository, or
    `"issues": "ask"`: not filed but drafted (`issues.md` + `post-issues.cmd` in the folder), and the chat shows them
    to you first. `mindoo.exe gh drafts <folder>` writes issues.md for any recodoo without filing anything.
  - The recodoo gets a **GitHub** section (between `<!-- mindoo:github -->` markers; at the end of Personal Setup in
    the GitHub layout, else at the end): the repository and checkout,
    the branch to work on (yours from the menu; picking the default branch allows commits to it for this recodoo;
    AUTO never uses the default branch; a new branch is made with `gh issue develop` when there are issues; a
    checkout with uncommitted changes is not switched), the issues, and how to close them:
    `mindoo.exe gh done --repo <r> --path <checkout> <n> ...` (comments with the branch and the commits that name the
    issue, and closes it). With several pairs, the section has a part for each repository and branch. _.recodoo gets
    the same under `mindoo:github`, and the addresses of the issues under `issues`. Single stage: `process --file` prints `issue:` /
    `issues-review:` lines.
- The folder: `O:\Mindoos\<PROJECT>__<name>\recodoo-#####.md` is the task written by AI1, with screenshots.
  - Numbers rise across all the folders and are never used twice.
  - PROJECT is one of your `projects`, or UNKW when uncertain. A recodoo of several projects has them all, joined
    with `_`: `UMOD-Core_UMOD-Drawdoo__<name>` (each once, in the menu's order; with their branches under `places`;
    `rust\src\targets.rs`).
- AI2:
  - **Double-click `start-ai2.cmd`** there to hand the task to AI2: a new, visible Claude Code chat named
    `<name>`, in a new tab of the Terminal window with the most tabs, brought to the front (a second or two
    after the double-click: the .cmd's own window closes first).
  - Or click the run button in the menu's list of recodoos that wait for AI2: the same.
  - Or, with the menu's AI2 at once button on (or CapsLock & Insert during the session), AI2 starts by itself. It opens in a
    new tab of the Terminal window with the most tabs. The window comes up for a moment, after 1.5 s without
    a key press; the focus goes back where it was, and the tab selected there before stays selected.
  - Or **any chat that is open already** (2026-12-28; `rust\src\handover.rs`): paste `recodoo-<PROJECT>__<name>` into it (on
    the clipboard when AI1 is done, or copied from the menu's list), or say it in plain words ("do recodoo 12", "carry
    out the last recodoo", "the one about the tiling demo"). The skill `recodoo` (`skills\recodoo`, linked into both
    accounts' skills by install.ps1) runs `mindoo.exe recodoo <which>`, which prints what a new chat would be told (the
    task's file, its screenshots, the folder to work in, the trigger words' commands, `recodoo/chat-words`) and marks
    the recodoo as taken. The chat keeps its own model and effort, and hooks don't see `recodoo/chat-words` there: type
    such a word beside the recodoo's name.
- Captured: voice (hidden chats, as dictation: the polished text), the microphone itself (`voice.flac`, every
  sample), the screen with the mouse pointer (10 fps video), pointer positions, clicks (with the UI element
  under them), keys and the text typed, the window in front, browser addresses, File Explorer's folder and
  selected files (the active tab), the clipboard (text, files, images), and **drawings** made with Drawdoo.
- **Drawdoo during a session**: the drawings are in the screen recording (Drawdoo's points and menus are not), always
  as plain strokes: asking Drawdoo's state with command 20 tells it a recodoo records, so its artistic looks (F5
  glitch pixels, F6 scribbles) are off while it does (the capture waits for that before the recorder starts, and
  sends 21 when it has stopped or paused). The timeline says when the user switched a look on.
  The capture asks Drawdoo for its state 5 times a second (`drawdoo.tcore`); clicks while it is on are drawing
  gestures (`"drawing": true`, no UI Automation lookup), and its keys never reach the capture. Afterwards the processing
  takes the steps of the session out of the drawings' histories (`drawdoo-steps.tcore`), each file as it was when the session ended
  (`drawdoos\`, made by `drawdoo.exe --describe`), and writes `drawdoos.md`: every drawing (circle-4, arrow-7...), what
  it looks like and what it points at (the window and UI element under it). The timeline gets ✏️ lines, a frame is
  taken as each shape is finished, and the drawing clicks are left out (`rust\src\drawdoo.rs`).
  "✏️ active: circle-4" lines (and a list in `drawdoos.md`) say which drawing had the active point when, from
  Drawdoo's track `draw.selection` (the last record before the session too), so AI1 knows what "this shape" meant: the
  point marks are not in the recording.
- **Behind Drawdoo's pictures** (2026-12-25, `rust\src\behind.rs`): a snip, a picture, or CapsLock & D's picture of the
  whole screen hides the programs from the video, not from the streams. The window in front, the address bar, File
  Explorer, the clipboard and the keys go on as always (they come from the windows, not from the screen); and while a
  picture shows (Drawdoo's state bit 256, its places in `covers` of its track `draw.view`), `behind.tcore` gets the windows
  behind it, only the parts that would show there without it, each with what Windows' UI Automation says is in it (names,
  values, the text that shows in editors and terminals; at most 900 elements and 2.5 s a window, 4 s in all): when a
  picture comes or has moved, when the windows behind it change, and every 20 s if something there changed. Never what is
  in a password field, and only the title of a program in `recodoo/no-keys-in`. A click on a picture gets the window and element
  behind it (`"event": "behind"` in `input.tcore`); on a sticky object while Drawdoo is off it is marked `"sticky"` (the program
  there got nothing). Afterwards: `behind.md` (each window in full once, then what changed) and 🔎 lines in the timeline.
  Some programs say little (games, canvases, VS Code's editor without its screen reader mode). `mindoo capture --behind
  <left> <top> <right> <bottom> [out.json]` looks at a place on the screen now; `rust\tests-manual\behind_test.py`.
- After the session, **Whisper** (small, on the less busy GPU) gives every word the time it was said
  (`words.md`, to about 0.1 s); the polished sentences get those times too, and `voice.flac` becomes the
  video's sound track.
- **Keys are logged as typed, passwords included**, except while a program in `recodoo/no-keys-in` is in front
  (password managers, Windows credential prompts). Treat `O:\Mindoos\raw` as private: it holds your voice too.
  AI1 is told never to copy secrets into a recodoo.
- No recording goes on unseen (2026-12-25): when the capture process ends in any way, Windows ends its ffmpegs with
  it, and when Mindoo itself is gone the capture ends as at a stop. That session stays, not processed, in
  `%LOCALAPPDATA%\Mindoo\raw` (`mindoo.exe process <folder>` processes it).
- A session under 3 s is discarded; CapsLock & Delete discards one at any time. `recodoo/max-minutes` (60) stops a
  session by itself.

## Settings

[SETTINGS.md](SETTINGS.md) says what each setting is for and how it comes (`rust\src\settings.json`, built into the program).
What you want otherwise goes into your own file, `%APPDATA%\Mindoo\settings.json` (`MINDOO_SETTINGS`: another one), which is
read again whenever it changes:

```json
{
  "umodo": "settings/1",
  "of": "mindoo",
  "set": {
    "recodoo/ai2-effort": "max",
    "projects": [{"project": "Core", "about": "the core of the app, in Rust"}]
  }
}
```

The account is always the one with the most usage left. A setting can be another one for one process with the environment
variable `MINDOO_SET_<ITS NAME>`, such as `MINDOO_SET_RECODOO_FPS` (tests).

## How it works

One program, `bin\mindoo.exe` (Rust, `rust\src\`; build and install: `pwsh -File install.ps1`), with
subcommands for the processes a recodoo session needs:

| Command | Does (source) |
| --- | --- |
| `mindoo.exe [--test] [--ahk <hwnd>] [--cmd <n>]` | The daemon (`main.rs`; one instance, mutex `Local\S2T_Daemon`; a second start hands its command to the first) |
| `mindoo.exe hold <pid> <stop file> [max s]` | Holds Space in a chat's console (`hold.rs`) |
| `mindoo.exe capture <session>` / `capture --probe [out.json]` | A recodoo session's capture, until `<session>\stop` (`capture.rs`) |
| `mindoo.exe process <session> [--no-ai1] [--again]` | Processing, AI1, the recodoo folder (`process.rs`) |
| `mindoo.exe process --file <raw session>` | The single-stage AI1 files its recodoo (the folder; prints its paths) |
| `mindoo.exe process --start-ai2 <folder>...` | `start-ai2.cmd` written again from `_.recodoo` |
| `mindoo.exe ai2 <folder> [--script x.ps1] [--no-focus]` / `ai2 --probe` | AI2 on a recodoo: what `start-ai2.cmd` runs (`ai2.rs`) |
| `mindoo.exe recodoo` | The recodoos that wait for AI2 (`handover.rs`) |
| `mindoo.exe recodoo <which>` | An open chat takes one over: `recodoo-<PROJECT>__<name>`, a folder, a number, `last` or words of its name or title. Exit 1: none is like that; 3: several are |
| `mindoo.exe gh repos \| branches <P> \| issues --repo <r> \| env \| post <drafts.json> [--yes] [--checked] \| done ... \| post-recodoo <folder> \| drafts <folder>` | GitHub (`github.rs`): your repositories, the Branch list, open issues, the environment line, filing issues (the gh-i skill's drafts; exit 5 and nothing filed while a text names this PC's paths or "the user", unless `--checked`), closing them with the commits, filing a recodoo's drafted issues, writing a recodoo's issues.md without filing |
| `mindoo.exe shot <dir> [scale]` | The menu's pictures as PNGs, to check its look |

- **The daemon**: two threads.
  - The UI thread (`ui.rs`) owns the hidden window AutoHotkey posts to (class `S2T_Daemon`, message 0x8531,
    lParam = Master's window), the menu (`menu.rs` draws it with Skia, `menuwin.rs` is its layered window: always
    on top, never takes the focus except while the name is typed, kept out of screen recordings), the tooltips
    (`tooltip.rs`: AutoHotkey's ToolTip control, click-through, kept out of recordings) and a tray balloon.
  - The controller thread (`controller.rs`) owns what runs. Commands: 0 hello, 11 tidydoo, 12 markodoo, 13 recodoo
    (they only start one, with the reduced widget), 14 recodoo with AI2 at once on, 16 send, 2 cancel, 15 AI2 at once on / off,
    17 the menu, 18 the start key let go (the selection is copied then), 19 pause / continue, 9 quit (1 and 3, old,
    mean 11 and 13). It posts its state back (0x8532: bits 1 a dictation records or is paused, 2 a recodoo
    session is on, 4 a mode is starting), which Master's `#If S2T_RecordingAny()` / `S2T_RecodooOn()` read.
  - Master AHK starts it (`S2T_Send(0)` in its auto-execute section; no window: `S2T_Send` starts it with the
    command). Command-line `--test`: a second instance beside the real one (class `S2T_Daemon_Test`,
    `state-test\`, `out-test\`).
- **The selection** (`selection.rs`): Ctrl+C once the start key is let go, or UI Automation in terminals; the
  clipboard is watched up to `selection/wait-ms`. Ctrl+C goes one key at a time, each waited for (`win::send_ctrl_c`):
  in one SendInput burst a remap such as AutoHotkey's `LCtrl::LCtrl` takes the Ctrl and sends it again later, so the
  program got a plain "c" and Ctrl stayed down (then Esc opened the Start menu; 2026-12-04, every time in a test).
- **The chats** (`chats.rs`) each run in `conhost.exe --headless`: no window anywhere, so starting one never
  shows or activates anything; ready in ~2 s.
  - Claude Code with `tidydoo/chat-model` and `tidydoo/chat-effort`, on the account with the most usage left
    (`accounts.rs`: 100 minus the higher of the 5-hour and 7-day figures in `~\.claude-<c|b>\usage\latest.json`).
  - Settings: `settings.json` here (voice hold-to-talk with autoSubmit, notifications off, only the mod in
    `mod\`), `--strict-mcp-config`, and `CLAUDE_CODE_SKIP_PROMPT_HISTORY=1`, so there is no transcript: not
    in /resume, no prompt history.
  - One ready chat is kept (two during recodoo), replaced after `chats/max-age-minutes`; stuck ones are ended.
- **Recording**: `mindoo hold` attaches to the chat's console and writes a Space key event into its input every
  30 ms until `state\<id>.stop` ("cancel": Esc first). Voice mode needs key repeats within 120 ms to start and
  200 ms to go on. Nothing goes through Windows' keyboard input. The menu's level meter is Windows' own peak meter
  of the microphone (`meter.rs`).
- **The mod** (`mod\hooks\register.tsx`, plugin `s2t-window`) does what `state\<id>.role` says with the
  transcript:
  - **tidydoo**: the transcript (and the selection, as context) goes to one `$.model.complete` with the menu's model
    and effort and `prompts\tidydoo.md`, written to `out\clip-<id>.txt` (until
    2026-12-01 the chat ran the skill `speech2text-claude`).
  - **markodoo**: one `$.model.complete` (the menu's model and effort) with `prompts\markodoo.md` (+
    the misspellings memory) as its system prompt, written to `out\clip-<id>.txt`.
  - **recodoo**: sends nothing; it logs the box as it grows (how many characters stay, and what comes after them) and
    the final text into `<session>\voice\<id>.tcore`.
  - Then `/exit`.
- **Delivery** (`deliver.rs`, every 250 ms): `out\*.txt` to the clipboard with the tooltip, or into Obsidian
  (`obsidian.rs`: `obsidian://adhoc-s2t-mark?...&kind=tidydoo|markodoo`, AdHoc's queue `s2t-replace`).
- **recodoo, recording**:
  - `recodoo.rs` (in the daemon) makes the session folder in the staging dir on C:, writes `_.recodoo` (the
    menu's project/branch pairs as `places`, name, the AIs, `mindoo:auto-ai2`, pauses), the selection (`selection.txt`), and starts
    `mindoo capture` and the voice. The voice is a ready chat with role recodoo, one per `recodoo/voice-chunk-minutes`; the next one starts at a pause a second before the last one stops. Pause: the chunk ends and
    `<session>\pause` appears; Continue: a new chunk, the file goes. Its helpers get `S2T_STATE` (balloons to
    the right instance).
  - `capture.rs`: Raw Input for keys and mouse buttons (delivered to its own window, so it never slows input
    down) and the clipboard listener on one thread; pointer polling (30 Hz), the window in front and Drawdoo
    (5 Hz) on another; UI Automation (`uia.rs`: the element under each click, the browser's address bar) and
    File Explorer's active tab and selection (`explorer.rs`) on a COM thread of their own.
  - `screen.rs`: two ffmpeg processes, the screen (ddagrab + h264_nvenc, fallback gdigrab + libx264) to
    `screen.mkv` and the default microphone (DirectShow, matched by its endpoint GUID) to `voice.flac`
    (16 kHz mono). In one process ffmpeg lost about half of the microphone's samples (measured: 2.2-3.2 s kept
    of 5.7 s); alone it keeps them all. A pause stops both ('q' on stdin); Continue starts segment 2, 3...
    (`screen-2.mkv`, `voice-2.flac` with their logs). At the end the segments are joined on the session clock
    (ffmpeg's concat demuxer: the video copied with a time gap, the sound filled with silence), the length
    checked with ffprobe, and the parts deleted. `capture.recodoo` lists the recordings and pauses. A screen recording
    that stops by itself (DXGI access lost at Ctrl+Alt+Delete, `AcquireNextFrame failed: 887a0026`; a display mode
    change) is started again every 2 s until it runs (`screen-<n>r<k>.mkv`), and merged the same way (2026-12-04;
    before, the rest of the session had no video).
  - Each log's `start:` (wall clock) puts the video and the sound on the session clock, which began at `from` in
    `capture.recodoo`. Every stream is a track (`*.tcore`).
- **recodoo, processing**: once the last voice chat has handed in its transcript, `mindoo process` (`process.rs`, a
  process of its own) runs these steps in order:
  1. **Whisper** (`python\recodoo_words.pyw`, `python\recodoo\words.py`, the one Python part, a process of its
     own): faster-whisper `small` with its VAD and word timestamps on `voice.flac`. It runs on the GPU with the
     memory free that is least busy (`nvidia-smi`, then `CUDA_VISIBLE_DEVICES`; the CPU if neither has 2.5 GB
     free). A word that starts in a silence is moved onto the speech onset. The model is never freed and the script
     ends with `os._exit`: freeing CTranslate2's Whisper after a long run with word times aborted the process
     (0xC0000409) before it wrote anything (2026-12-04). If the process dies anyway, the processing runs it again
     on the CPU (`-X faulthandler`: its Python stack in `words.err`). Output: `words.tcore`, `words.md`
     (~6 s for 40 s of speech; on TTS speech with known times: median error 35 ms, 90 % within
     82 ms, worst 155 ms).
  2. `transcript.md`: each polished sentence matched to Whisper's words (`words.rs`: difflib's matching, ported),
     from its first word's start to its last one's end (`[~time]` when nothing matched: the live time).
  3. `timeline.md` (everything in one list: ✏️ the drawings, 🔎 behind Drawdoo's pictures, ⏸ ▶ the pauses), `behind.md`
     (when a picture covered programs), `drawdoos.md` + `drawdoo-steps.tcore`
     + `drawdoos\` (when Drawdoo was used), and `frames\` + `frames.md`: screenshots from the video at clicks,
     finished drawings, window changes, the words this / these / those / here, sentences and every 20 s (none
     while paused). When several fall within 1.5 s, the most exact moment is kept; clicks and those words also
     get crops around the pointer. At most 20 frames a minute, counted over the whole session (never fewer than 200):
     beyond that, sentences and the ones every 20 s go first, each time the one closest to another frame. (Until
     2026-12-26: 200 in all, and whatever came after the 200th was cut off, so a 48-minute session had no frame of its
     last 18 minutes.) The frames come out of one ffmpeg pass (only the frames wanted, as pixels)
     and are written as JPEGs with Skia.
  4. `voice.flac` into `screen.mkv` as its sound track (video copied, so frame times keep their meaning), then
     the move to `O:\Mindoos\raw\<session>`.
  5. **AI1**: `claude -p --model <…> --effort <…> --no-session-persistence --settings
     ai1-settings.json` (no hooks, no mods, no memory) with `prompts\recodoo-ai1.md`. It reads anything and
     writes only into `<raw>\recodoo\` (acceptEdits); no shell or web.
  6. The recodoo folder:
     - `recodoo-#####.md`: one more than the highest number ever given across all of `O:\Mindoos`, kept in
       `O:\Mindoos\.last-recodoo-number`.
     - `screenshots\` (the frames AI1 embedded), AI1's other files, `_.recodoo` (with AI2's model and
       effort), `start-ai2.cmd`, `raw stream.lnk`.
  6b. GitHub (`github::after_folder`, with Issues on or a branch chosen): `mindoo:github` in _.recodoo, the issues
     filed or drafted, the recodoo's GitHub section (see recodoo above).
  7. If the session's `_.recodoo` says `mindoo:auto-ai2`, AI2 starts on the recodoo (`ai2.rs`, running the same `scripts\ai2.ps1`
     as `start-ai2.cmd`). If AI1 failed, there is no recodoo and AI2 doesn't start. Otherwise the recodoo's name goes to
     the clipboard and its `_.recodoo` says `"mindoo:ai2": "waits"`: that is what the menu lists. It becomes `"started"` or
     `"taken"`, with the time in `mindoo:ai2-since` (`handover.rs`).
  - With one AI that does both, steps 5-7 are instead: `<raw>\ai1-prompt.md` (the same
    `recodoo-ai1.md`, with `prompts\recodoo-stages.md`'s single-stage opening and ending: write, file, then carry
    out) is written, what the chat is to be goes under `mindoo:chat` into the session's `_.recodoo` (account, model,
    effort, name ...), and `ai2.rs` `open_tab` runs `scripts\ai1.ps1 <raw> <where it starts>` (`claude-<acct> --model
    --effort --add-dir <recodoo/folder> --name <name> "<prompt>"`). The chat runs `mindoo process --file <raw>`, which
    makes the folder (step 6) and prints `folder:` / `recodoo:` / `cwd:`.
  - What AI1 writes is read as an AI may write it: comments, commas too many, single quotes and bare backslashes in paths
    are fine (`umodo_formats::json::read`).
- **AI2**: `scripts\ai2.ps1` runs in a new tab of the busiest Terminal window, opened by `ai2.rs`: from
  `start-ai2.cmd` through `bin\mindoo.exe ai2 <folder>` (the tab left in front; log `state\ai2.log`), or by itself
  after auto-execute (the focus given back, the tab selected before selected again).
  - `start-ai2.cmd` used to run `wt -w 0 nt` itself. On 2026-11-28 that crashed Windows Terminal, closing
    every tab: a double-clicked .cmd's own console opens in a Terminal window of its own ("Let Windows
    decide"), which was then "the window used last", closing as the .cmd ended. The .cmd now only starts
    `mindoo ai2`, which waits for that window to be gone before it opens the tab. Without `bin\mindoo.exe`, the
    .cmd opens a new Terminal window instead (`-w new`, no such race).
  - It runs in a profile-loaded pwsh: `claude-<c|b> [--model / --effort of the AI that does the task]
    --name <name> "<the recodoo>"`.
  - Its folder is trusted first in both accounts' `.claude.json` (`trust.rs`: the entry the trust dialog writes,
    unless the folder or one above it is trusted already), so no "Is this a project you trust?" dialog stops it
    (2026-12-01: AI2 in C:\WORKSPACE\UMOD under claude-c). The model and effort are set because the account's
    default follows the last /model or model hotkey in any chat (that day: Sonnet).
  - The account is the one with the most usage left. Screenshot links are made absolute; a recodoo too long for
    a command line is passed as a pointer to the file.
- **Explorer's active tab**: each Explorer tab is a shell window of its own with the window's HWND. The tab
  shown is the window's first `ShellTabWindowClass` child, and each tab's IShellBrowser (QueryService on its
  IWebBrowser2) answers GetWindow() with its own one (tested with two tabs switched back and forth).

## In Umodo

`rust\app` is Mindoo as a main app of Umodo (`umodo-mindoo.exe`, a workspace of its own): the areas Mindoo (all recodoos,
as a table, a list or a board by status) and Recodoo (the task beside what was on the screen when it was said, with its
recording as lanes), and the section Mindoo with the choices of the menu. `mindoo.exe` goes on recording by itself, so a
recording never depends on a window of Umodo.

- `pack.ps1 -To <main folder> -Pack <umodo-pack.exe>` puts it into Umodo's main folder
  (`packages/apps/main/mindoo/<version>`), with `mindoo.exe` and its files beside it. If a Mindoo runs already, the app
  uses that one; otherwise its own, otherwise an installed one.
- Both sides talk through the daemon's window and two files, `choices.json` and `wanted.json` in `state\`
  (`rust\src\umodo.rs`).
- Tests: `cargo test` in `rust\app`; `tests\live.rs` says how to try it with a `mindoo.exe --test`.
- Known gaps: the recording's film opens in the system's own player (the area shows the nearest screenshot), a chat of a
  recodoo can't be opened from it, recodoos in the older `recodoo.json` aren't read, and recording is only there on
  Windows.

## Files of a session

In `<staging>\<session>` while it is recorded, then in `O:\Mindoos\raw\<session>`. Umodo-Core's `formats/` describes them:
`recodoo.md`, `track.md`, and in `kinds.md` what the records of each track hold.

| File | What |
| --- | --- |
| `_.recodoo` | The session: its name, the projects and AIs chosen in the menu, from when to when, how far it is |
| `capture.recodoo` | What was recorded: the video and the voice with their beginnings, the pauses, the screens, the microphone |
| `input.tcore`, `mouse.tcore`, `windows.tcore`, `browser.tcore`, `explorer.tcore`, `clipboard.tcore`, `drawdoo.tcore`, `behind.tcore`, `git.tcore` | What happened, a line per record |
| `voice\chunks.tcore`, `voice\<chat>.tcore` | When each voice chat listened; how its text grew, and its final text |
| `words.tcore`, `transcript.tcore`, `frames.tcore`, `drawdoo-steps.tcore` | From the processing: each word, each sentence, each screenshot, each step of a drawing |
| `timeline.md`, `transcript.md`, `words.md`, `frames.md`, `drawdoos.md`, `behind.md` | The same for reading: this is what AI1 starts from |
| `screen.mkv`, `voice.flac`, `frames\`, `clipboard\`, `drawdoos\*.draw`, `selection.txt` | The recordings, screenshots, what was copied, the drawings as they were when the session ended |

A finished recodoo's folder has `_.recodoo` too: its number, title and summary, the task's file, the projects with their
branches and folders, the AIs, the issues that were filed. What only Mindoo knows of is under keys that begin with
`mindoo:`. What others write into these files stays there.

What lies in `state\` for a moment, between the daemon and its chats, is no file for anybody else: lines of `key=value`.

## Files

In the installed folder (`%LOCALAPPDATA%\Umodo\Mindoo`) unless said; the repository has the same layout without
`bin\`, `state\`, `out\` and `.old\`.

| Path | What |
| --- | --- |
| `bin\mindoo.exe` | The program (installed by `install.ps1` in the repository, which asks the running daemon to quit, copies the files below and starts the new one) |
| `install.ps1` | (repository) Build + install: `pwsh -File install.ps1 [-NoBuild] [-NoStart] [-Dest <folder>]` |
| `rust\src\` | Its code: `main.rs`, `controller.rs`, `ui.rs`, `menu.rs`, `menuwin.rs`, `tooltip.rs`, `meter.rs`, `selection.rs`, `chats.rs`, `hold.rs`, `deliver.rs`, `obsidian.rs`, `accounts.rs`, `config.rs`, `modes.rs`, `shared.rs`, `util.rs`, `win.rs`; recodoo: `recodoo.rs`, `capture.rs`, `screen.rs`, `uia.rs`, `explorer.rs`, `drawdoo.rs`, `process.rs`, `targets.rs`, `github.rs`, `words.rs`, `ai2.rs`, `handover.rs`, `trust.rs` |
| `rust\PLAN.md` | The port's plan and status; `rust\tests-manual\` the manual tests (`menu_test.py`, `recodoo_test.py`, `capture_test.py`, `behind_test.py`, `runaway_test.py`; `chats_test.ps1`: what the visible chats are started with; `handover_test.ps1`: a recodoo from AI1 to an open chat; `mod_test.mjs`: the chats' mod) |
| `python\recodoo_words.pyw`, `python\recodoo\words.py` | Whisper's word times, the one Python part (`C:\Anaconda\envs\py312`) |
| `scripts\ai2.ps1` | AI2's chat (account, model, effort, name, prompt) |
| `scripts\ai1.ps1` | The single-stage AI1's chat (Dual Stage off; `mindoo:chat` in `<raw>\_.recodoo` says what it is to be) |
| `skills\recodoo\SKILL.md` | Tells an open chat how to take a recodoo over; linked into `~\.claude-c\skills` and `~\.claude-b\skills` |
| `SETTINGS.md` | Every setting, what it is for, and how it comes |
| `settings.json` | The chats' `--settings` (voice, notifications, `CLAUDE_CODE_PLUGIN_DIRS` = `mod\`, written by install.ps1) |
| `ai1-settings.json` | AI1's `--settings` (no hooks or mods, no auto memory) |
| `prompts\` | `markodoo.md`, `tidydoo.md`; `recodoo-ai1.md`: AI1's instructions (`{{PROJECTS}}` from your settings); `recodoo-stages.md`: its opening and ending for Dual Stage on / off; `recodoo-projects.md`: what it is told about the menu's project/branch pairs; `recodoo-structure.md`: recodoo.md's layout (classic, or Summary / Personal Setup / GitHub Content with Issues on); `recodoo-github.md`: what Mindoo writes about GitHub (AI1's GitHub part, the recodoo's GitHub section) |
| `mod\hooks\register.tsx` | The chats' mod; check with `claude plugin validate mod` |
| `state\<id>.tab / .txt / .role / .stop / .release / .target / .submit` | Per chat: conhost pid; the mod's status and claude pid; tidydoo / markodoo / recodoo; the holder's stop; released; Obsidian marker; a test text the mod takes as if dictated |
| `state\daemon.log`, `state\mod.log`, `state\ai2.log`, `state\notify-*.json` | Logs; balloons from the recodoo processing |
| `out\` | Results, picked up and deleted by the daemon |
| `.old\` | Earlier versions: `2026-11-27 AHK version`, `2026-11-28 before tidydoo-markodoo-recodoo`, `2026-12-01 before rust port`, `2026-12-02 python before rust process` (the Python daemon, capture, processing and AI2) |

Elsewhere:
- The skill: `~\.claude-c\skills\speech2text-claude\SKILL.md` (reads the memory
  `voice-transcription-misspellings.md`).
- AutoHotkey: `S2T_*` in `Functions AHK V1.ahk` (section "Mindoo (speech2text-claude): hotkeys to the Rust
  daemon"; the AHK version below it in a `/* AHK VERSION */` block), and the hotkeys + `OnMessage(0x8532)` +
  `S2T_Send(0)` in Master.
- AdHoc 0.12.0 (`🎙️N` / `📝N`).
- Drawdoo: `C:\WORKSPACE\UMOD\crates\drawdoo` (`%LOCALAPPDATA%\Umodo\Drawdoo\drawdoo.exe`).
- Sessions: `C:\Users\Anon\AppData\Local\Mindoo\raw` while recording, then `O:\Mindoos\raw`.
- Mindoos: `O:\Mindoos`.

## Notes

- Reprocess a session (e.g. after AI1 failed): `bin\mindoo.exe process <raw session folder>` (`--again` redoes
  Whisper, timeline and frames, `--no-ai1` stops before AI1; log `process.log` in the session). Whisper alone:
  `C:\Anaconda\envs\py312\python.exe python\recodoo_words.pyw <session folder> [--device cpu|cuda:0|cuda:1]`.
- Whisper's settings:
  - `recodoo/whisper-model`: `large-v3` is on disk too, slower and better with names.
  - `recodoo/whisper-language`: `auto` for other languages.
  - `recodoo/whisper-align`: WhisperX's wav2vec2 alignment instead of Whisper's own word times: steadier, but
    0.1 s late in the test.
- Restart the daemon: `pwsh -File install.ps1 -NoBuild` (or post command 9; the next hotkey starts it again).
  A chat left over from a daemon that died is reused, but end the leftover chats after changing the mod (they run
  the old one).
- `disableAllHooks` in a chat's settings would also turn the mod off (tested); AI1 uses it on purpose.
- Tests without speech: the test daemon (`mindoo.exe --test`), the commands posted to its window, and
  `state-test\<id>.submit` while a chat records (it is taken as the transcript); `rust\tests-manual\recodoo_test.py
  [--keep]` does a whole recodoo session that way (AI1 left out). Save and restore every clipboard format around it.

# Mindoo in Rust: plan and status (handoff)

Started 2026-12-01 (persist-m task). The user's request, in short:

1. tidydoo / markodoo / recodoo copy the selection before they start: if the clipboard changes, its content is
   context for the AI; if not (nothing selected), they behave as before.
2. Esc & Space (instead of CapsLock & vkC0) ends a running mode; comment out other Esc & Space hotkeys in AHK.
3. CapsLock & RAlt goes (the menu's right-click on Send does it). CapsLock & LCtrl / LWin / LAlt open the menu in
   its reduced form and start tidydoo / markodoo / recodoo right away.
4. The whole Mindoo setup moves from Python to Rust (to become an Umodo app later), with a menu on CapsLock & Space
   (comment out other CapsLock & Space hotkeys). Rows:
   - top: 4 icon buttons: tidydoo, markodoo, recodoo (choose the mode), eye (reduce to the widget);
   - model step-slider (value at left, slider, reset-to-default button; wheel changes it);
   - effort step-slider (same);
   - project dropdown (recodoo only; AUTO = AI1 chooses);
   - name text field (recodoo only; "AI will choose");
   - timer (left) + audio visualizer (right);
   - Cancel (two clicks to confirm; **Quit** while nothing records) | **Start**/Pause/Continue (Start again
     after cancel or send) | Send (right-click on Send: AI2 right after AI1).
   Icons only; hover = tooltip. Dark theme like Umodo Web, subtle soft shadow, 200-250 px tall in full form.
   Reduced form: 45x45 semi-transparent dark purple rounded square, bright + dark double border, 38x38 opaque
   lighter purple bevelled button, salmon "MDO" (upper 60 %) over a mint wide squeezed "U" (lower 40 %); drag
   moves it, right-click opens the full menu.

## Decisions (mine, stated to the user)

- **2026-12-03 (user's request): its own repository, Umodo-Mindoo** (a main app of Umodo: first-party, its own
  process, not part of the core; history kept; checked out in `C:\WORKSPACE\UMOD\apps\mindoo`). The same day it
  was first `apps\mindoo` in the Umodo repository (now Umodo-Core). Installed by `install.ps1` in
  `%LOCALAPPDATA%\Umodo\Mindoo` (config::root: MINDOO_ROOT, else the exe's `bin\..`, else that folder). The lines
  below about C:\Users\Anon\speech2text-claude are history.
- Code: `C:\Users\Anon\speech2text-claude\rust` (crate `mindoo`, one exe with subcommands). Local git repo for the
  whole speech2text-claude folder (no remote; `.gitignore` keeps state/out/.old/bin/target out). Baseline commit
  7da7551 = the Python version; also `.old\2026-12-01 before rust port\`.
- UI like Umodo's own floating menus (umodo-daemon): Win32 layered window (WS_EX_NOACTIVATE, never takes the
  focus), drawn by Skia on the CPU (skia-safe 0.157, windows-sys 0.61, windows 0.62 = UMOD's versions).
- Whisper stays Python (`python\recodoo\words.py`, faster-whisper + Silero VAD, measured accuracy); everything else
  in Rust. Python's other files stay until the switch-over, then go to `.old`.
- Model/effort sliders: tidydoo and markodoo = the model that writes the result (tidydoo now runs like markodoo:
  one `$.model.complete` with `prompts\tidydoo.md`, built from the skill's rules); recodoo = **AI2**'s model and
  effort (kept in recodoo.json, used by auto-AI2 and by start-ai2.cmd). AI1 keeps config.ini's.
- Audio visualizer: Windows' endpoint peak meter (IAudioMeterInformation) of the default microphone: no capture of
  our own; it moves while the voice chat / ffmpeg records.
- Selection copy: wait for AHK's "keys released" (cmd 18) then Ctrl+C; terminals (Windows Terminal, conhost) are
  read through UI Automation instead (Ctrl+C there would interrupt / clear Claude Code's prompt); in apps that copy
  the whole line when nothing is selected (VS Code, Obsidian), a single copied line ending in a line break counts as
  "nothing selected" and the clipboard is restored. Skipped apps: `[selection] skip` (blender.exe).
- The mod (`mod\hooks\register.tsx`) stays TypeScript; new role-file fields (engine/model/effort/context/parts) are
  optional, so the Python daemon keeps working with it until the switch-over.
- Pause: dictation = the chat's transcript so far is saved as a part, a new chat records after Continue, the last
  one joins the parts; recodoo = voice chunk ends, capture pauses (input logging stops, ffmpeg segments end), pauses
  are listed in session.json and the timeline.
- Window class `S2T_Daemon`, messages 0x8531/0x8532 kept (AHK changes stay small). New commands: 17 menu
  (CapsLock & Space), 18 keys released (after a start key), Esc & Space = 16.
- A test instance: `mindoo.exe --test` uses class `S2T_Daemon_Test`, mutex `Local\S2T_Daemon_Test` and
  `state-test\` (the chats' mod reads `S2T_STATE`), so tests never touch the running Python daemon's chats.

## Phases (tick when done; commit after each)

- [x] 1. Skeleton: config, log, accounts, win helpers, tooltips (manifest: comctl6 + DPI), IPC window, chats pool,
      holder (`mindoo hold`), delivery, Obsidian markers. tidydoo / markodoo end to end in `--test`.
- [x] 2. Menu: full + reduced form, Skia drawing, hit tests, tooltips, sliders, dropdown, name edit (a small
      native edit box over the field), timer, meter; `mindoo shot` renders PNGs for checking.
- [x] 3. Selection context; pause/continue for dictation (mod parts).
- [x] 4. recodoo session (daemon side) in Rust, first with the Python capture/process processes.
- [x] 5. capture in Rust (`mindoo capture`), with pause segments.
- [x] 6. process in Rust (`mindoo process`), AI1, recodoo folder, AI2 (`mindoo ai2`), trust; Whisper via Python.
- [x] 7. Switch-over: AHK (Master/Functions/Blender First/Auxiliary), install to `bin\`, README, memory, Python to
      `.old`.

## Status

- 2026-12-01 evening (session 1, account b): phases 1-3 built; the dictation path tested end to end in `--test`
  (`tests-manual\dictation_test.py`: tidydoo through `$.model.complete` in 0.9 s; markodoo with a pause = part 0
  parked, Continue in a new chat, parts joined; clipboard saved and restored). Menu pictures checked with
  `mindoo shot`. Commits 4ff215c, c54ee4b. The mod changes are live (backward compatible: the Python daemon's chats
  run them; tested, its chat came up ready).
- Learned: `git init` in speech2text-claude made it a project of its own, and the hidden chats stopped at Claude
  Code's trust dialog (`.claude.json` had `C:/Users/Anon/speech2text-claude` with hasTrustDialogAccepted false in
  both accounts): no chat came up from 22:34 to 22:52. Fixed by setting it true in both accounts.
- Live menu test passed (`tests-manual\menu_test.py`: command 17, posted clicks: mode, project list, eye -> widget,
  right-click -> full, Quit). Holder check: the hidden chat's screen shows "listening…" (`hold_check.py`). Phase 4
  passed (`recodoo_test.py`: start, voice chunk, pause file, continue = chunk 2, send, processing with --no-ai1,
  session.json pauses/ai2 choices; test folders deleted).
- **Switched over at 22:58** (phases 1-4 done, 7 partly): `bin\mindoo.exe` runs (install.ps1 stopped the Python
  daemon), AHK edited (backups `Other AHK\![Discard Line]\* [2026-12-01] [22-58-13-115].ahk`; /iLib check exit 0;
  Master reloaded): Master `CapsLock & Space::S2T_Key(17,"Space")`, start keys `S2T_Key(n, key, true)` (sends 18
  after KeyWait key + CapsLock), `#If S2T_RecordingAny()` `Esc & Space::S2T_Key(16,"Space")`, RAlt and vkC0 lines
  commented; Functions S2T_Send runs bin\mindoo.exe; Blender First `CapsLock & Space` + `Esc & Space` and Auxiliary
  MediaMonkey + Excel `CapsLock & Space` commented out. README "Keys" section rewritten (the rest of README still
  describes the Python internals: rewrite in phase 7).
- 2026-12-02 00:15 (session 2, account b, persist continuation #1): **phase 5 done**: `src\capture.rs` (+ screen.rs,
  uia.rs, explorer.rs, drawdoo.rs), `mindoo capture <dir>` and `mindoo capture --probe [out.json]` (mic, element under
  the pointer, Explorer active tabs, browser URLs, window list, Drawdoo: all checked). Pause = streams stop AND both
  ffmpeg end; Continue = segment n (screen-n.mkv / voice-n.flac + logs) and everything in front written again; at the
  end segments merged (concat demuxer: video copied with a timestamp gap, voice re-encoded with silence via
  aresample=async=1), parts deleted once the length checks out. capture.json as Python's + capture/segments/pauses.
  `tests-manual\capture_test.py` PASS (2 segments, one video gap at segment 2's start, voice 15.6 s), key raw input
  checked (injected VK 0x88), `recodoo_test.py --capture=rust` PASS (daemon + Rust capture + Python process; voice
  added to the merged video). `config::setting` honours env MINDOO_SET_<SECTION>_<KEY> (tests). install.ps1 no
  longer kills running capture/hold/process/ai2 subprocesses. **Switched live: `[recodoo] capture=rust`** and
  bin\mindoo.exe reinstalled 00:14.
- 2026-12-02 00:35 — phase 6 code done (uncommitted until tested): `src\process.rs` (`mindoo process <dir> [--no-ai1]
  [--again]`: words via `python recodoo_words.pyw` (Whisper stays Python), transcript, typing (NFC via
  NormalizeString), drawdoo, frames (one ffmpeg select pass piped as RGBA, Skia JPEGs), timeline (+ ⏸/▶ pause
  lines; 'moved' windows records left out), add_voice, move_to_raw, AI1, build_folder (menu's project/name win),
  notify, auto AI2), `src\ai2.rs` (`mindoo ai2 <folder> [--script x.ps1]`, launch/tabs/activate/settle),
  `src\trust.rs`, `src\words.rs` (difflib port), `scripts\ai2.ps1` (config.ini one folder up), start-ai2.cmd →
  `bin\mindoo.exe ai2 "%~dp0."`. recodoo.rs passes S2T_STATE to its helpers. Tests: cargo test 5/5;
  `recodoo_test.py --capture=rust --process=rust` PASS; Python vs Rust processing on the 3 real raw sessions
  (scratch copies): timeline/transcript/frames/drawdoos identical except the new pause wording; frames pixel-equal;
  AI1 (haiku low via MINDOO_SET_*) + build_folder into a scratch out_dir OK.
  AI2: `mindoo ai2 --probe` counts Terminal tabs right (UIA); `mindoo ai2 <folder> --script <self-closing .ps1>
  --no-focus` opened the tab in the 5-tab window with the right folder and cwd, reselected the old tab, focus back.
  **Switched live: `[recodoo] process=rust`**, installed, committed dcdf0f6.
- 2026-12-02 00:40 — **phase 7 done**: Python moved to `.old\2026-12-02 python before rust process\python` except
  Whisper (`python\recodoo_words.pyw`, `recodoo\words.py` (voice_start inlined, no screen.py), `s2t\common.py`);
  `recodoo.rs` uses Rust when `[recodoo] capture/process` = python but the .pyw is gone; start-ai2.cmd rewritten in
  the 3 existing recodoo folders (`mindoo process --start-ai2 <folders>`); README rewritten for the Rust internals;
  config.ini / mod / AHK (Functions, comments only, backup in Other AHK\![Discard Line]) comments updated;
  `recodoo_test.py bin\mindoo.exe` PASS after the move. **The port is complete.**
- 2026-12-02 ~10:00 (account b, user's request): the menu got a bevelled drag bar on top (a third of a row; move
  cursor) and, for recodoo, a **Dual Stage** switch row: on = framed "AI1: Filter" (amber) and "AI2: Task" (mint)
  sections with a model + effort each; off = AI1's sliders only, and AI1 runs as a visible chat (scripts/ai1.ps1 via
  ai2::open_tab) that writes the recodoo, files it (`mindoo process --file <raw>`) and carries it out. Choices in
  session.json (dual_stage, ai1_model, ai1_effort) and recodoo.json; the hidden AI1 now also uses the menu's AI1
  model/effort. prompts/recodoo-ai1.md has {{ROLE}}/{{FINISH}} from prompts/recodoo-stages.md. Tests: cargo test 7/7
  (layout, prompts for both stages, lenient recodoo.json), menu_test.py PASS (heights, switch kept in menu.json),
  single stage end to end on a synthetic session (sonnet/low into a scratch out_dir: filed recodoo-00001, task done,
  13 s). Installed live 09:56.
- 2026-12-02 ~11:45 (user's request): user settings in `%APPDATA%\Mindoo\user.ini` (config::user_ini, wins over
  config.ini in Rust, Python and ai2.ps1); `[trigger <key>]` sections = spoken trigger words for recodoos (AI1 prompt
  `{{TRIGGERS}}`, recodoo.json triggers/commands, AI2's prompt starts with the command, single stage: `command:`
  lines); `[recodoo] chat_words` appended to the carrying-out chat's prompt. The user's file: research-task trigger
  + chat_words=persist-m. Tests: cargo test 8/8; hidden AI1 (sonnet/low) on a synthetic "research task" session
  listed the trigger, recodoo.json got commands ["/research-task"] + chat_words; ai2.ps1 dry run (fake claude-b):
  prompt "/research-task This is recodoo …" ending "persist-m" (the persist hook's parseWords: persist-m on).
  Not tested live: AI2 actually opened with a slash-command prompt.
- 2026-12-02 ~16:15 (user's request, branch `github-issues`): GitHub for recodoos (`github.rs`,
  `prompts\recodoo-github.md`, config.ini `[github]`, user.ini `[repo owner/name]`): the menu's Issues switch (right
  half of the Dual Stage row) and Branch row (under Project; AUTO / New branch / the checkouts' branches, read in the
  background); git.json at the start; AI1's GitHub part (repos, branches, open-issues.md; recodoo.json "github":
  repo, branch, tracked requests); after the folder: issues filed through `gh` (request text + screenshots + context
  + environment line; parent with sub-issues from 3; "existing" = comment; public / issues=ask = drafts issues.md +
  post-issues.cmd), the recodoo's GitHub section (branch to work on, issues, `mindoo gh done`). `mindoo gh` commands
  (repos, branches, issues, env, post, done, post-recodoo) also serve the user's gh-i skill (~\.claude-c\skills\gh-i).
  Tests: cargo test 15/15; menu shots + tests-manual\menu_test.py PASS (Issues dimmed without a repo, kept in
  menu.json; branch list read and chosen); private sandbox repo BigHead-Himself/mindoo-sandbox (deleted after):
  gh post (type, label, image upload), done (commit links), hidden AI1 (sonnet/low) on a synthetic session (1 do-now
  request, 1 "for later" issue filed, 1 duplicate added to the open issue as a comment, new branch via gh issue
  develop), single-stage `process --file` with issues=ask (drafts, then gh post-recodoo), parent + 3 sub-issues.
  Not tested live: a real recorded recodoo with Issues on, AI2 following the GitHub section.
- 2026-12-04 (user's request, branch `recodoo-github-depersonalize`): **GitHub depersonalized**. With Issues on,
  recodoo.md has three parts (`prompts\recodoo-structure.md`): `# Summary` (filed), `# Personal Setup` (never filed;
  Mindoo's GitHub section at its end), `# GitHub Content` (`## Parent issue: <title>`, `### Request <n>: <title>`,
  filed as written). `github::layout` reads it (classic recodoos still work), `github::depersonalize` makes every
  filed text's paths general (checkout -> relative, profile -> %USERPROFILE% & co., others -> `…\last`), `gh post`
  (gh-i) refuses texts with this PC's paths or "the user" (exit 5, `--checked`), footers without "the user's".
  Screenshots button (`[github] screenshots`, the user's user.ini on): off = pictures out of the issues and
  "(omitted from GitHub)" under each in recodoo.md. `mindoo gh drafts <folder>` = issues.md without filing. Menu:
  Dual Stage / Issues / Screenshots as icon buttons in one row (orange when on), AI1 purple, Dual Stage off = the AI2
  section alone as SOLO AI (its sliders = the solo chat's model/effort), grip 16 px, a whole gap around the top
  line. Tests: cargo test 20/20, tests-manual\menu_test.py PASS (new layout, Screenshots kept in menu.json), AI1
  (opus high) on a copy of recodoo 00007's session with issues=ask: the new layout, depersonalized drafts.
- 2026-12-25 (branch recodoo-several-projects, from recording-options): a recodoo of several project/branch pairs.
  Menu: project and branch in a frame, a plus button for one more pair (six at most), × to take one out; `targets.rs`
  (session.json / recodoo.json `targets`, AUTO projects filled from AI1's `projects`, the folder
  `<project1>_<project2>__<name>`); recodoo.json `github.repos`, one entry per pair with a repository (branch, issues,
  parent issue each); prompts\recodoo-projects.md. Old session.json / recodoo.json files are still read.
- 2026-12-25 (same branch): no recording outlives Mindoo. The capture's ffmpegs are in a kill-on-close job
  (`win::Job`), and the capture ends when the daemon that started it is gone (`MINDOO_OWNER`, `win::Watch`).
  tests-manual\runaway_test.py: FAIL on the build of 2026-12-04, PASS now.
- 2026-12-25 (branch recodoo-behind-snips): what is behind Drawdoo's pictures (a snip, CapsLock & D's picture of the
  screen) while they hide it: `src\behind.rs` + `behind_thread` in capture.rs, behind.jsonl / behind.md, 🔎 in the timeline,
  clicks on them ("pin", "behind" records). Needs Drawdoo's `covers` (its branch snip-clipboard); without it nothing is
  written. tests-manual\behind_test.py.
- 2026-12-26 (branch recodoo-repo-icons): the Branch box shows only under a project with a repository (`menu::Kind`,
  `github::has_repo`), and the project's icon says whether it has one (book / folder; a robot for AUTO), in the list and in
  its box. The menu opens with room below for the Branch boxes to come, so that it stays where it is; the wheel goes on
  turning the same control when the menu moves under the pointer. Tests: cargo test, tests-manual\menu_test.py.
- 2026-12-26 (branch recodoo-frames-to-the-end, made from recodoo-repo-icons): a long session has frames up to its end
  (`frame_limit`, `thin` in process.rs; before, everything after the 200th was cut off). process.log says when the last
  frame is. Tests: cargo test; the 48-minute session processed again with `process <copy> --no-ai1` (579 frames instead
  of 200, 40 s instead of 30 s).
- 2026-12-26 (branch file-formats, made from recodoo-frames-to-the-end): all files in Umodo's formats (Umodo-Core's
  `formats/`, crate `umodo-formats`), nothing of the old ones is read. `src\files.rs` is the one place that knows them:
  `_.recodoo` (was session.json, recodoo.json, ai1-chat.json, filed.json), `capture.recodoo` (capture.json), `*.tcore`
  (*.jsonl; times in microseconds since 1970; what the records hold is in Umodo-Core's `formats/kinds.md`, in plain words:
  `event`, `window`, `app`, `element` instead of ev, hwnd, exe, el), `words.tcore` alone (words.json is gone),
  `state\menu.json`, `state\recording.json` = `settings/1`. Settings: `%APPDATA%\Mindoo\settings.json` over the built-in
  `src\settings.json` (SETTINGS.md); config.ini and user.ini are gone (`user-ini-to-settings.ps1` takes user.ini over
  once), and only the Rust code reads settings: Python and the scripts get what they need handed over. Drawdoo's new files
  (its branch file-formats) are needed for drawings in a session. Entries above and below that name the old files are
  history. Tests: cargo test, tests-manual\{chats_test.ps1, mod_test.mjs, capture_test.py, recodoo_test.py, menu_test.py}.
- 2026-12-28 (branch recodoo-only-repo-work-on-github): only work on the repositories goes to GitHub. In the GitHub
  layout, AI1 sorts the requests first; the ones about notes, the AI's memory, the PC or the setup, and questions go under
  `## Other requests` in `# Personal Setup` (letters, not numbers), which `github::layout` never reads. Only the wording
  changed (prompts\recodoo-structure.md, recodoo-github.md), also for what AI2 writes on GitHub. The gh-i skill has the
  same rule.
- Known gaps: the menu's name field has no mouse selection (caret at the end; arrows/Home/End/Backspace/Delete,
  Ctrl+V); no keyboard navigation of the menu; mouse clicks through Raw Input not injection-tested (code review
  only; keys were); AI1 tested only with haiku/low on a 9 s session (the real opus/xhigh path is the same code).
- (old) **Next (phase 5)**: port `python\recodoo\capture.py` + `screen.py` + `uia.py` + `explorer.py` + `drawdoo.py` to
  `mindoo capture <dir>` with the pause file honoured (input logging stops; ffmpeg screen + mic end and restart as
  segments `screen-002.mkv` / `voice-002.flac`, each with its own `start:`), then set `[recodoo] capture=rust`.
  Then phase 6 (process; keep reading `selection.txt`, session.json project/name/ai2_*; segments), then 7 (README
  rewrite, Python except words.py to `.old`, memory).
- Not done / known gaps: the Python capture honours the pause file only for its streams (input, mouse, windows,
  browser, Explorer, clipboard, drawdoo: nothing written; "pause"/"continue" in input.jsonl); its ffmpeg screen and
  microphone recordings go on (Whisper hears the paused part) until the Rust capture; the menu's
  name field has no mouse selection (caret at the end, arrows/Home/End/Backspace/Delete, Ctrl+V); no keyboard
  navigation of the menu.

## Notes for the next session

- Build: `cargo build` in `rust\` (PATH needs `C:\Users\Anon\.cargo\bin`). Pictures: `target\debug\mindoo.exe shot <dir>`.
- Test daemon: `mindoo.exe --test` (class S2T_Daemon_Test, state-test\, out-test\); commands as AHK posts them
  (0x8531): 11/12/13 start, 18 keys let go, 19 pause/continue, 16 send, 2 cancel, 17 menu, 9 quit. Kill its chats
  afterwards (conhost pids in state-test\*.tab; the test script does).
- A hidden chat's screen: AttachConsole(claude pid; the child of the .tab's conhost) + CONOUT$ +
  ReadConsoleOutputCharacterW.
- Bash heredocs eat backslashes: write files with the Write tool, or a .py file run by path.

- Persist handoff (2026-12-01 23:03): C:/Users/Anon/claude-persist/handoffs/2026-12-01_221524_d743d09e.md (next: phase 5, capture port).

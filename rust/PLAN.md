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

- [ ] 1. Skeleton: config, log, accounts, win helpers, tooltips (manifest: comctl6 + DPI), IPC window, chats pool,
      holder (`mindoo hold`), delivery, Obsidian markers. tidydoo / markodoo end to end in `--test`.
- [ ] 2. Menu: full + reduced form, Skia drawing, hit tests, tooltips, sliders, dropdown, name edit (a small
      native edit box over the field), timer, meter; `mindoo shot` renders PNGs for checking.
- [ ] 3. Selection context; pause/continue for dictation (mod parts).
- [ ] 4. recodoo session (daemon side) in Rust, first with the Python capture/process processes.
- [ ] 5. capture in Rust (`mindoo capture`), with pause segments.
- [ ] 6. process in Rust (`mindoo process`), AI1, recodoo folder, AI2 (`mindoo ai2`), trust; Whisper via Python.
- [ ] 7. Switch-over: AHK (Master/Functions/Blender First/Auxiliary), install to `bin\`, README, memory, Python to
      `.old`.

## Status

(update as phases finish)

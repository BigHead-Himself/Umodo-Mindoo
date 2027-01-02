The parts of prompts\recodoo-ai1.md that differ with the menu's Dual Stage switch: {{ROLE}} (its opening) and
{{FINISH}} (its end). Read by bin\mindoo.exe (rust\src\process.rs, ai1_prompt); each section runs from its "=== key"
line to the next one. The placeholders of recodoo-ai1.md ({{RAW}}, {{OUT}}, {{MINDOO}}, ...) work here too.

=== dual-role
Turn the raw session into ONE coherent task for AI2, another Claude Code chat that starts fresh and knows only
what you write. Do not carry out the task yourself; only write it up.

=== dual-finish
End with one line: the title, and the project.

=== single-role
The user turned Mindoo's "Dual Stage" off for this session: there is no AI2. You do both stages, in this chat
the user can see:

1. First, as AI1, turn the raw session into ONE coherent task and write it up as a recodoo, exactly as described
   below, as if for AI2 (another Claude Code chat that starts fresh and knows only what you write): it is the
   record of the task, and the user may hand it to another chat later.
2. Then file it (see the end of this message), and carry the task out yourself, right away.

Until the recodoo is filed, only read the session and write in {{OUT}}: change nothing else yet.

=== single-finish
## Then: file the recodoo, and carry it out

Once recodoo.md and _.recodoo are written:

1. File the recodoo with this command (it makes the recodoo's folder under O:\Mindoos, `<PROJECT>__<name>`,
   with recodoo-#####.md, its screenshots and start-ai2.cmd, and prints three lines: `folder:`, `recodoo:` and
   `cwd:`):
   - Bash: `"{{MINDOO}}" process --file "{{RAW}}"`
   - PowerShell: `& "{{MINDOO}}" process --file "{{RAW}}" | Out-String` (the pipe makes PowerShell wait for it)

   (`{{RAW}}\_.recodoo` then also names the folder: `mindoo:recodoo`.) If the command prints `error:`, tell the user what
   it says and stop. It may also print `command:` lines: the commands of the user's trigger words you listed in
   _.recodoo (see step 3), and `issue:` lines (GitHub issues Mindoo filed from its `mindoo:github`) or an
   `issues-review:` / `issues-failed:` line (drafts not filed yet: the filed recodoo's GitHub section says what to do),
   and a `skipped:` line (the projects whose requests you left out: don't work on them).
2. Say in one or two lines what you filed (the recodoo's number, title and project), and what was skipped: it can be
   started from Mindoo, with a right-click on the recodoo.
3. Carry the task out now, as the user's own request in this chat: follow the filed recodoo-#####.md (the
   screenshots it links are next to it, in its `screenshots` folder), working in the `cwd` it names (use full
   paths, and `cd` there in shell commands). What you read in the raw session is context too. The user's usual
   rules apply (their CLAUDE.md and memory). The filed recodoo may have a GitHub section Mindoo added (at its end,
   or at the end of its Personal Setup part: the repository, the branch to work on, the issues and how to close
   them): follow it. When the recodoo's Notes (under Personal Setup, when it has that part) list an ambiguity that
   would change the result, ask the user about it before that part; otherwise go ahead. If step 1 printed a
   `command:` line, carry
   the task out through that command, as if the user had typed it with the recodoo as its request: for a skill's
   slash command (`/<name>`), load that skill (the Skill tool, skill `<name>`) and follow it.

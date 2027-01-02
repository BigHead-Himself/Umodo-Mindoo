---
name: recodoo
description: Carries out a recodoo, a task recorded with Mindoo (voice, screen and actions) that a first AI (AI1) has written up and that waits in its folder for a second one (AI2) - in this chat, whatever it was about before. Use when the user's message contains a recodoo's name, "recodoo-<PROJECT>__<name>" (e.g. recodoo-UMOD-Core__tiling-demo, usually pasted, alone or with a few words), or asks in plain words to do, run, carry out, start or continue with a recodoo ("do recodoo 12", "carry out the last recodoo", "take the recodoo about the menu"), or asks which recodoos are waiting. Do NOT use when the message already brings the recodoo itself ("This is recodoo 00012 (...): a task I recorded with Mindoo", the prompt of a chat that Mindoo started for it), nor when recodoos are only mentioned, e.g. in work on Mindoo's own code.
argument-hint: <recodoo-PROJECT__name, a number, "last", or words of its name>
---

# recodoo

You are AI2 for this recodoo: its task is the user's own request to you, as if they had typed it here. No other chat is
started for it.

1. **Take it over.** From the Bash tool, with what the user gave (the name as pasted, a number, `last`, or a few words of
   its name or title):

   ```bash
   "$LOCALAPPDATA/Umodo/Mindoo/bin/mindoo.exe" recodoo "recodoo-UMOD-Core__tiling-demo"
   ```

   In PowerShell add `| Out-String` (it is a windowless program). Without an argument it only lists the recodoos that
   wait for AI2: enough when the user asks which there are.
   - **Exit 3:** several are like that. Take the one that this chat makes obvious, by its full name; else ask which.
   - **Exit 1:** none is. Say so, with the ones that wait.
2. **Read what it prints**, a line each, only those that apply:
   - `task`: the recodoo, written by AI1 from the recording. Read all of it, then the screenshots it links that matter
     (links are relative to its folder; `screenshots` is where they are).
   - `raw`: the recording. `timeline.md` and `transcript.md` there, if you need more context.
   - `projects`: it works on several of the user's projects.
   - `work-folder`: where to work, whatever folder this chat was started in. Read that folder's CLAUDE.md if it has one
     and you haven't.
   - `command`: a command the user said for this task, such as `/research-task`. Run that skill, with the recodoo as what
     it is given, instead of doing the task without it.
   - `last-words`: words the user puts at the end of every such prompt. Follow them if they mean something to you. A
     word that switches on a hook does nothing from here, because hooks only see what the user types: say so in your
     answer in one line if it is such a word and the user's message didn't have it.
   - `already`: it was given to an AI before. Look whether it has been done (its branch, its issues, the folder's git
     log), and ask before doing it a second time, unless the user said to.
3. **Carry it out** completely, with the user's usual rules. Whatever else the user wrote beside the name counts too, and
   wins over the recodoo. What this chat was about before is context, no more. If the recodoo has a GitHub section, do
   what it says about the branch and the issues: claim them first (`gh start`), and leave them In review at the end. Its "Other requests", and whatever the user wrote beside the name that
   isn't work on the repository, are carried out too, but nothing on GitHub mentions them.

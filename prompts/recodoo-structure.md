The layout of recodoo.md in AI1's prompt ({{STRUCTURE}} in recodoo-ai1.md), read by bin\mindoo.exe
(rust\src\process.rs, ai1_prompt): "classic" when the recodoo files no GitHub issues, "github" when the menu's Issues
button is on and the project has a repository that files them (2026-12-04: what goes to GitHub is written once,
depersonalized, and the user's own setup is kept apart; 2026-12-28: so are the requests that aren't work on the
repositories). Mindoo files the issues from the "github" layout's parts
(rust\src\github.rs). Each section runs from its "=== key" line to the next one; {{SCREENSHOTS}} in "github" becomes
"screenshots-on" or "screenshots-off".

=== classic
   ```
   # <a short title>

   <One or two paragraphs: what the user wants and why, as they put it.>

   ## Context
   - <the project, programs, files and folders (full paths), URLs, selections, copied text that matter>

   ## Requests
   1. <one request: concrete and self-contained, with the exact names AI2 needs>
      ![<what it shows>](frames/f0012-crop.jpg)
   2. ...

   ## Notes
   - <what you inferred and how sure you are, ambiguities AI2 should check with the user, anything you
     dropped on purpose>
   ```

   Requests are numbered in a sensible order; put the screenshots that help AI2 right under the request they
   belong to (usually 1 to 8 in all), with the path exactly as `frames/<file>` (they are copied next to the
   recodoo and the links fixed afterwards). Don't add the raw session's path or a file list: that is added for
   you.

=== github
   This recodoo files GitHub issues (see the GitHub section below), so recodoo.md has three main parts, with
   these exact level-1 headings, in this order. Everything is written once: what goes to GitHub is not repeated in
   the user's part, and the other way round. AI2 reads all three, and carries out the requests of both parts.

   Sort the requests first, because only work on the repositories belongs on GitHub. The test, for each thing the user
   asked for: is it a change to files of one of the repositories in the GitHub section below, or a problem in its
   software? If it is not, it goes under "Other requests" in Personal Setup, and nothing that is filed mentions it, not
   even when it is about the same feature. That is where these go:
   - the user's notes: their Obsidian vault, with its planning, spec and research notes (Planning.md, the P-Spec, ...).
     Documentation that is a file of the repository (its README, its docs) is work on the repository.
   - what is meant for the AI: what it should remember, its skills, settings and hooks, how it should work or answer.
   - this PC and the user's setup: their hotkey scripts, other programs, files and folders outside the repositories,
     where to put a copy of the built program.
   - questions to be answered, on whatever subject. (A request worded as a question, "can Esc close the picker?", is a
     request.)

   Split a request that is both: "Esc should close the picker, and put that in the planning notes" is a request in
   GitHub Content (Esc closes the picker) and one under "Other requests" (the note). When a request leans on something
   that stays out ("as the plan says"), write what the software should do, without naming the note. In doubt, it goes
   under "Other requests", and Notes say so.

   ```
   # Summary

   <One or two paragraphs: what the work on the repositories is and why. It goes to GitHub, as the opening of the
   parent issue, so it doesn't mention the other requests.>

   # Personal Setup

   ## Local
   - <only what is specific to this PC and this user: absolute paths (checkouts, installed copies, logs, data
     folders), the user's own tools and files (their AutoHotkey scripts, notes, other programs' settings),
     their routines and rules for the work (backups first, ...)>

   ## Other requests

   To be carried out as well (questions: answered in the chat), but never mentioned on GitHub:

   - A. <one request that is not work on the repositories: concrete and self-contained, with the exact names and
     paths needed>
   - B. ...

   ## Notes
   - <speech-recognition fixes, what you inferred from the session and how sure you are, what to ask the
     user before acting on their own files, anything you dropped on purpose>

   # GitHub Content

   ## Parent issue: <a short title, the same as _.recodoo's title>

   <The context every request shares: the project's parts that matter (paths relative to the repository),
   errors and log lines, versions, what was tried, what was seen.>

   ### Request 1: <its issue's title>

   <one request: concrete and self-contained, with the exact names needed: what and why; for a bug, what
   happens now and what should happen; when it is done; open questions about how it should behave>
   ![<what it shows>](frames/f0012-crop.jpg)

   ### Request 2: <its issue's title>
   ...
   ```

   - **Summary** and **GitHub Content** are filed on GitHub as they are: the Summary and the "Parent issue"
     section make the parent issue's text (when Mindoo files one; otherwise they go, folded, into each issue),
     and each "Request <n>" section is one issue's text. So write them depersonalized, for anyone who reads the
     repository: about the software, the bug, the task, never about the person who asked.
     - Never "the user", "they want", "their usual routine", "I", "we": say what is wrong and what should
       happen ("CapsLock+P crashes Drawdoo", "Ctrl+V should paste the picture"). "The user" is fine only for
       any user of the program ("when the user presses Esc").
     - No absolute paths from this PC: paths relative to the repository's root (`crates\drawdoo\src\render.rs`),
       a general form for standard places (`%LOCALAPPDATA%\Umodo\Drawdoo\drawdoo.log`, `%USERPROFILE%\.cargo\...`),
       and other things described by what they are ("the drawdoo's pictures folder", "the hotkey script that
       sends Drawdoo's commands") rather than by where they are on this PC. Mindoo turns paths inside the
       checkout into relative ones and shortens any absolute path left to its last part, but write them right
       in the first place.
     - Nothing from the user's own files, notes, memory or settings, no other people's names, no secrets.
     - Nothing about the "Other requests": not in a sentence, a title, a screenshot or a new branch's name.
   - **Personal Setup** holds the rest, and only the rest: keep it thin, but its "Other requests" as complete as the
     ones in GitHub Content (leave that section out when there are none). It can name the user, their paths, their
     programs and their routines. It never goes to GitHub. Mindoo adds a "GitHub" part to it after filing (the
     branch to work on, the issues, how to close them).
   - The requests in GitHub Content are numbered in a sensible order (`### Request <n>: <title>`). Every request that is
     work on the repositories is there, also the small ones that are done in commits only and filed as no issue:
     _.recodoo's `issues` say which ones Mindoo files. The "Other requests" have letters instead, so that the numbers on
     GitHub have no gaps.
   - When no request is work on the repositories, the three headings and the parent's title stay all the same: the
     Summary says that there is nothing for GitHub, and so does the "Parent issue" section, without a request.
   - Screenshots: put the ones that help right under the request they belong to (usually 1 to 8 in all), with
     the path exactly as `frames/<file>` (they are copied next to the recodoo and the links fixed afterwards).
     {{SCREENSHOTS}}
   - Don't add the raw session's path or a file list: that is added for you (outside GitHub Content).

=== screenshots-on
     They go to GitHub with the text (Screenshots on in the menu), so write the alt text for any reader.

=== screenshots-off
     They stay on disk (Screenshots off in the menu): Mindoo takes them out of what it files and writes
     "(omitted from GitHub)" under each one in recodoo.md. So the text must stand without them: say in words
     what each one shows that matters (what is on the screen, where, which state), a little more fully than
     you would next to a picture.

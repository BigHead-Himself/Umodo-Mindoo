What AI1 is told about the `places` of its _.recodoo ({{TARGETS}} in recodoo-ai1.md), read by bin\mindoo.exe
(rust\src\targets.rs): the menu's project/branch pairs (2026-12-25), one of them left to AI1 ("one-auto"), one the user
chose ("one-chosen"), or several; "suggestions" stands for all of them when the user's setting "Selected projects are
suggestions." is on. "others" ({{OTHERS}} in recodoo-ai1.md) is what it does with requests for projects that were not
chosen, when that setting is off. What the pairs' branches mean is in recodoo-github.md. Each section runs from its
"=== key" line to the next one.

=== one-auto
exactly one, the project that the task is about: the user left it to you.

=== one-chosen
exactly one, with the title `{{PROJECT}}`: the user chose it in Mindoo's menu.

=== several
several. The user set {{N}} project/branch pairs in Mindoo's menu, because this one recodoo works on
     several projects, or on several branches of one:

{{PAIRS}}

     Write one place per pair, in the pairs' order. The projects the user chose stay as they are, also when the
     session says little about them. For each AUTO, choose one more project that the session's task works on;
     when there is none, write UNKW (that pair is then left out). Never widen the task to
     fill a pair, and never add projects beyond the pairs.
     In recodoo.md, say for every request which project it is about, and give every project's folder with the
     other paths; the first place's `folder` is the one that most of the work is in.

=== suggestions
one or several. In Mindoo's menu the user selected:

{{PAIRS}}

     That selection is a suggestion: what is selected is the main project, and the recodoo may work on others too. Write
     one place for each project that the session asks to change: the selected ones first, in their order, then every
     other project of the list below whose own files the user asks to change. A project that is only mentioned, compared
     with, or looked at is none of them, and neither is one whose change would only be your idea: in doubt, leave it out
     and say so under Notes. Leave a selected one out only when nothing at all is asked of it. For AUTO, the project is
     the one that the session is about.
     In recodoo.md, say for every request which project it is about, and give every project's folder with the
     other paths; the first place's `folder` is the one that most of the work is in.

=== others
## Requests for projects that were not selected

This recodoo sticks to the projects under `places`, as explained above. Nothing else may be changed for it: no files, no
branches, no commits and no issues of another project. But the user may have asked for that in the session, and it must
not get lost, nor end up in the wrong project.

Look for requests to change **another** project of the list above: one that has to be made in that project's own files.
These don't count: a project that is only mentioned, compared with or looked at; work on the selected project that is
about the other one (a button in the selected app that opens the other app); and what goes under "Other requests" in the
Summary / Personal Setup / GitHub Content layout, when recodoo.md has that one (notes, this PC, questions).

- There are none (the usual case): do nothing about it, and make no folder.
- There are some: leave them out of recodoo.md. No request, no issue and no branch for them, and don't rewrite them
  as work on the selected project. Under Notes, one line for each such project says that something was asked for in it
  and left out, because only the selected projects are worked on. Then write them as a recodoo of their own into the
  folder `{{OUT}}/skipped/` (and nowhere else), which the user can start later:
  - `skipped/recodoo.md`, in the same layout as recodoo.md, written to an AI that knows nothing of this recodoo: with its
    own context, its own request numbers from 1 on, and its screenshots with the same paths (`frames/<file>`);
  - `skipped/_.recodoo`, with the same keys as above, for these requests: its own `title`, `summary` and `mindoo:name`,
    and in `places` one place for each project that was left out, spelt exactly as in the list, with the folder to work
    in in the first of them.
  A request that needs changes in a selected project and in another one is split: each part goes where it belongs, and
  names the other.

{{REPOS}}

=== others-repos
For `skipped/` only, the repositories of the other projects:

=== others-repos-issues
For `skipped/` only, the repositories of the other projects. `skipped/_.recodoo` has a `mindoo:github` of its own, as
the GitHub section above describes it: one entry for each of these repositories that a left-out request is for, with its
`issues` and `"branch"`: `"new:<short-name>"`. (Their open issues are not listed anywhere: don't write `existing`.)

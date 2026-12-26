What AI1 is told about the `places` of its _.recodoo ({{TARGETS}} in recodoo-ai1.md), read by bin\mindoo.exe
(rust\src\targets.rs): the menu's project/branch pairs (2026-12-25), one of them left to AI1 ("one-auto"), one the user
chose ("one-chosen"), or several. What the pairs' branches mean is in recodoo-github.md. Each section runs from its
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

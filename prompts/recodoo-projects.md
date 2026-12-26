What AI1 is told about recodoo.json's "projects" ({{TARGETS}} in recodoo-ai1.md), read by bin\mindoo.exe
(rust\src\targets.rs): the menu's project/branch pairs (2026-12-25), one of them left to AI1 ("one-auto"), one the user
chose ("one-chosen"), or several. What the pairs' branches mean is in recodoo-github.md. Each section runs from its
"=== key" line to the next one.

=== one-auto
a list of exactly one project, the one the task is about: the user left it to you.

=== one-chosen
`["{{PROJECT}}"]`: the user chose it in Mindoo's menu.

=== several
a list. The user set {{N}} project/branch pairs in Mindoo's menu, because this one recodoo works on
     several projects, or on several branches of one:

{{PAIRS}}

     Write one project per pair, in the pairs' order. The ones the user chose stay as they are, also when the
     session says little about them. For each AUTO, choose one more project that the session's task works on;
     when there is none, write `"UNKW"` in its place (that pair is then left out). Never widen the task to
     fill a pair, and never add projects beyond the pairs.
     In recodoo.md, say for every request which project it is about, and give every project's folder with the
     other paths; `cwd` is the folder of the project most of the work is in.

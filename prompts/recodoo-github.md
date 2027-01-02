The wording Mindoo adds about GitHub to recodoos (the menu's Issues button and Branch list; rust\src\github.rs): the
GitHub part of AI1's prompt ({{GITHUB}} in recodoo-ai1.md) and the "GitHub" section Mindoo adds to the filed recodoo
for the chat that carries it out. Each section runs from its "=== key" line to the next one; Mindoo fills in the
{{...}} placeholders.

=== ai1
## GitHub

The GitHub repositories of the user's projects (from their own settings) that this recodoo may be about, checked out on
this PC:

{{REPOS}}

{{BRANCH}}

{{ISSUES}}

Put what this asks for into `_.recodoo` under one key, `"mindoo:github": {"repos": [{"repo": "<owner/name>", ...}]}`:
{{ENTRIES}} You never touch GitHub yourself: Mindoo does, after you.

=== ai1-entries-one
`repos` has exactly one entry, for the repository the task is about (one of the list above).

=== ai1-entries-several
`repos` has one entry for each project/branch pair whose project has a repository in the list above, in the pairs'
order (a pair you left out has none; two pairs on two branches of one repository are two entries).

=== ai1-entries-suggested
`repos` has one entry for each of your `places` whose project has a repository in the list above, in the places' order.

=== ai1-branch-auto
Branch: the user left it to AI (AUTO in Mindoo's menu). Add `"branch"` to the entry in `repos`: `"current"` when the
task continues the work of the branch checked out above (the session's windows, files and words show what the user was
working on), or `"new:<short-name>"` for a new branch made from the default one (a few lowercase words joined with
hyphens, e.g. `new:popup-closes-on-esc`). Never the default branch: the user doesn't commit there unless they choose it.

=== ai1-branch-new
Branch: the user asked for a new branch in Mindoo's menu. Add `"branch": "new:<short-name>"` to the entry in `repos`
(a few lowercase words joined with hyphens, e.g. `new:popup-closes-on-esc`).

=== ai1-branch-pick
Branch: the user chose `{{NAME}}` of `{{REPO}}` in Mindoo's menu (nothing to decide; `repo` is `{{REPO}}`).

=== ai1-branch-several
Branches, one for each of the project/branch pairs the user set in Mindoo's menu:

{{PAIRS}}

=== ai1-branch-others
For every other project that you add: AUTO, left to you.

=== ai1-branch-auto-rule
add `"branch"` to the pair's entry in `repos`: `"current"` when the task continues the work of the branch checked out
in that repository (the session's windows, files and words show what the user was working on), or `"new:<short-name>"`
for a new branch made from the default one (a few lowercase words joined with hyphens, e.g.
`new:popup-closes-on-esc`). Never the default branch: the user doesn't commit there unless they choose it.

=== ai1-branch-new-rule
add `"branch": "new:<short-name>"` to the pair's entry in `repos` (a few lowercase words joined with hyphens).

=== ai1-issues
Issues: the user turned Mindoo's Issues button on, so recodoo.md has the Summary / Personal Setup / GitHub Content
layout described above. Requests worth tracking become GitHub issues, filed by Mindoo with the request's own section
of GitHub Content{{SCREENSHOTS}}; when it files several, a parent issue made of the Summary and the "Parent issue"
section holds them as sub-issues. Not every request: only work that is bigger or has several steps, that the user
wants done later or tracked ("for later", "make an issue", "someday", "track this"), or that needs discussion. Small
things done in this session only go into commits, not into issues. Different requests are different issues, also when
there are many of them: each can then be done on its own, in its own time. So:

- Only requests in GitHub Content become issues, never the "Other requests" of Personal Setup (the user's notes, the
  AI's memory, this PC, questions, ...): no issue for them, and no mention in one, in a title or in a new branch's name.
- Write each request section so it reads well on its own as an issue: what and why; for a bug, what happens now and
  what should happen; when it is done. Exact names, no "AI2 should". Depersonalized as said above, in a private
  repository as much as in a public one: no paths from this PC, no "the user", nothing from the user's notes or
  memory, no other people's names.
- Add `"issues"` to the repository's entry in `repos`, one item per tracked request:
  `{"request": 2, "title": "<the issue's title, under 70 characters>", "type": "Bug" | "Feature" | "Task", "priority": "{{PRIORITY}}", "later": false}`.
  `request` is the request's number (`### Request <n>`). `later`: true when the user wants it filed for later rather than
  done in this session (Mindoo then tells the chat that carries the recodoo out to leave it).
- Sort them: every new one gets a `"priority"` of its own, and one recodoo can have all four. In Mindoo's menu the user
  chose **{{PRIORITY}}** for this one: that is what a request has, unless what was said or shown about it calls for another.
  - `"Urgent"`: only when the user says so ("urgent", "right now", "before anything else").
  - `"High"`: it is to come first or is called important, or something that they rely on is broken, loses data or keeps
    other requests from being done.
  - `"Medium"`: they want it soon, or it gets in their way again and again.
  - `"Low"`: it can wait ("someday", "nice to have").
- `"status"` only when it differs from this: what is done in this session is `"Todo"`, and what is for later `"Backlog"`.
  Something for later that the user wants done next is `"Todo"` too. There is no other one for you.
- Write the requests as requests: what Mindoo does with them (filing, commenting) goes only under `mindoo:github`.
- The open issues are in `{{OPEN_ISSUES}}` (read it). When a request is one of them again, don't file a duplicate:
  `{"request": 3, "existing": 7}` makes Mindoo add the request to #7 as a comment. That one has a priority already: give
  it another only when the user says now that it matters more or less.
- Nothing worth tracking: `"issues": []`.

=== ai1-issues-several
- Several repositories: each tracked request goes into the `issues` of the one repository its change is made in, and
  each repository gets a parent issue of its own when it has several. A request that needs changes in two repositories
  is written as two requests, one for each, that name each other.

=== ai1-issues-file-only
- The issues are only filed this time, for later: nobody carries this recodoo out now, and no commits come of it. So
  **every** request in GitHub Content becomes an issue, the small ones too, whatever is said above about small things.
  Write each so that somebody can start from it in some weeks without the recording, and leave `later` out. They go to
  the backlog; `"status": "Todo"` is for those that the user wants done next.

=== recodoo
## GitHub

- Repository: `{{REPO}}`, checked out in `{{PATH}}` (on `{{CHECKED_OUT}}` when the session was recorded{{DIRTY}};
  default branch `{{DEFAULT}}`).
- Branch to work on: {{BRANCH}}

=== recodoo-several
## GitHub

This recodoo works on more than one repository or branch. Commit each change in the repository it belongs to, on the
branch given for it below.

=== recodoo-same-repo
Two of them are branches of the same repository: do one after the other in its checkout, or use a temporary worktree
if your instructions allow it.

=== branch-pick
`{{NAME}}`, chosen by the user in Mindoo's menu.

=== branch-pick-default
`{{NAME}}`, the default branch, chosen by the user in Mindoo's menu: committing to it is allowed for this recodoo.

=== branch-new
a new branch made from `{{DEFAULT}}`, named `{{NAME}}` (the user asked for a new one in Mindoo's menu).

=== branch-auto-current
`{{NAME}}`, the one checked out: the session continues its work (AI1's choice; the user left the branch to AI).

=== branch-auto-new
a new branch made from `{{DEFAULT}}`, named `{{NAME}}` (AI1's choice; the user left the branch to AI).

=== branch-auto-pick
`{{NAME}}` (AI1's choice; the user left the branch to AI).

=== branch-switch
The checkout was on `{{CHECKED_OUT}}`: switch it only if it has no uncommitted changes. Otherwise leave them alone (no
stash, no discard, nothing carried over): use a temporary worktree if your instructions allow it, or ask the user.
Never commit to `{{DEFAULT}}` unless it is the branch above.

=== branch-link
Make it with `gh issue develop {{FIRST}} --repo {{REPO}} --name {{NAME}} --base {{DEFAULT}}` (it then shows on the
issue), then `git fetch` and switch to it.

=== issues-filed
- Issues Mindoo filed from this recodoo's requests ({{WITH}}):
{{LIST}}

=== issues-failed
- Some could not be filed (see above): tell the user. `"{{MINDOO}}" gh post-recodoo "{{FOLDER}}"` tries again.

=== issues-review
- Issues: drafted, not filed yet ({{WHY}}). Before anything else, show the user `{{DRAFTS}}` (titles, texts,
  screenshots) and ask. Once they agree (after changing the `issues` under `mindoo:github` in `_.recodoo` or the requests if they want),
  file them with `"{{MINDOO}}" gh post-recodoo "{{FOLDER}}"`; if they don't want them, go on without. (They can also
  file them in Mindoo itself: when `mindoo:github` in `_.recodoo` has the issues' numbers, that is done.)

=== issues-none
- Issues: none filed (AI1 found nothing worth tracking; small requests go only into commits).

=== issues-start
- Before you start, say that you are on them, so that no other AI takes them:
  `"{{MINDOO}}" gh start --repo {{REPO}} <n> ...`, with every number above that you will work on, the parent too, but none
  filed for later (in PowerShell: `& "{{MINDOO}}" gh start ... | Out-String`). It sets them to In progress. `taken: #<n>`:
  another AI is on that one, so leave it alone and tell the user; the same goes for `in-review:` and `no-priority:`. What you
  give up again goes back with `gh set --repo {{REPO}} <n> --status Todo`.

=== issues-done
- When a request with an issue is done: commit with `Refs #<n>` in the message (`Fixes #<n>` only when committing to
  the default branch), push as usual, then
  `"{{MINDOO}}" gh done --repo {{REPO}} --path "{{PATH}}" <n> ... --review`. It comments with the branch and the commits that
  name the issue, and sets it to In review: it stays open until the user has tried it. `--build <number>` names the version
  that it can be tried in, `--note "<one line>"` adds a line.
  - The user says that it works: `gh done --repo {{REPO}} <n> ... --worked` closes it. It doesn't: `gh start --repo
    {{REPO}} <n> --mine`, and go on.
  - There is nothing to try (a text, a cleanup, a test): `gh done` without `--review` comments and closes at once.
  - `--open` only comments, for work left to do. Leave the ones filed for later alone.
- Whatever you write on GitHub (notes, comments, issue edits, commit messages) is only about the work on this repository:
  nothing about the "Other requests" above, about whatever else the user asks for in the chat that isn't work on it, or
  about what was done outside it (notes, memory, this PC). It is depersonalized as the issues are: no paths from this PC,
  no "the user". Say in the chat what was done outside the repository.

# Mindoo's settings

Yours are in `%APPDATA%\Mindoo\settings.json`, outside Mindoo's own folder, so that you never share them with Mindoo. The file is in Umodo's format for settings (`formats/settings.md` in Umodo-Core) and holds only what you want otherwise than it comes:

```json
{
  "umodo": "settings/1",
  "of": "mindoo",
  "set": {
    "recodoo/ai1-effort": "high",
    "github/screenshots": true,
    "projects": [
      {"project": "GARDEN", "about": "My garden planner, in C:/Work/garden"},
      {"project": "BLOG", "about": "My blog"}
    ],
    "repositories": [
      {"repository": "me/garden", "project": "GARDEN", "folder": "C:/Work/garden", "issues": true},
      {"repository": "me/blog", "project": "BLOG", "issues": "ask"}
    ],
    "triggers": [
      {"trigger": "summary", "said": ["summary", "summarise this"], "means": "a short summary", "command": "/summary"}
    ]
  }
}
```

A change holds from the next use on; nothing has to be started again. If a sign is missing in the file, such as a comma or a bracket, Mindoo guesses it; what can't be read at all leaves the settings as they were (`state\daemon.log` says both). How everything comes is in [`rust/src/settings.json`](rust/src/settings.json).

Models are `"haiku"`, `"sonnet"`, `"opus"`, `"fable"` or the whole name of one; efforts are `"low"`, `"medium"`, `"high"`, `"xhigh"`, `"max"`. Folders are written with `/`; `home:/` is your own folder.

## What is only yours

| Setting | As it comes | What it is |
| --- | --- | --- |
| `projects` | `[]` | Your projects, in the order in which the menu shows them. Each has a name (`project`) and what AI1 should know to tell it from the others (`about`: what it is, its folders). AI1 chooses among them, and UNKW stands for "none that I can tell". A recodoo's folder begins with the name. |
| `triggers` | `[]` | Words that you say to have something done with a recodoo. Each has a name (`trigger`), the ways in which you say it or speech recognition writes it (`said`), what it asks for (`means`; AI1 reads it) and what the chat that does the task begins with (`command`, such as one of your skills). |
| `repositories` | `[]` | Your repositories on GitHub (`repository`: owner/name), the `project` that each belongs to, its `folder` on this PC, and `issues`: `true` (filed at once, unless "Manual review" is on in the menu), `"ask"` (always shown to you first) or `false` (never). Anybody can read the issues of a public repository. |

## The hidden chats

Claude Code chats without a window. They hear the voice in all modes.

| Setting | As it comes | What it is |
| --- | --- | --- |
| `chats/max-minutes` | `0` | A dictation that somebody forgot is sent by itself after this many minutes. `0`: it goes on until somebody ends it, as every recording does. |
| `chats/ready` | `1` | How many chats are kept ready for the next dictation. A recodoo that is being recorded asks for one more. |
| `chats/max-age-minutes` | `30` | A ready chat that is older is replaced by a new one, so that the account with the most usage left is taken. |

## Tidydoo

| Setting | As it comes | What it is |
| --- | --- | --- |
| `tidydoo/model` | `"haiku"` | The model that tidies the text. The slider in the menu starts here. |
| `tidydoo/effort` | `"low"` | How hard it thinks. |
| `tidydoo/chat-model` | `"haiku"` | The model of the hidden chats themselves, which only listen. A change holds for chats that are started after it. |
| `tidydoo/chat-effort` | `"low"` | And their effort. |

## Markodoo

| Setting | As it comes | What it is |
| --- | --- | --- |
| `markodoo/model` | `"sonnet"` | The model that writes the main ideas in Markdown. |
| `markodoo/effort` | `"medium"` | How hard it thinks. |

## Recodoo

| Setting | As it comes | What it is |
| --- | --- | --- |
| `recodoo/folder` | `"O:/Mindoos"` | Where the recodoos go: a folder with the task for each. |
| `recodoo/raw-folder` | `"O:/Mindoos/raw"` | Where the recordings go once they are over. |
| `recodoo/staging-folder` | `"home:/AppData/Local/Mindoo/raw"` | Where they are recorded: on a fast disk that is always there. |
| `recodoo/voice-chunk-minutes` | `4` | The voice goes to one hidden chat after the other, about this many minutes to each (cut at a pause, with a second of both). |
| `recodoo/fps` | `10` | Pictures per second of the screen recording. |
| `recodoo/audio` | `"default"` | The microphone that goes into `voice.flac`: `"default"` (the one that Windows uses), `"off"`, or the name of one. |
| `recodoo/no-keys-in` | `["KeePass.exe", "KeePassXC.exe", "1Password.exe", "Bitwarden.exe", "CredentialUIBroker.exe", "consent.exe", "LogonUI.exe"]` | While one of these programs is in front, no keys are noted down (passwords). |
| `recodoo/whisper-model` | `"small"` | Whisper finds out after a recording when each word was said. Its model: `"small"`, `"medium"`, `"large-v3"` ... (small and large-v3 are on this disk). |
| `recodoo/whisper-language` | `"en"` | `"en"`, `"pt"`, `"es"` ... or `"auto"`. |
| `recodoo/whisper-device` | `"auto"` | `"auto"` (the less busy graphics card with enough memory free, else the processor), `"cuda:0"`, `"cuda:1"` or `"cpu"`. |
| `recodoo/whisper-align` | `false` | Whether WhisperX places the words instead. In a test, Whisper's own times were closer. |
| `recodoo/whisper-timeout-minutes` | `20` | Whisper is stopped after this many minutes, or as many as the recording is long, if that is more. |
| `recodoo/dual-stage` | `true` | On: AI1, a hidden chat, writes the task down, and AI2, a chat in a window, does it. Off: one AI does both, in a window (`scripts/ai1.ps1`). The menu keeps what was chosen there last. |
| `recodoo/ai2-at-once` | `false` | With Dual Stage on: whether AI2 starts by itself once AI1 is done. Off: the recodoo waits, and `recodoo-<name>` goes to the clipboard for any chat to take it over. The menu keeps what was chosen there last. |
| `recodoo/projects-are-suggestions` | `false` | "Selected projects are suggestions." Off: the task, its issues and its commits stick to the projects that were selected, and what you ask for in others is kept apart (Skipped Projects). On: the selected ones are only the main ones, and the AI also works on others that you mention in the recodoo. It could end up working on projects that you didn't mean: you must trust its judgement. Umodo has it in the settings of Mindoo, and what is set there counts. |
| `recodoo/ai1-model` | `"opus"` | The model that writes the task down. The slider in the menu starts here. |
| `recodoo/ai1-effort` | `"xhigh"` | How hard it thinks. |
| `recodoo/ai1-timeout-minutes` | `45` | The hidden AI1 is stopped after this many minutes. |
| `recodoo/ai2-model` | `"opus"` | The model that does the task (with Dual Stage off, both). `""`: the one that the account uses. |
| `recodoo/ai2-effort` | `"xhigh"` | How hard it thinks. `""`: as the account has it. |
| `recodoo/default-folder` | `"home:/"` | Where AI2 works if AI1 names no folder. |
| `recodoo/chat-start` | `"project"` | Where AI2's chat starts: `"project"`, the folder that AI1 names (Claude Code's /resume then lists the chat only there), or `"default-folder"`, so that all of them are listed in that one folder. The prompt says which folder to work in. |
| `recodoo/chat-words` | `""` | Words at the end of the prompt of the chat that does the task, such as one that a hook of yours reacts to. |

## GitHub

For recodoos, and for `mindoo gh`. Mindoo uses the GitHub CLI (`gh`), logged in as you, and keeps no password. How it says things: `prompts/recodoo-github.md`.

| Setting | As it comes | What it is |
| --- | --- | --- |
| `github/issues` | `false` | Whether the Issues button is on at first. The menu keeps what was chosen there last. |
| `github/screenshots` | `false` | Whether issues carry the screenshots of the recodoo. Off: they stay on this disk, and AI1 describes them in words. The menu keeps what was chosen there last. |
| `github/file-only` | `false` | The issues are filed, and nobody works on them until you say so. There is no Dual Stage then. The menu keeps what was chosen there last. |
| `github/manual-review` | `false` | Off: the issues are filed as soon as AI1 has written the task down. On: they wait until you have read them and choose "File its issues" for that recodoo. The menu keeps what was chosen there last. |
| `github/priority` | `"low"` | The priority that issues have unless something else is said: `"urgent"`, `"high"`, `"medium"` or `"low"`. Each recodoo starts with it, the menu can change it for one of them, and AI1 gives single issues another one when what you said calls for it. |
| `github/label` | `"from-recodoo"` | A label for all issues that a recodoo files. `""`: none. |
| `github/parent-min` | `3` | With this many new issues or more, a recodoo files one above them that says what they have in common. 0: never. |
| `github/fetch-minutes` | `10` | `git fetch` before the list of branches is shown, at most every this many minutes per repository. 0: never. |
| `github/pause-seconds` | `1` | Between two issues or comments. GitHub limits how fast they may come. |

## The menu

| Setting | As it comes | What it is |
| --- | --- | --- |
| `menu/models` | `["haiku", "sonnet", "opus", "fable"]` | The steps of the model sliders. |
| `menu/efforts` | `["low", "medium", "high", "xhigh", "max"]` | The steps of the effort sliders. |
| `menu/keep-after-hotkey` | `false` | Whether the small menu stays after something that was started with a hotkey. |

## What was selected

Before a mode starts, the selection of the window in front is copied. It tells the AI what is talked about.

| Setting | As it comes | What it is |
| --- | --- | --- |
| `selection/copy` | `true` | Whether that is done. |
| `selection/skip` | `["blender.exe"]` | Not in these programs. |
| `selection/line-copy` | `["code.exe", "cursor.exe", "obsidian.exe", "windsurf.exe"]` | These programs copy the whole line if nothing is selected. One line then counts as nothing, and the clipboard is put back. |
| `selection/terminals` | `["WindowsTerminal.exe", "conhost.exe", "OpenConsole.exe", "wezterm-gui.exe", "alacritty.exe"]` | Here the text is asked for in another way, because Ctrl+C would stop what is running. |
| `selection/wait-ms` | `450` | How long to wait for the clipboard, in milliseconds. |
| `selection/max-chars` | `20000` | At most this many letters are passed on. |

## For tests

`MINDOO_SETTINGS` names another file. `MINDOO_SET_RECODOO_CHAT_START`, the name of a setting in capitals with `_`, sets one for a program and the ones that it starts.

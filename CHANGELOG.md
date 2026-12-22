# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## Unreleased

## [worklog-v0.22.1] — 2026-12-22

### Fixed

- **worklog:** `wl codex -- <args>` (and `claude`, `agent`) passes every argument to the agent, as the `Task id must come before agent options` error suggests: the leading `--` was dropped, so an argument could still be read as a task id.

## [critique-v0.5.1] — 2026-12-22

### Changed

- **critique:** The Homebrew formula no longer conflicts with the deprecated `dz-review` one: both can be installed.

### Fixed

- **critique:** `critique review` no longer overwrites a file changed on disk while it waits for answers, for instance saved by an editor: it leaves the file as it is and fails (`<file> changed during the review`). The answers given for that file are not applied.

## [worklog-v0.22.0] — 2026-12-21

### Migration

- **worklog:** `wl` is ported to Rust. It is installed by the new Homebrew formula `worklog`, whose `worklog` binary comes with a `wl` link; the `wl` formula (the Deno build) is deprecated: `brew uninstall wl`, then `brew install worklog`. Builds for macOS arm64 and Linux x86_64/arm64 (no Intel Mac build); the Windows binary is on the GitHub release. Release tags are now `worklog-vX.Y.Z`. Existing `.worklog/` directories are read and written as before.
- The Deno implementation and the JSR package `@dohzya/tools` (last version 0.11.1) are no longer maintained and were removed from the repository: no new JSR or Deno binary releases.

### Changed

- **worklog:** A native binary: commands start much faster than the Deno build.
- **worklog:** `--version` prints `worklog X.Y.Z` (it printed `wl X.Y.Z`). Help and shell completions come from another CLI library, so their text differs (regenerate installed completions); `completions` also supports `elvish` and `powershell`. The generated completions cover both `worklog` and `wl`, and the Homebrew formula installs them (bash, zsh, fish).
- **worklog:** Concurrent commands no longer lose updates: each command holds an exclusive lock on the worklogs it writes (`<worklog>/.lock`, released by the system if the process dies), waiting up to 10 s, then failing with `io_error`. The Deno build only locked `todo set`.
- **worklog:** The interactive task picker (no task id given, on a terminal) filters the tasks as you type.
- **worklog:** `wl run` exits with the status of the command it ran (it always exited 0), after printing `Ran task <id> (exit code: N)` as before. `wl run --create <name> <cmd>` creates the task and runs the command (it always failed with `Create task function not available`).
- **worklog:** `wl claude <id> -- <args>` (and `codex`, `agent`) passes the arguments after `--` to the agent; they were dropped.
- **worklog:** `wl claude`, `wl codex` and `wl agent` take `--model <model>` and pass it to the agent, before or after the task id. `--advisor <model>` stays a `wl claude` option. They pass the other options to the agent too, also before the task id (`wl codex --foo`), where the Deno build refused them; but a task id given after such an option is `invalid_args` (`Task id must come before agent options`), as wl cannot tell it from the option's value; a leading `--` passes every argument to the agent.
- **worklog:** `wl list <pattern>` lists the tasks tagged with the pattern together with those of the scope it names (by path or id) and of the scopes whose entry carries the tag; when any task had the tag, the scope was ignored.
- **worklog:** `wl todo set <task> <todo> text=...` renames the todo (it stored a `[text:: ...]` field), and an unknown `status=` value is `invalid_args` (it printed `todo updated` and changed nothing).
- **worklog:** `wl import` and `wl scopes assign` copy the whole index entry of a task, so its tags, links and parent are kept (imported subtasks were listed as top-level tasks).
- **worklog:** Scopes are scanned in name order, so `scopes list` and the scoped listings are in the same order on every machine (it was the file system's order).
- **worklog:** `wl meta <id>`, which lists the metadata of a task, no longer rewrites its file (it added `metadata: {}`).
- **plugins:** The `wl` and `md` wrappers of the skills run the installed `worklog` and `markdown-surgeon` binaries instead of the JSR package through Deno; the review workflow skill names `critique`.
- **worklog:** The example of a good learning in the `checkpoint --agent` and `done --agent` synthesis prompt no longer mentions Deno.

### Fixed

- **worklog:** A scope created by `scopes add`, `scopes sync-worktrees` or `scopes export` got an index without `version`, and the next command "migrated" it, replacing every task name with its description and clearing `started_at`. New scope indexes carry their version, and the migration only touches real v1 entries (those without a name).
- **worklog:** `wl traces update` rewrites only the heading of the trace; it rewrote the whole task file, losing `cancelled_at`, unknown frontmatter keys and the blank lines between entries.
- **worklog:** `--purge-ttl 0` is `invalid_args`, a `--worklog-dir` whose parent does not exist is created by `init` and `not_initialized` for the other commands, and `-C` to a missing directory is `io_error`: all three crashed with a stack trace.

## [markdown-surgeon-v0.11.0] — 2026-12-21

### Migration

- **markdown-surgeon:** `md` is ported to Rust. It is installed by the new Homebrew formula `markdown-surgeon`, whose `markdown-surgeon` binary comes with an `md` link (`--version` still prints `md X.Y.Z`); the `md` formula (the Deno build) is deprecated: `brew uninstall md`, then `brew install markdown-surgeon`. Builds for macOS arm64 and Linux x86_64/arm64 (no Intel Mac build); the Windows binary is on the GitHub release. Release tags are now `markdown-surgeon-vX.Y.Z`.
- The Deno implementation and the JSR package `@dohzya/tools` (last version 0.11.1) are no longer maintained and were removed from the repository: no new JSR or Deno binary releases.

### Added

- **markdown-surgeon:** `md compare <A> <B>` compares two MRFI references and `md rank <TARGET> <CANDIDATE>...` (`--stdin` for more candidates, one per line) orders candidates by proximity to a target, both without reading a document and with `--json`. The verdicts go `same`, `likely`, `possible`, `incomparable`, `unrelated`; an invalid reference is the verdict `invalid`, not a failure. `md agent-instructions` describes them.

### Changed

- **markdown-surgeon:** A native binary: commands start much faster than the Deno build. Help and shell completions come from another CLI library, so their text differs (regenerate installed completions); `completions` also supports `elvish` and `powershell`. The generated completions cover both `markdown-surgeon` and `md` (their zsh function is `_markdown-surgeon`, it was `_md`), and the Homebrew formula installs them (bash, zsh, fish).
- **markdown-surgeon:** Breaking: headings and sections follow CommonMark instead of a line regex. CRLF and CR files have headings (they had none); setext headings (`Title` then `===` or `---`) count, so a text line right above `---` is an H2, not followed by a rule; `#` headings may be indented by 1 to 3 spaces, and a lone `#` is a heading with an empty title; `#` followed by a no-break space, lines indented by 4 spaces or more and headings inside HTML blocks, comments or `<pre>` are not headings; a code fence closes only with the same character, at least as long and without info string, and an inline ``` opens none. Section ids are computed as before, but a heading that appears or disappears shifts the ids of the later headings with the same level and title.
- **markdown-surgeon:** Frontmatter is a `---` block on line 1, closed by `---` or `...` (a `...`-closed block was plain Markdown); a `---` block elsewhere is plain Markdown.
- **markdown-surgeon:** Breaking: `md meta` edits the frontmatter in place: comments, quoting, anchors, key order and the rest of the block are kept (it re-serialized the whole block). It refuses to write, with `parse_error`, a frontmatter it cannot parse, one that is not a mapping or that has duplicate keys (they were read as `{}`, then overwritten), an edit that would not read back as intended, and an edit inside an anchored mapping aliased elsewhere. A missing parent of a key path is always created as a mapping (`a.0` gives `{a: {"0": v}}`), and an index past the end of a sequence is an error. Deleting the last key removes the block and one blank line after it.
- **markdown-surgeon:** `md write` with the current body is a no-op, blank lines around the body ignored (it forced a blank line after the heading, and `write ""` emptied a one-blank-line body).
- **markdown-surgeon:** `md write` and `md append` read one trailing line ending of their content as the end of its last line, not as an empty line; `append` leaves exactly one blank line before the new text (none in an empty file, which got a leading blank line), ends text appended at the end of the file with a line ending, adds a blank line before a setext heading that follows, counts the inserted lines in its report, separator included, and always reports the id of a created section (it could print `-`).
- **markdown-surgeon:** Edits keep the dominant line ending of a CRLF or CR file and convert the inserted text to it; `md read` prints such a section with LF line endings.
- **markdown-surgeon:** `md ref` and `md resolve` read CRLF and CR files like LF ones (headings found, offsets and hashes on the normalized text), so converting the line endings of a file alone no longer changes the evidence of its references.

## [recap-v0.6.0] — 2026-12-21

### Migration

- **recap:** `recap` is ported to Rust. The Homebrew formula keeps its name (`brew upgrade recap`) and now installs the Rust build. Builds for macOS arm64 and Linux x86_64/arm64 (no Intel Mac build); the Windows binary is on the GitHub release.
- The Deno implementation and the JSR package `@dohzya/tools` (last version 0.11.1) are no longer maintained and were removed from the repository: no new JSR or Deno binary releases.

### Changed

- **recap:** A native binary: it starts much faster than the Deno build. Help and shell completions come from another CLI library, so their text differs (regenerate installed completions); `completions` also supports `elvish` and `powershell`. The Homebrew formula installs them (bash, zsh, fish).
- **recap:** `dotenv:` files are loaded, as documented (they were parsed but never used): in order, the first file wins for a variable and the system environment wins over the files; `${VAR}` in `value:` looks in the section `env:`, then the system environment, then the files, and the file variables are exported to every command. Relative paths are resolved against the run directory (`-C`); a missing file is ignored.
- **recap:** A relative section `cwd:` is resolved against the run directory (`-C`, like `git -C`) instead of the process working directory.
- **recap:** `ref:` can reference the sections of every ancestor level, the built-in defaults included, nearest level first (only the direct parent level before); `ref: "*"` still expands the direct parent list only.
- **recap:** A `sections:` list replaces the parent's sections only when it defines at least one entry that is not an alias; an alias-only or empty list left no section at all. Its aliases are registered in any case.
- **recap:** Shell sections run through `sh -c` (the Deno build used its own cross-platform shell), with stdin closed.
- **recap:** `max_lines` must be an integer (a decimal number was accepted).

### Fixed

- **recap:** A section `cwd:` naming a missing directory is a section error (`[id] error: Failed to launch command because the cwd does not exist (...)`); the whole command crashed.
- **recap:** Config errors of `config show` and `config files` print `recap error: <message>` and exit 1, instead of a stack trace.

## [critique-v0.5.0] — 2026-12-21

### Migration

- **critique:** `dz-review` is ported to Rust and renamed `critique`. It is installed by the new Homebrew formula `critique`; the `dz-review` formula (the Deno build) is deprecated: `brew uninstall dz-review`, then `brew install critique`. Builds for macOS arm64 and Linux x86_64/arm64 (no Intel Mac build); the Windows binary is on the GitHub release. Release tags are now `critique-vX.Y.Z`. The VS Code extension is attached to the release as a `.vsix` (`code --install-extension <file>.vsix`).
- **critique:** reads nothing named after dz-review. Rename the project state by hand: `.dz-review/` → `.critique/`, `.dz-review-ignore` → `.critique-ignore` (same formats, review ids are kept), and the variables `DZ_REVIEW_STATE_DIR` → `CRITIQUE_STATE_DIR`, `DZ_REVIEW_IGNORE_FILE` → `CRITIQUE_IGNORE_FILE`.
- The Deno implementation and the JSR package `@dohzya/tools` (last version 0.11.1) are no longer maintained and were removed from the repository: no new JSR or Deno binary releases.

### Added

- **critique:** Entries of the reference map (`reference-map.json`) record when they were created (`createdAt`) and since when no item of their file uses them any more (`orphanedAt`, removed if the item comes back), in unix seconds. Existing entries get no creation date. A command run after items were removed (`agent apply`, `agent clean`) now writes the map to record this.
- **critique:** Stale reference-map entries are purged automatically: whenever a command writes the map, entries of files that no longer exist are marked orphaned, and entries orphaned for 90 days or more are dropped. `--ids-ttl <days>` or `CRITIQUE_IDS_TTL_DAYS` changes the delay; 0 disables the purge.
- **critique:** `critique ids list [--json]` shows the reference-map entries with their file, lines and dates; `critique ids purge [--dry-run] [--json] [--older-than <days>]` removes orphaned entries right away (items gone, files missing), all of them unless `--older-than` is given, and lists what it removed.
- **vscode:** The review panel records the same reference-map dates for the open file and purges orphaned entries the same way when it writes the map; the new `dzMdReview.idsTtlDays` setting (else `CRITIQUE_IDS_TTL_DAYS`, else 90 days, 0: never) sets the delay.
- **critique:** `critique agent apply <id> --remove` deletes an annotation and the blank space around it, without applying or cancelling it. `--remove` cannot be combined with `--replace`; `--replace ""` is still refused.
- **critique:** A `ref:` target can point at a review item with a `!<id>` hint: `source.md:82!rvw_5SUMpH`, `source.md!5SUMpH` (no line range needed) or `!5SUMpH` for the document holding the reference, combinable with `~<mrfi>` and `^stable-id`. The id may be any unique prefix (case-insensitive, with or without `rvw_`), such as the short id `critique list` shows. `critique ref check` reports an unknown or ambiguous id, and an id that belongs to another file than the target, naming that file. Only the ids of the target file and those already recorded in the project's reference map are known: the message for an unknown id says so and suggests `critique list <file>` on the file holding the item. `ref list --json` shows it as `reviewId`. A second `~` (`file~~<id>`), which was read as a review id by accident, no longer is.
- **critique:** `critique ref check` reports text left after a target that is not a hint (`file.md:3 junk`, `file.md:3~~<id>`, prose after an inline `ref:` on the same line) as an invalid target naming that text, instead of ignoring it.
- **critique:** A backslash escapes a marker character in a `ref:` target path (`\!`, `\~`, `\^`, `\;`, `\\`): `a\!b.md:3` points at the file `a!b.md`. Other backslashes, as in `C:\foo.md`, are kept. The VS Code hover and go-to-definition follow.
- **vscode:** Hovering a `ref:` target that only names a review item (`!<id>`, no line range) shows the target; the reference data of the extension carries the `!<id>` hint as `reviewId`.
- **critique:** Block delimiters can be escaped inside review text: a backslash before the last character of a closer (`--\>`, `??\}`, `++\}`...) or after the first character of an opener (`<\!--`, `{\??`, `{\++`...) makes it plain text, also for HTML renderers. Message bodies (`list --json`, `agent show`, `agent status`, the VS Code panel) and summaries read it with one backslash less (`--\>` reads `-->`); the block itself, its id and `rawHash` keep the text as written.
- **critique:** `critique check [file...] [--json] [--strict]` checks the review syntax: errors for an unclosed block and for a timestamp that is no date (exit status 1), warnings for a delimiter of another block type left unbalanced inside a block, a closer outside any block, a former colon marker (`@me:`), a code fence no line closes (`unclosed-fence`: the rest of the file is code), a `%` after a marker that is no timestamp, a timestamped bare `@`, and the `ref:` targets `ref check` calls invalid (`--strict` fails on warnings too). Output is `file:line:column severity code message`; without file, session or Git worktree it fails like `list`. `session done` runs the same check on the session files: errors are guardrail failures, warnings are listed under `check warnings` (`checkWarnings` in `--json`). Like the scanner, the check skips Markdown code outside blocks.
- **critique:** Inside `<!-- -->`, `{?? ??}` and `{>> <<}` blocks, a backslash at the end of a line continues it: the backslash, the line break and the blanks around them read as one space (`question \` then `next` reads `question next`), so a wrapped conversation stays inline (a reply goes on its last line), and its messages, summary, id and `rawHash` are those of the joined text. In a comment, the summary, id and `rawHash` use the joined text too. Outside these blocks, and in CriticMarkup changes (`{++ ++}`...), a trailing backslash keeps its Markdown meaning (a hard line break). Stamping and timestamp conversion treat a continuation after a marker as a blank. An inline `ref:` statement ends at a continuation as at a line end.
- **vscode:** Review-syntax problems show in the Problems panel and as squiggles, the same as `critique check` reports (source `critique`, the check code, errors and warnings): an unclosed block, a closer outside any block, an unbalanced delimiter, a former colon marker, a timestamp that is no date, an invalid `ref:` target... They appear when a Markdown document opens and refresh 250 ms after the last edit.

### Changed

- **critique:** A native binary: commands start much faster than the Deno build. Help and shell completions come from another CLI library, so their text differs (regenerate installed completions); `completions` also supports `elvish` and `powershell`. The Homebrew formula installs them (bash, zsh, fish).
- **critique:** `now --date` accepts ISO 8601 dates only (`2026-12-21`, `2026-12-21 10:00`, `2026-12-21T10:00:00+01:00`...); the Deno build also took the other forms JavaScript's `Date` parses, such as `Dec 21 2026`.
- **critique:** On a terminal, `critique review` reads each answer as a plain line: the arrow keys and the history of the Deno build (Node's `readline`) do not edit it. Driven by a pipe, it reads one line per answer too, so a script can wait for each prompt.
- **vscode:** Hover and go-to-definition on a `ref:` target resolve its file through the same core as `critique ref list`: a bare path (`x.md:3`) is relative to the Git root of the workspace, as for the CLI run there (it was relative to the document's folder; `./` and `../` still are, and outside Git so are bare paths), and an untitled document resolves against the workspace folder (it gave a path relative to nothing). The Git root is the workspace's, also for a document outside it (another root of a multi-root workspace, a file of another repository): there a bare path resolves against the workspace's Git root too, as for `critique` run from the workspace (it was the document's folder). `.\x.md` and `..\x.md` stay relative to the document's folder, as `./x.md` and `../x.md`. A path starting with `\` (`\x.md`, `\\server\share\x.md`) is absolute and kept as written, as in the CLI on Windows (it was relative to the document's folder). The hover excerpt is cut and limited by the core too: a target with lone-CR line endings now shows one line per line (it showed one long line).
- **critique:** A `ref:` target path starting with `.\` or `..\` is relative to the document's folder, as `./` and `../` (in a Git repo it was relative to the Git root).
- **critique:** A `ref:` target path starting with a drive letter and a separator (`C:/x.md`, `C:\x.md`) is absolute on every platform, as the VS Code extension reads it; on Unix it was joined to the document's folder (`ref list --json` showed `<dir>/C:/x.md` as `targetFile`).
- **vscode:** "Convert Review Timestamps" replaces only the timestamp values it converts instead of the whole document, so the rest of the text, and what VS Code keeps on it (cursor, selections, folds), is left alone. The converted text is unchanged.
- **critique:** `review` `d` deletes an item with the whitespace it leaves, as `agent apply --remove` and `agent clean` do (it left the item's blanks and its empty line), and all three follow one improved rule: an item alone on its line goes with its indent and trailing blanks (an indented one left its indent on the next line, one followed by text joined the line before), one blank line is left where it sat between two paragraphs (two were left) and none at the start or the end of the document, and an item sharing its line with text goes with the blanks between them and those that would end the line.
- **vscode:** "Delete conversation" (command and review panel) goes through the same core as `critique review` `d`, with the same whitespace rule: a conversation ending a line no longer joins that line with the next one (`- item <!-- @agent x -->` then `next` gave `- item next`) nor leaves a trailing blank (`a <!-- x -->` gave `a`), an indented one no longer leaves its indent on the next line, one at the end of the document no longer leaves blank lines, and a document with lone-CR line endings is handled like the others.
- **critique:** A reply holding a line break (`agent respond -m $'a\nb'`) gives an inline conversation the line shape (one message per line, as expanding it does) instead of being appended inline with a raw line break, and its line breaks are written with the block's line ending, else the document's (CRLF files no longer get LF lines).
- **vscode:** A review panel reply on several lines does the same (it was written inline with a raw line break since the panel reply moved to the core).
- **critique:** A message marker written right against a delimiter of its block is a marker. Against the closer, it has an empty message: `<!-- @agent q @me-->` reads as `<!-- @agent q @me -->` (a `wip` conversation, no longer an open one whose `@agent` message is `q @me`), `{?? @agent q @me??}` likewise, and `@me%<ts>-->` carries its timestamp; HTML also ends a comment at `x-->`. Against the opener: `<!--@me x -->` reads as `<!-- @me x -->` (a conversation, no longer a plain comment) and `{??@agent q ??}` is a conversation, no longer a discussion. Only the block's own delimiters count (`@me??}` inside `<!-- -->` stays text, and so does a `<!--@me` quoted inside a CriticMarkup change). `check` no longer has the `glued-marker` warning: it reports the former colon form, a timestamped bare `@` or a `%` that is no timestamp there as anywhere else; stamping (`timestamp`, `session start`) stamps such markers (`<!--@me%<ts> x -->`, `@me%<ts>-->`). Ids already in the reference map are kept; without one, such a block gets a new id (it was no item, its kind or first message changes, or the glued timestamp anchors it), and so may a conversation with the same first message after it (twins are numbered in order); the `rawHash` changes where a glued timestamp is now ignored.
- **vscode:** The panel, the decorations, the navigation and the commands read a marker glued to its block's opener or closer the same way (`<!--@me x -->` is a conversation, `<!-- @agent q @me-->` a `wip` one ending with an empty `@me` message); expanding or compacting no longer escapes a marker glued to the opener (`<!--@me x @agent q -->` gave `\@me x`, text); cmd+alt+enter in edit mode reuses that message and writes the blank its body needs (`@me |-->`), as it now does for an empty message ending its line.
- **vscode:** Syntax highlighting reads roles as the core does: a role is coloured when it follows a blank or its block's own opener and ends at a blank or its block's own closer (`<!--@me x`, `q @me-->`, `{?? q @me??}`), no longer before the other block's closer (`@me??}` inside `<!-- -->`) nor glued to a word or a backslash (`me@me`, `\@me`); a comment whose only `@` is inside a word (`<!-- mail me@me -->`) is no longer coloured as a conversation.
- **vscode:** "Add ok" (command and review panel) and "Remove ok" go through the same core as `critique review` `o`. An `ok` is written as a reply is: a conversation spanning lines gets it on a line of its own (`<!-- @agent q\n@me a -->` gave `@me a @me ok -->`), indented like the last message or the closer's line, with the block's line ending (CRLF), without the blanks left at the end of the line it breaks, and a trailing backslash kept as text. Filling an empty last message from the panel no longer moves the cursor, and in a `{?? ??}` spanning lines no longer leaves a blank after `ok`. Removing an `ok` alone on its line also removes the blanks after it; removing one glued to the closer keeps a blank before the closer.
- **critique:** The `review` key `o` on a conversation ending with an empty human message fills it (`@  ??}` becomes `@ ok ??}`, its marker kept) instead of appending `@me ok` after it, and removing an `ok` alone on its line removes the whole line, so the closer keeps its own indent (it took the indent of the removed line).
- **critique:** A reply written on its own line (`agent respond`, the `review` reply and `ok`) is indented like the last message when that one starts its line (it took the indent of the closer's line), and a reply inserted where the closer shares its line with text no longer leaves the blanks of that text at the end of the line it breaks.
- **vscode:** The review panel lists items through the same core as the `critique` CLI. Newly assigned item ids now match the CLI's and no longer depend on the panel filter; ids already stored in the reference map are kept.
- **vscode:** A `{?? ??}` block without `@agent`/`@me` markers is shown as a discussion, as in the CLI, instead of a conversation.
- **vscode:** Short item ids are unique across every file of the project's reference map, not only within the open file.
- **vscode:** Annotations nested inside a conversation or an HTML comment are no longer listed as separate items, as in the CLI.
- **vscode:** The review panel stores its reference map in the `critique` CLI's state directory: the new `dzMdReview.stateDir` setting, else `CRITIQUE_STATE_DIR`, else `.critique/` at the Git root. A legacy `.dz-review/` is no longer read.
- **vscode:** "Convert Review Timestamps" only rewrites the timestamps of `@agent`/`@me`/`@` markers (followed by a space or the end of the text) of `{++%ts|` style annotation prefixes and of `ref%ts:` reference prefixes, as `critique timestamp` does. It no longer rewrites any other `%` followed by 8 letters or digits, such as `50%discount` or a URL escape like `%20bcdefgh`.
- **vscode:** The timestamp hover follows the same rule: it shows a date on marker, annotation-prefix and `ref%ts:` timestamps only, no longer on `50%discount` or `%20bcdefgh`.
- **critique:** `dz-review` is ported to Rust and renamed `critique`: the binary is `critique`, with the same commands. Breaking: its state directory is `.critique/` (at the Git root, else the current directory; `--state-dir` or `CRITIQUE_STATE_DIR`) and its ignore file `.critique-ignore` (`--ignore-file` or `CRITIQUE_IGNORE_FILE`). Nothing named `dz-review` is read any more: an existing `.dz-review/` directory or `.dz-review-ignore` file is ignored even when the new one is absent, and so are `DZ_REVIEW_STATE_DIR` and `DZ_REVIEW_IGNORE_FILE`; rename them to keep a session and the reference map (item ids). For scripts that still expect `dz-review`, `CRITIQUE_COMPAT_DZ_REVIEW=1` restores the legacy identity (name in messages and `agent-instructions`, `.dz-review` defaults, `DZ_REVIEW_*` variables read after their `CRITIQUE_*` counterparts).
- **critique:** `critique timestamp` and the timestamp normalization of `session start` / restoration of `session done` also convert the `ref%ts:` prefix of reference blocks (`<!-- ref%ts: file.md:3 -->`), which they used to leave in its original encoding. These prefixes also count in the detected format (`critique timestamp --format-info`, the format `session done` restores). A bare `ref:` is still not stamped.
- **critique:** Item ids and `rawHash` no longer depend on the format of an embedded `ref%ts:` reference prefix: its value is ignored like the other review timestamps. The id of an item without its own timestamp that embeds such a prefix (in its text, or in the first message of a conversation) changes once unless the reference map already holds it; the VS Code panel follows.
- **critique:** Item ids follow their item when lines are inserted or deleted above it: a reference-map entry whose locator still points elsewhere is no longer given to another item at the same lines, so two items no longer swap ids. A duplicated block gets its own id instead of its original's, and when several stored locators match one item the closest is tried first. The VS Code panel follows.
- **critique:** A lone CR ends a line like LF and CRLF: a CR-only file is no longer read as a single line, which moves line numbers, context and ids. Locators of items in CRLF or CR files are computed on normalized line endings, as `md ref` does, and `rawHash` ignores line endings, so converting a file between CRLF and LF no longer makes its multi-line items look modified (a session started before reads them as modified once). The VS Code panel follows.
- **critique:** Short item ids are unique across every id of the project's reference map (all files) plus the ids shown, as in the VS Code panel, instead of only across the items a command shows: the CLI and the panel show the same short id, which may be longer than before when another file holds a close id.
- **critique:** Item ids and reference-map paths no longer depend on the working directory: they are computed from the path relative to the project root (the Git root, else the folder holding the state directory), so a command run from a subdirectory gives the same ids, and `ids purge` or the automatic purge no longer takes live entries for missing files. Items whose ids were assigned from a subdirectory get new ids once.
- **vscode:** The review panel names a document relative to the Git root (else the folder of its state directory), as the CLI does, instead of relative to the workspace folder, so ids match the CLI's when the workspace is a subfolder of the repository.
- **critique:** Any prefix of an item id, with or without `rvw_`, selects it in `agent show`, `agent respond`, `agent apply` and acknowledgements, so the longer short ids the VS Code panel may show are no longer "not found".
- **critique:** Breaking: a marker written with a colon (`@me: y`, `@agent: q`, `@: d`) is no longer a marker. A marker is `@agent`, `@me` or `@`, optionally `%<ts>`, followed by a blank or the end of the content, so `<!-- @agent: q -->` is a plain HTML comment and `{?? @me: a ??}` a discussion. A colon after the blank is message text (`@agent : b` has the body `: b`, which changes its id). Stamping (`session start`, `critique timestamp`) leaves the colon form alone instead of writing `@me%<ts>: y`, which made the conversation vanish. The VS Code extension follows the same rule.
- **critique:** Breaking: only `??}` closes a `{??` block; `?}` is plain text. `{?? @me a ?} b ??}` is one conversation up to `??}` (message `a ?} b`) instead of a conversation ending at `?}`, and a `{??` closed only by `?}` is no longer an item. The VS Code extension already read it this way.
- **critique:** Breaking: review syntax inside Markdown code is no longer read. Outside review blocks, fenced code blocks (`` ``` `` or `~~~`, up to 3 spaces of indentation, to the closing fence or the end of the file) and inline code spans (`` `{++` ``; a span never runs past a blank line, a fence or a line opening `<!--`) hold no item, marker, timestamp or `ref:` statement: `list`, ids, stamping (`session start`, `critique timestamp`), the timestamp conversion, references and `critique check` skip them, so ``Use `{++` to add.`` is no longer an unclosed block failing `session done`, and a Mermaid `A --> B` no dangling closer. An item that was only quoted in code disappears, which shifts the ids of the later items of its file that have no reference-map entry. With an existing reference map, the id of such a vanished item can also pass to another item of the same kind through the closest-reference pass of the map (a one-time effect on upgrade). Inside a review block, backticks stay plain text: delimiters there still need escaping (`--\>`). Indented (4-space) code blocks are not recognised.
- **critique:** `agent respond` no longer refuses a message holding `<!--` or `-->`: replies (`agent respond`, the `review` reply) escape the delimiters that would break their block (the block's own opener and closer, other block delimiters left unbalanced, already escaped ones), so `-m "use --> here"` writes `use --\> here` and reads back as typed. A complete quoted block such as `{>> x <<}` is written as is.
- **vscode:** Conversation decorations (state backgrounds, delimiters, roles, `ok`, gutter icon) come from the same core as the `critique` CLI, so they mark exactly the conversations `critique list` reports: a conversation inside a CriticMarkup change (`{++ <!-- @me x --> ++}`) and review syntax in Markdown code are no longer decorated.
- **vscode:** Only the `ok` that resolves a conversation is highlighted: the last message, when it is a human `ok`. An earlier `ok`, answered since, is no longer bold.
- **vscode:** The `%timestamp` after a marker is dimmed, so it reads as secondary to the role (`@agent`, `@me`, `@`) it follows, which keeps its colour. So is the timestamp of a CriticMarkup annotation (`%1VB66I0Y` in `{++%1VB66I0Y|added++}`).
- **vscode:** "Apply" and "Cancel" (commands and review panel) resolve the item the `critique` CLI lists at the cursor, through the same core as `critique review`: review syntax inside Markdown code is left alone, and the panel resolves an annotation placed right after another one (`{==a==}{>>b<<}`) instead of saying there is none.
- **vscode:** The conversation commands (reply, `ok`, remove `ok`, quick and compact notes, expand/compact, timestamp, delete) and the navigation commands (next/previous conversation, pending conversation, review block) find conversations and review items through the same core as `critique list`: a comment in Markdown code and a comment inside another block (`{++ <!-- @me x --> ++}`) are no longer conversations for them, and "next review block" no longer stops at a `{>> <<}` quoted inside a conversation. With the cursor between two glued conversations, the commands act on the one starting there.
- **vscode:** A reply from the review panel to a conversation whose last message sits on the opener's line (`<!-- @agent q -->`) is no longer indented by the blank after `<!--`.
- **vscode:** Creating a note away from a conversation (quick, compact, multiline, `ok` and discussion notes) and wrapping a selection in CriticMarkup go through the `critique` core. A selection made the `{==...==}` anchor of a note, or wrapped in a change, gets a backslash only where it would end the block early: `==}` in a `{==` anchor becomes `==\}` (with the `{==` of a quoted `{==...==}`, which stays plain text), while a `-->`, any other delimiter and an already escaped one (`--\>`) are kept as written, so applying or cancelling the change gives back a selection that held no such closer. A `~>` in the selection of a substitution cannot be escaped and still splits it. Review items inside the selection become anchor text: a note anchored on a selection that holds a conversation keeps it as anchor text, where the conversation used to stay listed.
- **vscode:** Wrapping a selection that starts with a timestamp prefix (`%1VB66I1A|x`) in an unstamped CriticMarkup change, or making it the anchor of a note, escapes its `%` (`{++\%1VB66I1A|x++}`): it was read as the timestamp of the change, and applying the change dropped it (`x`). The backslash stays once the change is applied, as accepted text keeps its escapes; a stamped change gives the selection back unchanged.
- **vscode:** "Add timestamp" goes through the `critique` core and writes what `critique timestamp` writes. A bare `@` becomes `@me`: `@ x` gives `@me%1VB66I0Y x` instead of `@%1VB66I0Y x`, which `critique check` and `session done` report. Anywhere in a conversation, its delimiters included, the command stamps one message: the one at the cursor, else the one before it, else the first; with the cursor on `<!--`, on the closer or between two messages it answered "No timestampable review element at cursor". The blanks after the marker stay as written. Between two glued items it stamps the one that starts at the cursor, as apply and cancel do: in `{==a==}<!-- @me b -->`, the message instead of the highlight. An annotation quoted in a conversation or in Markdown code is no review item and is no longer stamped.
- **vscode:** Expanding and compacting a conversation (cmd+alt+shift+enter, the discussion-note command, and cmd+enter on an inline conversation) go through the `critique` core. The expanded lines are written with the block's line ending, else the document's, instead of LF (VS Code may already have normalized them to the document's line ending); a block whose opener ends a line with a lone CR now counts as expanded, so the command compacts it instead of expanding it again; and a message whose marker is followed by a line continuation (`@me\` at a line end) is written `@me body`, expanded or compacted, instead of `@me\ body`, which was no longer a marker.
- **vscode:** Replies go through the `critique` core, the same rules as the CLI replies: the panel reply (and cmd+alt+enter) to a one-line conversation is written on its line (`<!-- @agent q @me yes -->`; the panel used to split the block over three lines), a multi-line reply included, which then makes the block span lines as `agent respond` does; a conversation spanning lines gets the reply on a line of its own even when the first message shares the opener's line (`<!-- @agent q` then `@me a -->` used to get `@me a @ -->`), without the blanks left at the end of the line it breaks; a reply line indents like the last message when that one starts its line, else like the closer's line; the inserted line ending is the block's (VS Code normalizes it to the document's anyway). A panel reply is trimmed, an empty or blank one does nothing (it added an empty `@me` message, making the conversation WIP), and the delimiters of its block are escaped (`x --> y` is written `x --\> y`, which used to close the block early).
- **vscode:** Expanding or compacting a conversation keeps the text before its first message: compacting `<!--`, `preface`, `@agent q`, `-->` (one per line) gives `<!-- preface @agent q -->` and expanding it puts `preface` back on its own line. It used to be deleted, a `ref:` statement written there included.

### Fixed

- **critique:** A reply line ending with a backslash (`agent respond`, the `review` reply) no longer turns into a line continuation when a line break follows it: the backslash run gets one more backslash (`C:\` is written `C:\\`), where it used to read `C:` and join the next line.
- **vscode:** Expanding a conversation, creating a multiline note, and replying (panel, cmd+enter, cmd+alt+enter) keep a message or a leading text ending with a backslash: it is written with one more backslash (`C:\\`), where the line break written after it made it a continuation that read `C:`.
- **critique:** A block reference followed by a message (`<!-- ref: a.md:1 @agent q -->`, or `ref:` and the messages on their own lines) ends at the first message marker: its last target no longer takes in the messages, so `check` and `ref check` stop reporting it as an invalid target and `ref list` shows its excerpt. Inline `ref:` statements in those messages are now read too.
- **critique:** Assigning item ids is much faster on large documents: on a 90 KB file with a thousand items, a first `critique list` (no reference map yet) took tens of seconds and later runs seconds; both now take a fraction of a second. Line numbers, `ref:` statements and timestamps are found in linear time. An item edited on its own lines is searched for once, at the first command after the edit (about 0.3 s on that file): its reference-map entry then gets a fresh locator, so the map is written even by a command that only lists items, and later commands find the item in place again (0.06 s instead of 0.3 s each).
- **critique:** Re-identifying items after lines were inserted or removed above them no longer searches the document for each moved item: an item whose lines read exactly like those stored for a reference-map entry (one such entry and item, or the items sharing those lines, in the same order) takes that entry directly. On a 90 KB file with a thousand items, inserting a line at the top made the next command run for more than 25 minutes; it now takes about 0.25 s, with the same ids. The map now records the moved item's own lines where it used to record the whole section of a moved multi-line conversation. The VS Code panel follows.
- **vscode:** The review panel and the conversation decorations are much faster on large documents: on a 90 KB document with a thousand items, refreshing the panel took about a minute the first time and 6 s afterwards (now about 0.2 s and 0.07 s), and decorating it 145 ms per change (now 2 ms, about the old TypeScript scan). After an item is edited in place, only the first refresh searches for it (about 0.35 s); the next ones take 0.07 s again instead of 0.3 s each.
- **vscode:** The review panel refreshes 250 ms after the last edit instead of on every keystroke, so typing in a large document no longer recomputes the review items each time; switching editors, changing the filter and the panel's own actions still refresh it at once, and the decorations still follow every edit.
- **vscode:** Expanding a one-line conversation whose messages are joined by a line continuation (`@agent q \` then `@me a`) no longer leaves the backslash at the end of the first message, where it continued that message into the next line.
- **critique:** An emoji (or any character outside the BMP) on an item's line no longer makes the command fail with `Range column is outside the document line`.
- **critique:** `critique review` accepts `-c` / `--context` like `critique list`.
- **critique:** Edits (`agent respond`, `agent apply`, `agent clean`, `review` replies) work on CRLF and CR files: a multi-line conversation is no longer treated as inline, deleting an item no longer leaves a stray `\r`, and inserted lines use the line ending of the edited block.
- **critique:** Session commands (`session status`, `session done`, `session rollback`, `agent ...`) work from another directory than the one `session start` ran in: the snapshot stores its file paths relative to the project root (the Git root, else the folder holding the state directory) instead of the working directory, and shows them relative to the current directory. A session started from a subdirectory before this change needs `session start --force`.

## [wl-v0.21.1 / dz-review-v0.4.2] — 2026-10-16

### Fixed

- **worklog:** `wl dash --quiet` prints nothing and exits 0 in a directory without worklog, instead of failing with `not_initialized`.
- **dz-review:** `dz-review status --quiet` prints nothing and exits 0 outside a Git worktree when no file and no review session is given, instead of failing with `invalid_args`.

## [wl-v0.21.0] — 2026-10-15

### Added

- **worklog:** The purge delay for done tasks (default 30 days) is configurable. Precedence: `--purge-ttl <days>` > `WORKLOG_PURGE_TTL_DAYS` > `purgeTtlDays` in `.worklog/config.json` > `purgeTtlDays` in `$XDG_CONFIG_HOME/wl/config.json` (`~/.config/wl/config.json`).

## [md-v0.10.1] — 2026-09-09

### Fixed

- **markdown-surgeon:** `md ref <file> <range>` rejecting a malformed range now names the expected `startLine:startColumn-endLine:endColumn` format and an example in the error message, instead of only echoing back the invalid value.

### Changed

- **markdown-surgeon:** `md agent-instructions` now documents `search`, `ref`, and `resolve`, previously omitted even though they are the commands needed for durable (MRFI) passage references.

## [wl-v0.20.1 / md-v0.10.0 / dz-review-v0.4.1] — 2026-09-04

### Changed

- **worklog:** The checkpoint/done synthesis contract now asks for superseded traces to be reconciled against the final state before routing them. A trace records what was true when written; without this the delegated synthesis faithfully reproduces conclusions the rest of the task later overturned.
- **markdown-surgeon:** MRFI Hangul payloads now pack 13 bits per syllable over `U+AC00..U+CBFF` (8192 syllables) instead of 11 bits over 2048. Compact references are ~17% shorter in characters and UTF-8 bytes. References emitted at the old 11-bit width still decode: `parseMrfiReference` reads the current width first and falls back to the legacy one, discriminating on the envelope magic, version byte, and checksum. They are re-emitted at 13 bits.
- **dz-review:** Hangul review timestamps move to base 8192 (`U+AC00..U+CBFF`), sharing the alphabet with MRFI through the new `packages/tools/hangul.ts`. They stay 4 characters; the change is code sharing, not size. Timestamps written in the old base-2048 layout still decode: the two readings of one 4-syllable word differ by ~16x on the epoch while a plausible date range spans ~4.3x, so at most one can be right. A narrow band of far-future epochs (years ~2448-4048) encodes to a word whose legacy reading is also plausible and would win at decode time; `encodeHangulTimestamp` rejects exactly those by reading back what it wrote, so the check lapses on its own once the fallback is removed.
- **dz-review (VS Code):** `src/timestamp.ts` was a full copy of the CLI codec and would have silently kept the base-2048 layout; it now re-exports the shared implementation.
- **dz-review:** MRFI reference validation now delegates to markdown-surgeon's `parseMrfiReference` instead of mirroring the compact envelope, base62 decoder, and Hangul codec in `cli.ts`. Review timestamps keep their own independent base2048 encoding — a positional bigint format unrelated to the MRFI bit packing.

### Fixed

- **markdown-surgeon:** the `p` locator now walks the section tree (headings imply nesting by level; h2 nests under the nearest preceding h1) instead of the flat CommonMark block tree, and gains real container steps (`h1[1]/h2[3]/ul[1]/li[2]/p[1]`) below the heading ancestry. `p` is now a purely structural locator resolving to the whole identified block; the old `chars:START-END` offset suffix is dropped (legacy suffixes are tolerated during the transition).
- **markdown-surgeon:** witness/quote text now qualifies as a strong locator signal for destructive operations only when it equals the resolved passage, not merely overlaps it; an empty witness never qualifies.
- **markdown-surgeon:** reference-candidate ranking now orders `incomparable` above `unrelated`, matching the spec's verdict order — an incomparable candidate has no evidence against it, only insufficient evidence for it.
- **markdown-surgeon:** `resolveExactHashReference`'s fallback fragment search now stops after a bounded amount of work instead of scanning every offset for every nearby candidate length. On a document with an unresolved `fh=` reference and a long line, the unbounded search could freeze the VS Code extension host for several seconds per item.
- **dz-review:** `agent clean` deleting a review comment that trails real content on the same line (e.g. an inline-commented list item) no longer merges it with the next line — only a comment alone on its own line still consumes the trailing newline.
- **dz-review:** the review state directory now always resolves to an absolute path instead of falling back to a bare relative `.dz-review`, fixing `ENOENT` writes from the VS Code extension host (whose working directory differs from Node's real process cwd). Also fixed `vscode:dz-review:vsix`'s source file list in `Taskfile.yml`, which was missing files the extension bundles.
- **dz-review:** review-item id minting is now linear instead of quadratic in several MRFI reference-pipeline hotspots (block-tree parsing, section-scoped hashing/text, line/offset conversion), fixing multi-minute hangs on Markdown files with many review-comment threads concentrated in one section.
- **dz-review (VS Code):** the review panel's filter now applies immediately. `refresh()` previously cleared the panel whenever a non-editor UI (the funnel-icon toolbar button, the filter QuickPick, or the Output/log panel) had focus instead of the markdown editor; it now remembers the last active markdown document and falls back to it when no editor has focus.

## [wl-v0.20.0 / md-v0.9.0 / recap-v0.5.0 / dz-review-v0.4.0] — 2026-07-20

### Added

- **worklog:** Task descriptions are now stored as ordered parts. `wl create` accepts repeatable `--desc` / `--desc-src`, `wl update` can replace or append parts with `--append-desc` / `--append-desc-src`, and JSON outputs keep rendered `desc` plus structured `desc_parts`.
- **worklog:** Non-hierarchical task links with reciprocal `dependency` and `related` semantics; link filters and blocked-task visibility in list and dashboard.
- **worklog:** `wl claude` now accepts `--advisor <model>` and passes it through to the Claude CLI.
- **worklog:** List-style output is paged through a pager when the terminal is interactive, with `--pager`/`--no-pager` CLI flags and env overrides.
- **markdown-surgeon:** MRFI foundations: locator resolver, extent selectors, safety/comparability contract, `ph` signal, and comparison/ranking use-cases (`compareLocators`, `CompareReferencesUseCase`, `RankReferenceCandidatesUseCase`).
- **recap:** `recap.local.yaml` gitignored overrides at both project (`.config/recap.local.yaml`) and home (`~/.config/recap.local.yaml`) levels, following the `.env.local` convention.
- **dz-review:** Passage references (`ref`) with parsing, validation, listing, snapshot expansion, and snapshot-only output; VS Code hover, definition support, and configurable preview limits.
- **dz-review:** Persistent reference-id mapping (`.dz-review/reference-map.json`) backed by MRFI, wired into agent-core and CLI.
- **dz-review:** `processFile` now assigns persistent MRFI-backed ids instead of content-hash-based ones, so item ids survive annotation edits.
- **dz-review:** Injectable `DzReviewEnvironment` for runtime config, enabling non-Deno hosts (e.g. VS Code extension).
- **dz-review:** Session guardrails hardening: `agent clean` records dismissed IDs in snapshot; `session done --acknowledge <id>` dismisses guardrails for manually deleted conversations; whitespace-tolerant guardrail comparison; reject HTML comment markers in reply messages.
- **dz-review:** List-style output paged through a pager, sharing the same pager handling as worklog.

### Changed

- **dz-review:** Bare reference target paths now resolve relative to the git root; `./`/`../` prefixed paths remain relative to the source file.

### Fixed

- **dz-review:** Explicit files passed on the command line are now kept by `status` and `list` even when matched by the review ignore file.
- **dz-review:** `deleteReviewItemWithWhitespace` consumes adjacent newlines on clean.

## [recap-v0.4.0] — 2026-06-29

### Added

- **recap:** `recap show <section...>` runs one or more resolved sections by id without executing the other configured sections.
- **recap:** `status_enrichers` can append built-in or TSV-produced per-file text to the `status` section.

## [wl-v0.19.0 / dz-review-v0.3.0] — 2026-06-26

### Added

- **worklog:** Traces can now carry an explicit `kind` (`action`, `info`, `state`, `hypothesis`, `finding`, or `learning`), list traces can be filtered by kind, and existing trace kinds can be edited by trace ID.
- **worklog:** `wl status` now exposes the compact active-work dashboard, with `-q` / `--quiet` to stay silent when there are no active tasks.
- **worklog:** Agent-facing instructions and synthesis prompts now recommend typed traces and `wl traces --kind finding,learning` as a cheap high-signal review pass for reusable learnings.
- **dz-review:** The `me` scope now exposes human-facing `status`, `list`, `review`, and `diff` commands, with compact output focused on what the human still needs to do.
- **dz-review:** Review sessions now have canonical `session start`, `session add-file`, `session status`, `session active`, `session done`, and `session rollback` commands, while agent-specific commands remain under `agent`.
- **dz-review:** `session active` can emit a custom active-session marker with `--template` for recap or shell integrations.
- **dz-review:** `--state-dir` / `DZ_REVIEW_STATE_DIR` and `--ignore-file` / `DZ_REVIEW_IGNORE_FILE` configure the agent snapshot directory and review ignore file.
- **dz-review:** `status`, `status --oneline`, `status --short`, and `me status` now report active review sessions, and `-q` / `--quiet` suppresses empty status output when there are no annotations and no active session.

### Changed

- **dz-review:** Commands without explicit files now inspect CLI arguments first, then the active session snapshot, then files reported by `git status`, including untracked files.
- **dz-review:** The default `.dz-review` state directory now lives at the Git root; explicit `--state-dir` and `DZ_REVIEW_STATE_DIR` values remain relative to the effective cwd unless absolute.
- **dz-review:** Full session rollback now restores tracked files and closes the active session snapshot.

### Fixed

- **worklog:** Checkpoint and done guidance better separates reusable learnings from validation or activity summaries.
- **dz-review:** Review parsing and status flows handle CriticMarkup delimiters, source timestamp formats, and active-session guardrails more consistently across CLI and VS Code surfaces.

## [dz-review-v0.2.2] — 2026-06-22

### Added

- **vscode:** `dzMdReview.addHumanOk` is also available through `cmd+ctrl+alt+enter` in Markdown editors.

### Fixed

- **dz-review:** `agent start` now refuses to overwrite an active `.dz-review/agent-session.json` unless `--force` is passed, and the agent instructions direct agents to use `agent status` during an active session.

## [dz-review-v0.2.1] — 2026-06-22

### Changed

- **dz-review:** Timestamped human review messages must now use `@me%...`; bare `@` remains a workshop shorthand only before timestamp normalization.

### Fixed

- **dz-review:** `agent start` and `agent done` now normalize bare human `@` replies to `@me` with timestamps before handoff guardrails run.

## [dz-review-v0.2.0] — 2026-06-22

### Added

- **dz-review:** Review items now have stable base62 IDs with shortest unique display prefixes across CLI outputs and the VS Code review panel.
- **dz-review:** `dz-review agent start`, `agent status`, and `agent done` provide an agent-oriented workflow with local session snapshots, inbox/handoff summaries, timestamp restoration, and guardrail checks.
- **dz-review:** Status output reports each annotated file's detected timestamp format, and timestamp normalization now supports the Hangul-style review timestamp format.

### Changed

- **dz-review:** `list` and `diff` can include review context with `-c/--context`, keeping source timestamps in the raw context while showing ISO timestamps in the clarified view.
- **dz-review:** Agent instructions and the Markdown review workflow skill now point agents at the new `agent` workflow instead of direct timestamp-conversion commands.
- **vscode:** DZ Review extension packaging now bundles the shared review-id logic and keeps the local VSIX install task incremental.

### Fixed

- **dz-review:** File discovery now honors negated ignore rules, so explicitly unignored Markdown files are scanned correctly.
- **dz-review:** Clarified context rendering no longer rewrites the source timestamp format inside the raw context shown for an item.

## [dz-review-v0.1.0] — 2026-06-18

### Added

- **dz-review:** Initial CLI release with Markdown review conversation parsing, CriticMarkup-style annotations, per-file and aggregate status views, list/diff inspection, timestamp normalization, shell completions, `-C/--cwd`, and agent instructions.
- **dz-review:** Markdown review workflow skill and documentation for agents working with inline `{?? ??}` or HTML comment review threads.
- **vscode:** DZ Review VS Code extension package with grammar injections, decorations, review commands, a review panel, tests, and VSIX/install tasks.

## [wl-v0.18.5] — 2026-06-15

### Fixed

- **release:** GitHub release binaries now compile from direct versioned JSR URLs, avoiding stale package index metadata when the version-specific JSR files are already published.

## [wl-v0.18.4] — 2026-06-15

### Fixed

- **worklog:** GitHub release and Homebrew binaries are rebuilt from a new JSR package version that includes interactive task selection, instead of reusing the older `@dohzya/tools@0.9.12` package published before that feature.

## [wl-v0.18.3] — 2026-06-15

### Added

- **worklog:** Interactive terminal sessions can now select an active task when eligible commands run without an explicit task id or `WORKLOG_TASK_ID`, while non-interactive and agent environments keep the existing explicit-id behavior.

### Fixed

- **worklog:** Published binaries now pin Cliffy to the lockfile-tested version, so `wl run <taskId> <cmd>` keeps working when release assets are compiled from JSR.

## [wl-v0.18.2] — 2026-06-10

### Added

- **worklog:** `wl agent-instructions` now mentions subtask creation with `--parent`, and `wl agent-instructions --mandatory` prints stricter AGENTS.md wording.

### Changed

- **worklog:** Checkpoint and done synthesis prompts now ask agents for cumulative, self-contained summaries.
- **release:** The binary-only release instructions now warn that `wl` binaries are compiled from the published JSR package.

### Fixed

- **worklog:** Release binaries are now compiled with unrestricted `--allow-run`, so `wl codex` can launch Codex and `wl run` can execute arbitrary commands.
- **worklog:** Concurrent todo status updates now serialize writes through the repository lock.

## [recap-v0.3.2] — 2026-06-03

### Fixed

- **recap:** `git-status-local` now displays non-ASCII paths directly instead of octal-escaped Git paths, and colorizes status columns when color output is enabled.

## [recap-v0.3.1] — 2026-06-03

### Fixed

- **recap:** `git-status-local` now correctly summarizes files outside the current directory when Git quotes paths containing spaces or non-ASCII characters.

## [wl-v0.18.0 / md-v0.8.0 / recap-v0.3.0] — 2026-06-03

### Added

- **markdown-surgeon:** `md` commands now accept `#`-prefixed heading selectors, resolving by heading level and title while reporting ambiguous matches explicitly.
- **worklog:** `wl agent`/`wl codex` now inject worklog context through Codex `developer_instructions`, preserving existing Codex config and CLI overrides.
- **worklog:** `wl list` shows child worklog context in a concise header, with `--no-header` for stable script output.
- **worklog:** `wl dashboard` provides an overview of active work, grouped status counts, started tasks, and recent activity.
- **recap:** `git-status-local` built-in scopes status output to the current directory, adds colorized compact per-file diff stats, and summarizes changes outside it by kind.
- **recap:** `git-stash` built-in shows stash entry counts in the default recap.
- **tools:** `wl agent-instructions`, `md agent-instructions`, and `recap agent-instructions` print short AGENTS.md snippets for lightweight agent onboarding.

### Fixed

- **worklog:** Cross-scope subtasks keep their target scope at creation time, `wl list` can reveal child-scope subtasks for started parent tasks, and parent-scope tasks render with `[^]`.

## [wl-v0.17.0] — 2026-05-29

### Added

- **worklog:** `wl list --subtasks-of-started` shows subtasks whose parent task is started without showing every subtask globally.

### Changed

- **worklog:** Checkpoint terminology is now `learnings` instead of `insights`, with legacy `### Insights` headings still readable from existing task files.
- **release:** `task validate` now checks Claude/Codex plugin metadata versions stay in sync, and `bump-finalize` updates all plugin metadata version fields together.

### Fixed

- **worklog:** `wl create --scope <scope>` now fails when the requested scope is missing instead of silently creating the task in the current worklog.
- **worklog:** Codex-backed checkpoint and done synthesis can run unattended through `codex exec`, and compiled `wl run` can execute arbitrary commands.
- **worklog:** Tracing a done task now requires `--force`, warns agents to checkpoint post-completion traces, and allows checkpointing done tasks when uncheckpointed traces exist.

## [recap-v0.2.1] — 2026-05-27

### Added

- **recap:** `recap config show` prints the fully resolved effective configuration as YAML.
- **recap:** `recap config files` lists the config files loaded by recap, from local to global.
- **recap:** `recap config files -v` prints each loaded config from local to global and includes the built-in default config at the bottom.
- **recap:** Config discovery now accepts `.config/recap.yml` alongside `.config/recap.yaml`.

## [wl-v0.16.0] — 2026-05-26

### Added

- **worklog:** Codex agent support via `wl codex`, `--codex`, and `wl agent` auto-detection, including environment-backed task resolution for agent sessions.
- **worklog:** `wl claude` now supports the `agents` subcommand shape, alongside existing Claude command forms.
- **plugins:** Codex plugin metadata and validation, with `task validate:plugin:codex` included in the standard plugin validation flow.
- **docs:** Codex setup documentation and agent-neutral worklog guidance across repo and skill docs.

### Changed

- **worklog:** Checkpoint terminology is now `insights` instead of `learnings`, with legacy `### Learnings` headings still readable from existing task files.
- **worklog:** Agent prompts and skill docs now explicitly require tracing actions, problems, ideas, leads, findings, and insights so checkpoints have complete source material.

### Fixed

- **worklog:** Backdated traces are no longer skipped by checkpoint detection when their event timestamp predates an existing checkpoint but their add time is newer.
- **worklog:** `done --claude` falls through to normal completion when there are no uncheckpointed entries, instead of requiring unnecessary synthesis.
- **worklog:** Missing worklog initialization errors now correctly tell users to run `wl init`.

## [wl-v0.15.0] — 2026-05-13

### Added

- **worklog:** Colored output with the Catppuccin Latte palette by default. Statuses (`done`/`started`/`ready`/`created`/`cancelled`), short IDs, timestamps, tags (`#name`, `[scope]`), and field labels are now colorized in `list`, `show`, and `traces` output when stdout is a TTY. `FORCE_COLOR=1` forces colors when piped (e.g. inside `recap`); `NO_COLOR=1` disables.
- **worklog:** New `Theme` and `Palette` entities (semantic role → hex tokens) under `worklog/domain/entities/` — designed to be swappable so future config-driven theming is non-invasive.
- **worklog:** `wl codex` command and `--codex` flag mirroring the existing `wl claude` / `--claude` integration.
- **worklog:** `wl agent` / `--agent` auto-detects the running AI agent from environment (`CLAUDECODE` → claude, `AGENT=codex` → codex) and errors out from a plain terminal.

### Changed

- **worklog (internal):** `ClaudeCommandUseCase` refactored into `AgentCommandUseCase` parameterized by `AgentConfig` (strategy pattern); `buildClaudeCheckpointPrompt` renamed to `buildCheckpointPrompt`.

## [recap-v0.2.0] — 2026-05-13

### Added

- **recap:** Color forwarding to subcommands — when `recap` itself emits colors (TTY + `!NO_COLOR`), it injects `FORCE_COLOR=1`, `CLICOLOR_FORCE=1`, and `GIT_CONFIG_COUNT/KEY_0/VALUE_0` (forcing `color.ui=always`) into every shell section's env. Section-level `env:` still overrides. When recap suppresses colors, `NO_COLOR=1` is propagated instead.
- **recap:** `git-log` builtin now emits ANSI colors when the run is colored — prepends `-c color.ui=always` and uses `--pretty=format:%C(auto)%h%Creset %s` (a plain `%h %s` format ignores `color.ui`, so explicit `%C` tokens are required).
- **recap:** `git-subdir` builtin — shows `(in ./sub/path)` when invoked from a subdirectory of a git repo; silent at the repo root.
- **recap:** `ref: "*"` now excludes IDs that appear elsewhere in the same entries list as explicit `ref: <id>` — lets you reposition a single inherited section without duplicating it.

## [wl-v0.14.2] — 2026-05-11

### Fixed

- **worklog:** `wl claude` prompt no longer says trace/checkpoint/done "require taskId as first argument" — all commands now documented as working without taskId when `WORKLOG_TASK_ID` is set, explicit id is only for targeting a different task
- **worklog:** Skill reference.md aligned: mentions `wl claude` alongside `wl run`, explicitly bans `WORKLOG_TASK_ID=... wl ...` prefix antipattern

## [wl-v0.14.1] — 2026-05-05

### Added

- **worklog:** `--desc-src <source>` option on `create` and `update` — reads the task description from a file path or from stdin (`--desc-src -`). Errors on conflict with positional desc or `--desc`.

### Fixed

- **worklog:** YAML frontmatter now serialized via `@std/yaml` instead of manual template strings — descriptions with newlines, colons, quotes, or backslashes no longer break the task file. Multiline descriptions get proper YAML block scalar (`|`) treatment.

## [wl-v0.14.0] — 2026-05-05

### Added

- **worklog:** `checkpoint --claude` now injects all traces since last checkpoint into the prompt (not just the 5-trace cap), with quality guidelines, good/bad examples, previous checkpoint as style reference, and an empty-entries guard
- **worklog:** `done --claude` mirrors the same behavior for the final checkpoint that closes the task
- **worklog:** `wl claude` system prompt now recommends `checkpoint --claude` to spawned agents

### Fixed

- **test:** Disable GPG signing in compat test git repos (avoids 1Password prompts)

## [recap-v0.1.0] — 2026-03-05

### Added

- **recap:** Initial release — configurable project status dashboard for AI assistants
- **recap:** Three-level cascading config: hardcoded defaults → `~/.config/recap.yaml` (global) → `.config/recap.yaml` (local)
- **recap:** `ref: "*"` includes all parent sections; `ref: "id"` picks one with optional field overrides
- **recap:** Section types: `sh:` (shell via dax, cross-platform), `builtin:` (`git-ops`, `git-log`), `value:` (static with `${VAR}` interpolation)
- **recap:** `git-ops` built-in: detects in-progress git operations (rebase, merge, cherry-pick, revert) by reading `.git/` sentinel files
- **recap:** `git-log` built-in: smart upstream detection (`@{u}` → `origin/HEAD` → recent commits fallback)
- **recap:** `recap init [--global]` generates a starter config using `ref:` syntax
- **recap:** `recap -C <dir>` changes working directory (like `git -C`)
- **recap:** `recap completions` for shell autocompletion
- **recap:** `recap --json`, `--no-color`, `--config <path>` flags
- **recap:** `MAX_COMMITS` / `MAX_WORKTASKS` / `NO_COLOR` environment variable overrides

## [wl-v0.13.0] — 2026-03-03

### Added

- **worklog:** `wl trace` and `wl checkpoint` now adapt their `--help` output when `WORKLOG_TASK_ID` is set — task ID shown as `[taskId]` (optional) instead of `<taskId>` (required); smart arg resolution lets both commands be called without an explicit ID when the env var is active

### Changed

- **worklog:** Removed legacy `wl task` command group (`wl task create`); use `wl create` (or `wl create --started`) instead

### Fixed

- **worklog:** `wl init` now writes `index.json` with `version: 2` directly, preventing a spurious V1→V2 migration warning on the very first command after init

## [wl-v0.12.0] — 2026-02-27

### Added

- **worklog:** `wl checkpoint --claude [<id>]` — delegates checkpoint synthesis to Claude via `claude -p`; injects the task context prompt automatically and supports `WORKLOG_TASK_ID` env fallback
- **worklog:** `-q` / `--quiet` flag on `wl checkpoint` and `wl show` — silently exits (no error) when no task ID is provided or set via env; designed for Claude Code hooks where no active task should not be an error
- **worklog:** `wl checkpoint` arguments are now optional when `--claude` is used; `changes` and `learnings` are still required for the standard (non-Claude) path

### Claude Code Hooks (recommended config)

```json
"PreCompact":  [{"type": "command", "command": "wl checkpoint --claude -q"}],
"PostCompact": [{"type": "command", "command": "wl show -q"}]
```

## [wl-v0.11.0] — 2026-02-26

### Added

- **worklog:** `--claude` flag on `wl create` — launches Claude immediately after task creation with `WORKLOG_TASK_ID` set; supports passthrough args via `--` (e.g. `wl create --claude "task" -- --model opus`)
- **worklog:** `wl start` now reopens `cancelled` tasks (in addition to `done`), returning a "task reopened" status; tracing on closed tasks suggests `wl start <id>` before `--force`

## [wl-v0.10.0] — 2026-02-25

### Added

- **worklog:** `assign-by-tag` command — assign all tasks with a given tag to a scope

## [wl-v0.9.2] — 2026-02-24

### Fixed

- **worklog:** `wl scopes add` / `add-parent` are now idempotent when re-run with identical config

## [wl-v0.9.1] — 2026-02-23

### Added

- **worklog:** `--allow-missing` flag on `wl import` — skip missing worktrees instead of erroring

## [wl-v0.9.0] — 2026-02-20

### Added

- **worklog:** Parent/child subtask support via `--parent <id>` on `wl create`
  - `wl list` hides subtasks by default; `--subtasks` shows them indented; `--parent <id>` shows only children flat
  - `wl show` displays parent link and subtask section
- **worklog:** `wl tags add`, `tags remove`, `tags rename` subcommands for tag management
- **worklog:** `--name` and `--desc` options on `wl start`
- **both:** Shell completions for `wl` and `md` (bash, zsh, fish)

## [wl-v0.8.1] — 2026-02-19

### Changed

- **worklog:** Binary-only release — add `--allow-run=claude` permission to compiled binary

## [wl-v0.8.0 / md-v0.7.0] — 2026-02-18

### Added

- **worklog:** `WORKLOG_TASK_ID` env var — set automatically by `wl run` and `wl claude` commands for context propagation to child processes
- **worklog:** Cross-scope task resolution — action commands resolve tasks across all scopes

### Fixed

- **worklog:** Handle markdown headers in checkpoint content
- **worklog:** Handle external worktrees in `import --scope-to-tag`

### Changed

- **both:** Migrated to hexagonal architecture (domain / ports / adapters layers)

## [wl-v0.7.0 / md-v0.6.0] — 2026-02-10

### Added

- **worklog:** Hierarchical tag system for flexible task organization
- **worklog:** `-C` / `--worklog-dir` global options for remote operation on a worklog directory
- **worklog:** Task lifecycle states: `created` → `ready` → `started` → `done` / `cancelled`
  - New `wl cancel` command to abandon tasks
- **worklog:** `-t` / `--timestamp` option on `wl add`
- **worklog:** Display help when invoked with no arguments
- **markdown-surgeon:** Occurrence counts alongside aggregated values; new `--count` option for `md meta`

### Changed

- **worklog:** Restructured CLI commands; `wl show` now displays TODOs; improved help text

## [wl-v0.6.0 / md-v0.5.0] — 2026-02-04

### Added

- **worklog:** UUID base36 ID system with git-style prefix resolution
  - Replaces date-based IDs with UUID base36 (25 chars, case-insensitive)
  - Displays short IDs (5+ chars minimum)
  - Resolves any unambiguous prefix (e.g., `acjold`, `acjo`, `ac`)
  - Backward compatible with existing date-based IDs
- **worklog:** Task metadata management via `wl meta` command
  - View: `wl meta <id>` / Set: `wl meta <id> <key> <value>` / Delete: `wl meta <id> --delete <key>`
  - Stored in task frontmatter for traceability (commit SHA, PR, etc.)
- **worklog:** TODO management system for tracking action items within tasks
  - Commands: `wl todo list`, `wl todo add`, `wl todo set`, `wl todo next`
  - 5 statuses: todo, wip, blocked, cancelled, done
  - Create tasks with initial TODOs via `wl add --todo "text"`
  - Unique 7-char base62 IDs with Obsidian-compatible block references
  - `wl done` blocks if pending TODOs exist (`--force` to override)
- **worklog:** Git worktree support for scopes
- **markdown-surgeon:** Multi-file metadata aggregation via `md meta` command
  - `--list` (with duplicates) or `--aggregate` (unique values)
  - Multi-field, glob pattern, and JSON output support
  - Nested field access: `md meta --aggregate meta.tags file1.md`

### Changed

- **both:** Migrated CLI argument parsing to Cliffy (`@cliffy/command`) — auto-generated help, type-safe options, better error messages
- **BREAKING (markdown-surgeon):** `md concat --shift` now requires an explicit value
  - Before: `md concat --shift file1.md file2.md` (implicit 1)
  - After: `md concat --shift 1 file1.md file2.md`

## [md-v0.5.1] — 2026-02-04

### Changed

- Configure deno formatter; apply formatting fixes (no functional changes)

## [wl-v0.5.0] — 2026-01-30

### Added

- **worklog:** `wl scopes add` and `wl scopes add-parent` subcommands for scope management
- GitHub Actions workflow for bundle releases

## [wl-v0.4.4] — 2026-01-30

### Changed

- Move mise backend to dedicated repository (`dohzya/mise-tools`)

### Fixed

- **worklog:** Add `--allow-env` permission to compiled binaries

## [wl-v0.4.3] — 2026-01-28

### Added

- **worklog:** Scope subcommands — refactored CLI for scope management (`wl scope <sub>`)

### Fixed

- **worklog:** Resolve permission regression introduced in v0.4.2

## [wl-v0.4.2] — 2026-01-23

### Fixed

- **worklog:** Support `-p PATH` option in `wl list` command

## [wl-v0.4.1] — 2026-01-23

### Added

- **both:** `-v` / `--version` flag for `wl` and `md`

### Fixed

- **worklog:** Preserve timezone offset in custom timestamps

## [wl-v0.4.0 / md-v0.4.0] — 2026-01-22

### Added

- **worklog:** Import functionality for cross-worktree task consolidation (`wl import`)
- **worklog:** Flexible timestamp support for `wl trace` via `--timestamp` / `-t`
  - Format: `[YYYY-MM-DD]THH:mm[:SS][<tz>]`
  - Auto-fills missing components (date → today, seconds → :00, timezone → local)
  - Enables preservation of original timestamps when importing historical entries
- CI: GitHub Actions workflow for automated testing
- Distribution infrastructure: Homebrew formulas, compiled binaries for macOS/Linux

## [0.3.0] — 2026-01-20

### Changed

- **BREAKING:** Renamed `worktrack` module to `worklog` to avoid CLI name collision with worktrunk
  - Module exports: `worktrack/*` → `worklog/*`
  - CLI executable: `wt` → `wl`
  - Working directory: `.worktrack/` → `.worklog/`

## [0.2.0] — 2026-01-20

### Added

- **worktrack** module for append-only work logging with checkpoint snapshots
  - `worktrack/mod.ts` — Core functionality for tracking work progress
  - `worktrack/types.ts` — Type definitions
  - `worktrack/cli.ts` — CLI interface (`wt` command)

## [0.1.0] — 2026-01-20

### Added

- Initial release
- **markdown-surgeon** module for surgical manipulation of Markdown files
  - `markdown-surgeon/parser.ts` — Parse and serialize Markdown documents with section IDs
  - `markdown-surgeon/hash.ts` — Generate stable section identifiers
  - `markdown-surgeon/yaml.ts` — Handle YAML frontmatter
  - `markdown-surgeon/magic.ts` — Expand magic expressions (datetime, metadata)
  - `markdown-surgeon/types.ts` — TypeScript type definitions
  - `markdown-surgeon/cli.ts` — CLI interface (`md` command)

# DZ Markdown Review Syntax Reference

This reference describes the Markdown review syntax used by `dz-review` and the DZ Markdown Review VS Code extension. Use it when an agent or human reviewer needs to annotate Markdown, reply to inline discussions, apply or cancel custom review annotations, or clean resolved review threads.

## Active Conversations

HTML review comments are the default portable form:

```markdown
The generated text stays normal Markdown.

<!--
@agent I chose this wording because it matches the glossary.
@me Can we make this less categorical?
@agent Done. I softened the wording and kept the glossary term.
-->
```

Custom `{?? ??}` discussions are the compact Obsidian-friendly form:

```markdown
The generated text stays normal Markdown. {?? @agent I chose this wording because it matches the glossary. @me Can we make this less categorical? @agent Done. I softened the wording and kept the glossary term. ??}
```

Compact inline discussions are valid for short notes:

```markdown
The generated text {?? @agent Please validate this claim. ??} continues.
```

Conversation markers may carry timestamps:

```markdown
<!--
@agent%2026-06-16T17:35:35+0200 Please validate this claim.
@me%1WzvP91W Confirmed.
@agent%갚붋륇걸 Follow-up noted.
-->
```

The long form is ISO with an offset. Compact timestamps are shorter base62 values; `1WzvP91W` represents `2026-06-16T17:35:35+02:00`. Hangul timestamps are 4-character base8192 values in `U+AC00..U+CBFF`; `갚붋륇걸` also represents `2026-06-16T17:35:35+02:00`. Treat timestamps as part of the role marker metadata. Do not include them in the message body when summarizing or changing the thread.

Agents should use `dz-review session start [file...]` once before editing, `dz-review agent status [file...]` for progress checks during that session, and `dz-review session done [file...]` before handoff. Do not rerun `session start` just to refresh state; use `session start --force [file...]` only when intentionally replacing the active snapshot. The start command records each file's original or dominant timestamp format and normalizes timestamps to ISO for readability; the done command restores the recorded format when possible. For one-off work outside an agent session, the ordinary timestamp commands remain a manual fallback.

When adding `{??` next to an existing custom review annotation, do not insert a space:

```markdown
{++new wording++}{?? @agent Please validate this addition. ??}
```

Review annotations may carry timestamp metadata without a role:

```markdown
{++%1WzvP91W|new wording++} {--%2026-06-16T17:35:35+0200|obsolete wording--}
```

Do not use `@agent` or `@me` inside annotation metadata. Keep roles for conversation messages only.

A long inline message can be wrapped with a backslash at the end of a line; it reads as one space (with the blanks around it, so the next line may be indented), so the conversation stays inline:

```markdown
The claim. <!-- @agent This sentence follows the A3 decision, \
see the glossary entry. -->
```

The backslash only continues a line inside `<!-- -->`, `{?? ??}` and `{>> <<}`; elsewhere it keeps its Markdown meaning (a hard line break).

### Delimiters Inside A Message

A block ends at its first closer, and inside a block the delimiters of other block types are plain text. To write a delimiter as text inside a message, escape it with a backslash before the last character of a closer or after the first character of an opener:

```markdown
<!--
@me Should the arrow be `--\>` or `=>`?
@agent The diagram uses `--\>`; an HTML comment opens with `<\!--`.
-->
```

`--\>`, `??\}`, `++\}`, `--\}`, `==\}`, `<<\}`, `~~\}` are escaped closers; `<\!--`, `{\??`, `{\++`, `{\--`, `{\==`, `{\>>`, `{\~~` escaped openers. Tools read them with one backslash less (`--\>` reads `-->`). `critique agent respond` escapes them for you: pass the message as you want it read (`-m "use --> here"`). Write by hand only when editing the file directly. A complete quoted block such as `{>> note <<}` needs no escape.

A selection that the VS Code extension wraps in a CriticMarkup change or makes the `{==...==}` anchor of a note is document text, not a message: only a closer that would end the block early gets a backslash (`++}` inside `{++`), and the `%` of a selection starting with `%<timestamp>|` in an unstamped block (`{++\%1VB66I1A|x++}`, else it would be the timestamp of the change). Applying or cancelling the change gives the rest back as written, these backslashes included. A `~>` inside a substitution has no escape.

### Review Syntax In Code

Markdown code outside a review block is never review syntax: `` `{++` ``, `` `<!-- @agent x -->` `` or a fenced block (`` ``` `` or `~~~`, up to 3 spaces of indentation) may quote any delimiter, marker or `ref:` without creating an item, and `critique check` ignores them (a Mermaid `A --> B` in a fence is fine). Indented (4-space) code blocks are not recognised as code. Inside a review block the opposite holds: backticks are plain text, so a delimiter quoted there must still be escaped (``<!-- @agent Use `--\>` here -->``).

## Passage References

Use `ref:` comments to point at a source passage without copying it:

```markdown
<!-- ref: source.md:82; ../other.md:80-82^stable-id -->
<!-- ref%궩거깇걸: 02_trame_commentee.md:82~{v0;r=82:1-82:63;fh=xxh64:34mytuNs;hh=smh64:4aee9a82fd91f407} -->
```

The timestamped form is `ref%...:`. Separate multiple targets with `;`. Canonical line syntax is `:82` for one line and `:80-82` for a range. The parser also accepts `:L82`, `:L80-L82`, and `:L80-82`, but rejects `:80-L82`.

Target paths resolve like this (every `ref` command; `ref list --json` shows the result as `targetFile`):

- an absolute path is used as is;
- a path starting with `./` or `../` is relative to the folder of the document holding the reference;
- any other path is relative to the Git root, or to the document's folder outside a Git repo. In `notes/review.md`, `source.md:82` means `<git root>/source.md`, while `./source.md:82` means `notes/source.md`.

Targets may combine hints:

- `~<mrfi>` is an MRFI (Markdown Robust Fragment Identifier): durable evidence about the passage that lets tools find it again after the target document changed. Generate it with `md ref <file> <startLine:startColumn-endLine:endColumn>`; it comes in the compact forms (`~떪딙낀...` Hangul by default, or base62 with `--format base62`) or the readable debug form (`--format debug`), e.g. `~{v0;r=82:1-82:63;fh=xxh64:34mytuNs;hh=smh64:4aee9a82fd91f407}` (`--profile min`). Copy it verbatim after the line range. Anything after `~` that is not a valid MRFI (for example a bare id like `~GdwjSq`, the old dz-review syntax) is rejected by `ref check` like any invalid reference; a review item id goes after `!` (below).
- `^stable-id` is a stable passage id defined in the target document with `<!-- ^stable-id -->`.
- `!<review-id>` names a review item: `source.md:82!rvw_5SUMpH`, `source.md!5SUMpH` (no line range needed), or a bare `!5SUMpH` for an item of the document holding the reference. Any unique prefix of the id works (case-insensitive, with or without `rvw_`), such as the short id shown by `critique list`. `critique ref check` reports an unknown or ambiguous id, and an id that belongs to another file than the target (naming that file). Ids of other files are known once `critique list` has seen those files. With a line range, put `!` after the lines; without one, the last `!` followed by id characters ends the path.
- A backslash escapes a marker character in a target path: `\!`, `\~`, `\^`, `\;` and `\\`. For example `notes\!draft.md!5SUMpH` points at an item of the file `notes!draft.md`. Other backslashes are kept as they are.

References can be embedded in a conversation message. A `ref:` statement ends at the end of its line: put any explanation on the next line, since text after a target makes `ref check` report it as an invalid target.

```markdown
<!--
@me%궩거깇걸 Pourquoi parler du SAS ici ?
@agent%궩거깇걸 ref: 02_trame_commentee.md:82~{v0;r=82:1-82:63;fh=xxh64:34mytuNs;hh=smh64:4aee9a82fd91f407}
@me Je vois, on reformule.
-->
```

Refs may carry source snapshots using labelled delimiters:

```markdown
<!-- ref%궩거깇걸:
  02_trame_commentee.md:82~{v0;r=82:1-82:63;fh=xxh64:34mytuNs;hh=smh64:4aee9a82fd91f407} {&&rFZEOtB
  SAS : permet d'envoyer/récupérer des fichiers depuis le cloud.
  rFZEOtB&&};
-->
```

Nested snapshots are valid when labels differ. `dz-review ref check` rejects duplicate nested labels, missing files, invalid targets, missing `^` ids, invalid `~` MRFIs, missing, ambiguous or misplaced `!` review ids, text left after a target that is not a hint, and stale snapshots. Snapshot comparison ignores delimiter-label changes. Generated snapshots are limited to 10 source lines by default; use `dz-review ref show --snapshot-lines <count>` to change the limit, or `--snapshot-lines 0` for unlimited snapshots.

Use `dz-review ref snapshots [file...]` to print only snapshot blocks with a short provenance header. Add repeated `--ref <selector>` filters to keep only specific refs; selectors match the source location (`doc.md:12`), target location (`source.md:82`), or snapshot label (`rFZEOtB`). `ref snapshots` also accepts `--snapshot-lines <count>`.

## Roles

Use only these durable roles in active conversations:

- `@agent` for the agent's rationale, change summary, or response.
- `@me` for the human's review comment.

If a human wrote a quick bare note, normalize it:

```markdown
{?? @ This seems too strong. ??}
```

becomes:

```markdown
{?? @me This seems too strong. ??}
```

Do not alter the meaning while normalizing.

## Replying To A Thread

Append new messages to the existing block:

```markdown
{?? @agent I added the sentence because it follows the A3 decision. @me It should mention the data constraint too. @agent Done. I added the data constraint and kept the A3 reference. ??}
```

Do not collapse, reorder, or rewrite previous messages while the thread is unresolved. The history matters because it replaces an external review system.

## Changing Text From A Comment

When a human comment asks for a text change:

1. Make the document change.
2. Add a new `@agent` message in the same thread explaining the change.
3. Leave the thread active until the human validates it.

Example:

```markdown
The service stores generated summaries with trace metadata. {?? @me Please say whether source documents are stored too. @agent Done. I clarified that source documents remain in the existing system and only generated summaries plus trace metadata are stored here. ??}
```

## Custom Review Annotations

Use custom review annotations when the proposed change is local and concrete:

```markdown
Addition: {++new text++} Deletion: {--old text--} Replacement: {~~old text~>new text~~} Highlight: {==text to review==} Comment: {>>review note<<} Discussion: {?? @agent Please validate this sentence. ??}
```

Cancelling an annotation means preserving the pre-review text:

- `{++new++}` -> remove the annotation entirely.
- `{--old--}` -> `old`.
- `{==text==}` -> `text`.
- `{>>comment<<}` -> remove the annotation entirely.
- `{~~old~>new~~}` -> `old`.
- `{?? discussion ??}` -> remove the discussion.

Applying an annotation means accepting the proposed result:

- `{++new++}` -> `new`.
- `{--old--}` -> remove the annotation entirely.
- `{==text==}` -> `text`.
- `{>>comment<<}` -> remove the annotation entirely.
- `{~~old~>new~~}` -> `new`.
- `{?? discussion ??}` -> remove the discussion.

## Validation And Cleanup

Treat a trailing human `ok`, `OK`, `@me ok`, or explicit "resolved" message as validation. After validation:

1. Apply or cancel any custom review annotation according to the requested outcome.
2. Remove the active conversation block.
3. Keep a durable comment only when it documents useful rationale, uncertainty, or provenance.

Durable Markdown comment:

```markdown
<!-- Justification: The wording follows the validated glossary term. -->
```

Durable Obsidian comment:

```markdown
%% Justification : The wording follows the validated glossary term. %%
```

Delete review chatter that no longer has documentary value.

### Checking The Syntax

`critique check [file...]` reports what reads differently than it looks: an unclosed block or a timestamp that is no date (errors, exit 1), and warnings for a delimiter of another block type left unbalanced inside a block (`{?? <!-- ??}`), a closer outside any block, a former colon marker (`@me:` is text, write `@me` then a blank), a marker glued to an opener (`<!--@me x`: text, put a blank between them; glued to the closer, `q @me-->`, it is a marker), a code fence never closed (the rest of the file is then code, so its review syntax is not read), a `%` after a marker that is no timestamp, and an invalid `ref:` target. `--strict` fails on warnings too; `--json` gives the list. `critique session done` runs the same check on the session files: errors fail the handoff, warnings are listed. Escape a delimiter meant as text (see Delimiters Inside A Message) instead of leaving a warning.

## Final Answer Checklist

After working with review syntax, report:

- which files changed;
- which discussions received an `@agent` reply;
- which discussions were cleaned after validation;
- which unresolved discussions remain for the human.

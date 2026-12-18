# MRFI — Markdown Robust Fragment Identifiers

MRFI creates durable references to passages in Markdown documents that survive edits. Resolution is evidence-based: a locator carries multiple independent signals (hashes, anchors, structural path, context windows), and the resolver combines them to relocate the passage. In critique, MRFI backs both persistent item IDs and passage references in review threads.

## Reference Forms in Review Context

| Form                  | Meaning                                               | Example                           |
| --------------------- | ----------------------------------------------------- | --------------------------------- |
| `^stable-id`          | Anchor in target doc (`<!-- ^stable-id -->`)          | `ref: source.md:82^install_sdk`   |
| `~<compact>`          | MRFI, Hangul or Base62 (from `md ref <file> <range>`) | `ref: source.md:82~떪딙낀...`     |
| `~{v0;key=value;...}` | MRFI, debug encoding (readable, valid)                | `~{v0;r=42:1-42:68;fh=xxh64:...}` |

Anchors (`^`) are not MRFI locators; they resolve by ID lookup. References after `~` are MRFI locators (compact Hangul or Base62, or debug form). A bare id such as the old `~GdwjSq`, or a review item id, is not an MRFI and is rejected by `ref check`.

## Passage References (`ref:` comments)

Syntax:

```markdown
<!-- ref: file.md:82~{v0;r=82:1-82:63;fh=xxh64:34mytuNs;hh=smh64:4aee9a82fd91f407} -->
<!-- ref: file.md:82^stable-id -->
<!-- ref%2026-06-16T17:35:35+0200: file.md:82~{v0;r=82:1-82:63;fh=xxh64:34mytuNs;hh=smh64:4aee9a82fd91f407} -->
```

Multiple targets separated by `;`:

```markdown
<!-- ref: source.md:82~{v0;r=82:1-82:63;fh=xxh64:34mytuNs;hh=smh64:4aee9a82fd91f407}; ../other.md:40^anchor -->
```

Snapshots embed source text inline using labelled delimiters:

```markdown
<!-- ref%궩거깇걸:
  source.md:82~{v0;r=82:1-82:63;fh=xxh64:34mytuNs;hh=smh64:4aee9a82fd91f407} {&&rFZEOtB
  Passage content here.
  rFZEOtB&&};
-->
```

CLI commands:

| Command                            | Purpose                                          |
| ---------------------------------- | ------------------------------------------------ |
| `critique ref check [file...]`     | Validate refs (stale snapshots, missing targets) |
| `critique ref list [file...]`      | List refs and referenced passages                |
| `critique ref show [file...]`      | Print docs with referenced passages expanded     |
| `critique ref snapshots [file...]` | Print only snapshot blocks                       |

## MRFI-Backed Persistent IDs

critique assigns stable item IDs using MRFI references internally. IDs survive document edits (reordering, adding/removing sections). The mapping is stored in `.critique/reference-map.json`. The agent does not manage this directly -- it is handled by `critique session start` and `critique session done`.

## Resolution Statuses

| Status      | Meaning                                | Agent action                  |
| ----------- | -------------------------------------- | ----------------------------- |
| `exact`     | Single candidate, exact evidence match | Safe to act on                |
| `confident` | Single best candidate, clear margin    | Safe to act on                |
| `ambiguous` | Multiple candidates, cannot separate   | Re-snapshot or ask human      |
| `stale`     | Location found but content contradicts | Update reference, investigate |
| `not_found` | No candidate anywhere in document      | Investigate, regenerate       |
| `invalid`   | Locator cannot be decoded              | Fix the reference             |

When `critique ref check` reports issues, re-snapshot the reference or update it. Read-only operations may use any status; destructive edits require `exact` or `confident` plus a strong signal.

## Generation Profiles

| Profile   | Fields                              | Use                     |
| --------- | ----------------------------------- | ----------------------- |
| `min`     | `r`, `fh`, `hh`, `a` (when present) | Smallest useful locator |
| `default` | min + `p`, `ctx`, `doc`             | Standard balance        |
| `full`    | default + `o`, `ph`                 | Maximum resilience      |

critique uses these profiles when generating passage references. The `q` (quote) field is opt-in only in all profiles.

## Further Reading

Full normative spec: `docs/specs/mrfi.md`. MRFI resolution and generation are implemented once, in the `md-manipulator` crate, shared by `md` (markdown-surgeon) and critique.

---
title: issue edits strip indentation from the first body line
status: todo
priority: '3'
assignee: null
due_date: null
labels:
- bug
depends_on: []
created: 2026-12-22T19:51:40Z
updated: 2026-12-23T10:50:35Z
---

Editing an issue strips leading indentation from its first body line. A body that opens with an indented code block loses the indentation that marks that line as code, even when the edit changes only a frontmatter field.

## Cause

The mdstore-core parser trimmed the body. Commit `0ae308e` fixes that on mdstore main, but the fix is not yet released. Tisket's `Cargo.toml:79` pins mdstore-core to git revision `9d75b12`, which predates the fix.

Tisket also trims the body itself. On main at `d04c1bb`, `split_body_scratch` calls `.trim()` in `src/issue.rs:143` and `src/issue.rs:146`. On the write path, `serialize_issue` calls `join_body_scratch` in `src/issue.rs:235`; that helper calls `body.trim()` in `src/issue.rs:179`. Updating the dependency alone leaves both local paths stripping indentation.

## Reproduction (main at d04c1bb)

1. In an existing open issue's Markdown file, put a blank line after the frontmatter and make the first body line `    let x = 1;`, with four leading spaces.
2. Run `tisket issue edit <id> --title "Changed title"`.
3. Read the file again. The first body line is now `let x = 1;` without the four spaces. The title edit should leave those spaces intact.

## Acceptance

- Tisket depends on an mdstore-core revision or release that includes `0ae308e`.
- `split_body_scratch` preserves the first body line's indentation, with and without scratch notes.
- The `serialize_issue` write path preserves the first body line's indentation.
- A regression test for a frontmatter-only edit of a body beginning with an indented code block fails before the fixes and passes afterward, with and without scratch notes.

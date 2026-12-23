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
updated: 2026-12-22T19:51:40Z
---

Any edit to an issue strips leading indentation from the first body line. When the body opens with an indented code block, its first line loses the indentation that marks it as code.

This fix waits for the next mdstore release carrying the indentation fix, which tisket must adopt before completing its own change.

## Cause

Two places trim the body. In mdstore's src/document.rs, `parse_with` calls `body.trim()`. In tisket's src/issue.rs:140, `split_body_scratch` calls `.trim()` on the body it returns. tisket is locked at mdstore-core 0.5.0.

The mdstore fix is in progress. Adopting that fix alone leaves tisket's scratch splitter trimming the same indentation, so both changes are required.

## Reproduction (tisket 0.2.6; main at e93b192)

Use an issue file whose body starts with an indented code block. Make any edit to the issue and read it back. The first body line no longer has its original leading indentation.

## Acceptance

- tisket adopts the mdstore release containing the parse fix, and `split_body_scratch` preserves leading body indentation.
- A regression test first reproduces the loss, then verifies that a body whose first line is indented reads back unchanged after an edit.

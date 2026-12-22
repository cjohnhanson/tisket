---
title: issue create accepts titles that produce an empty slug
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

`tisket issue create` accepts an empty title or a title with no ASCII letters or digits. These titles produce an empty slug, so the issue id becomes `<prefix>-` and the file becomes `<prefix>-.md`.

This minor defect waits because the current fixes cover only defects that destroy text.

## Cause

`create_issue` at src/repo.rs:462 calls `slugify(title)` and checks only for a duplicate slug. `slugify`, re-exported from mdstore, keeps ASCII letters and digits, converts other runs to `-`, and trims `-` from the result. There is no check that the resulting slug is nonempty.

## Reproduction (tisket 0.2.6; main at e93b192)

In a tracker without an existing empty slug, create an issue with an empty title. Repeat in a separate tracker with a title that contains no ASCII letters or digits. Each title is accepted and produces an issue file named `<prefix>-.md`.

## Acceptance

- Creation refuses any title that produces an empty slug, reports why the title cannot be used, and writes no issue file.
- Regression tests cover both an empty title and a nonempty title with no ASCII letters or digits. Titles that produce a nonempty slug remain accepted.

---
title: issue show reports a shared slug as not found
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

When two issue files share a slug, `tisket issue show` reports that the issue is not found. The issues exist, but the error gives no matching ids for the caller to choose from.

This minor defect waits because the current fixes cover only defects that destroy text.

## Cause

`resolve_id` at src/repo.rs:321 collects slug matches and returns a match only when there is exactly one. Multiple matches fall through to `IssueNotFound`. The four-character prefix branch in the same function already returns `AmbiguousPrefix` when more than one issue matches.

## Reproduction (tisket 0.2.6; main at e93b192)

In one tracker, have issue files `aa11-s.md` and `bb22-s.md`. Run `tisket issue show s`. It reports that the issue is not found instead of identifying the ambiguous slug and the matching ids.

## Acceptance

- A slug with multiple matches produces an ambiguity error that names every matching id. For the reproduction, the error includes `aa11-s` and `bb22-s`.
- Regression tests cover multiple slug matches, a unique slug match, and no match. A unique match still resolves, and an absent slug still reports not found.

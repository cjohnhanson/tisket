---
title: issue edit loses the original text of numeric tag and front matter values
status: todo
priority: '2'
assignee: null
due_date: null
labels:
- bug
depends_on: []
created: 2026-12-22T19:51:40Z
updated: 2026-12-22T19:51:40Z
---

`tisket issue edit` changes the written form of numeric values. Tag values lose leading zeros or become numbers when their text parses as a number. An edit also changes `ver: 1.10` to `ver: 1.1` in front matter that tisket does not model. The original text is lost.

This issue waits for the maintainer to decide whether to quote tag values so they round-trip or keep tag values as strings.

## Cause

`edit_issue` in src/repo.rs, around line 790, tries to parse each `--tag` value as `i64`, then as `f64`, and keeps a string only if both fail. Conversion to numbers is documented; loss of leading zeros and the original written form is not.

## Reproduction (tisket 0.2.6; main at e93b192)

For an existing issue, `tisket issue edit <id> --tag zip=00123` stores `123`. Editing with `--tag sha=1234567e8` stores `123456700000000.0`.

For the front matter case, put `ver: 1.10` in an issue file and make any edit to the issue. The file then holds `ver: 1.1`.

## Acceptance

- Record and document the choice between quoting tag values for round-trip preservation and keeping tag values as strings. The documentation states how numeric-looking values are stored.
- Add regression tests for `zip=00123` and `sha=1234567e8`. The chosen behavior preserves their original text through an edit and read-back.
- An unrelated edit preserves `ver: 1.10` in front matter that tisket does not model, with a regression test.

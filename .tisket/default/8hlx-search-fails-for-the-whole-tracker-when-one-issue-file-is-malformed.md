---
title: search fails for the whole tracker when one issue file is malformed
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

One malformed issue file makes `tisket search` fail for the whole tracker. Valid issues cannot be searched, although `tisket issue list` skips the same file and lists the rest.

This minor defect waits because the current fixes cover only defects that destroy text.

## Cause

`search_issues_in_dir` in src/repo.rs, around line 1047, uses `?` on `read_issue_file` and `issue::parse_issue`. The first read or parse error aborts the search.

## Reproduction (tisket 0.2.6; main at e93b192)

Use a tracker with valid issue files and one malformed issue file. Search for text in a valid issue. The malformed file aborts the search. Run `tisket issue list` against the same tracker; it skips the malformed file and lists the remaining issues.

Issue `niro` records the related directory-level failure when a project's `.closed` directory cannot be scanned.

## Acceptance

- Search skips an issue file that cannot be read or parsed, names the skipped file, and returns matches from valid files, as `issue list` does.
- A regression test first reproduces the malformed-file failure, then verifies that search returns a match from a valid file and identifies the skipped file.

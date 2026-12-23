---
title: tisket duplicates mdstore's plain-stem validation
status: todo
priority: '3'
assignee: null
due_date: null
labels:
- refactor
depends_on: []
created: 2026-12-22T19:51:40Z
updated: 2026-12-22T19:51:40Z
---

tisket keeps a private `is_plain_stem` even though mdstore exposes the same validation as `mdstore::is_plain_stem`. The duplicate rules can drift, leaving tisket and mdstore with different definitions of a valid file stem.

This minor maintenance defect waits because the current fixes cover only defects that destroy text.

## Cause

In tisket 0.2.6, main at e93b192, the private function is at src/repo.rs:13. The dependency is locked at mdstore-core 0.5.0, and mdstore's public function is in its src/store.rs. Both reject empty input, a leading `.`, `/`, `\`, and NUL. tisket also lists `.` and `..` explicitly; mdstore rejects both through its leading-dot rule.

## Acceptance

- tisket calls `mdstore::is_plain_stem`, and the private copy is removed.
- The existing path-traversal tests still pass. The shared function continues to reject empty input, a leading `.`, `/`, `\`, and NUL, including `.` and `..`.

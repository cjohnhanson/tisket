---
title: tui body saves can overwrite edits, and body rules are missing from help
status: todo
priority: '3'
assignee: null
due_date: null
labels: []
depends_on: []
created: 2026-12-23T10:50:35Z
updated: 2026-12-23T10:50:35Z
---

These independent follow-ups cover a remaining save race, unused code, and gaps in help after the write lock was added. References are to main at `d04c1bb`. The store lock protects a read-change-write from another process's writes.

## TUI body comparison runs outside the lock

`save_body` reads and compares the current body in `src/tui/app.rs:442`, then calls `ops::set_body` separately. That call reaches the locked edit through `src/ops.rs:208`. A write between the comparison and the save is overwritten. Hold the store lock across the fresh read, comparison, and save; retain the edited text when a conflict prevents saving.

## Unused scratch helper

`Repo::ensure_scratch_notes` in `src/repo.rs:949` has no caller on main. Remove the unused method.

## Check help omits duplicate IDs

The help in `src/cli.rs:158` lists broken references and store problems but omits duplicate IDs. `check` reports them with kind `duplicate` in `src/workspace.rs:466`. Include duplicate IDs in the command's help.

## Body restrictions and refusal wording disagree

The refusal in `src/error.rs:88` calls `## Scratch Notes` a “heading”; `docs/file-format.md:130` calls it a “header”. The format document does not explain the refusal of a body containing that heading or an unclosed code block. Use one term and document both restrictions. The creation test in `src/repo.rs:1772` also returns this refusal, although no issue was written. Replace “is unchanged” with wording accurate for both creation and editing.

## Body help omits the scratch commands

The `--body` help in `src/cli.rs:544` says scratch notes stay unchanged but does not tell users how to change them. Point to `tisket scratch`.

## Acceptance

- A regression test reproduces a competing write during a TUI body save; the save preserves the newer body and retains the editor text on conflict.
- No definition or reference to `ensure_scratch_notes` remains.
- `tisket check --help` names duplicate IDs.
- The format documentation states both body restrictions, uses the same term as the refusal, and refusal tests cover accurate wording for creation and editing.
- `tisket issue edit --help` points from `--body` to `tisket scratch`.

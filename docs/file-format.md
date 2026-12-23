<!-- metadata
title: tisket file format
description: Issue IDs, statuses, the files tisket reads and writes, and its JSON output
type: reference
-->

# tisket file format

Each issue is a markdown file with YAML frontmatter. The files live in git next to the code they describe.

## ID resolution

Tisket resolves an issue ID from several forms. Each form works wherever a command takes `<ID>`:

- **Full ID** — `ab12-fix-the-widget` (an exact match of the filename stem)
- **Short prefix** — `ab12` (a 4-character `[a-z0-9]` prefix; only one issue may match)
- **Slug** — `fix-the-widget` (the part after the prefix; only one issue may match)
- **Legacy ID with no prefix** — for an issue created before tisket added prefixes

Tisket returns an error if more than one issue matches the prefix.

## Statuses

tisket uses a fixed set of workflow statuses:

| Status | Wire value | Category |
|--------|-----------|----------|
| Discovery | `discovery` | Active |
| Todo | `todo` | Active, pickable |
| In Progress | `in_progress` | Active |
| Blocked | `blocked` | Active, pickable |
| Paused | `paused` | Active, pickable |
| Done | `done` | Terminal |
| Cancelled | `cancelled` | Terminal |

By convention, an open issue has an active status and a closed issue
has a terminal status. Tisket does not check this: the directory
records whether an issue is open or closed, and a closed issue is in
`.closed/` whatever its status. "Pickable" identifies a candidate for
an agent workflow to inspect. The workflow must check dependencies,
ownership, and whether a block or pause has cleared before starting.
Tisket does not enforce that policy.

Tisket parses the legacy value `backlog` as `todo`.

## Repository configuration: `tisket.yml`

This file is at the repository root.

```yaml
tisket_dir: .tisket
```

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `tisket_dir` | string | `.tisket` | Directory that holds the projects and the issues |
| `additional_instructions` | string | `""` | Unread. `prime` once appended it. The key still parses; `tisket check` reports it when set |

## Project configuration: `<tisket_dir>/<project>/project.yml`

```yaml
name: default
```

| Field | Type | Description |
|-------|------|-------------|
| `name` | string | Project name |

## Issue files

An open issue is a markdown file at `<tisket_dir>/<project>/<id>.md`. A closed issue is a markdown file at `<tisket_dir>/<project>/.closed/<id>.md`.

The filename stem is the issue ID. It has a 4-character random prefix, a hyphen, and a slug of the title, such as `ab12-fix-the-widget.md`.

### Structure

```text
---
<YAML frontmatter>
---

<body — free-form markdown>

## Scratch Notes

<scratch content>
```

One file holds all three sections: the frontmatter, the body, and the scratch notes. The body and the scratch notes are optional.

### Frontmatter schema

```yaml
title: Issue title
status: todo
priority: null
assignee: null
due_date: 2025-06-15
labels: []
depends_on: []
children: []
created: 2025-01-15T10:30:00Z
updated: 2025-01-15T10:30:00Z
tags:
  sprint: 12
```

| Field | Type | Required | Default | Description |
|-------|------|----------|---------|-------------|
| `title` | string | yes | | Issue title. Tisket writes it unquoted unless YAML needs the quotes |
| `status` | string | yes | `todo` | One of the fixed statuses. See Statuses above |
| `priority` | string or null | no | null | Priority level. The convention is `1`=urgent, `2`=high, `3`=medium, `4`=low |
| `assignee` | string or null | no | null | The person responsible for the issue |
| `due_date` | string or null | no | null | Due date, usually YYYY-MM-DD. Tisket writes it unquoted |
| `labels` | list of strings | no | `[]` | Free-form labels |
| `depends_on` | list of strings | no | `[]` | Issue IDs that must close first |
| `children` | list of strings | no | `[]` | The issues this epic contains. An entry may name another tracker, as `alias:id`. Containment does not block pickup |
| `created` | string or null | no | auto | ISO 8601 timestamp. Tisket sets it at creation |
| `updated` | string or null | no | auto | ISO 8601 timestamp. Tisket updates it on every edit |
| `tags` | mapping | no | `{}` | Your own keys and values. `--where <key>:<value>` filters on them, and `issue edit --tag`/`--untag` maintains them |

Tisket writes a null field as `null`, so an unset priority reads `priority: null`. A modelled string that YAML would read as a number is quoted, so a priority set to `1` reads `priority: '1'`. A list is written one item per line.

`--tag` stores a value as a number only if the number prints as the same text and the text has no exponent. `--tag sprint=12` gives `sprint: 12` and JSON `"sprint": 12`. Other values stay strings with unchanged text, including `3e42`. Tisket quotes a string that it would otherwise read as another type: `--tag version=1.10` gives `version: '1.10'` and JSON `"version": "1.10"`. `--where <key>:<value>` finds issues with the text given to `--tag`, except for `label`, `status`, and `project`. For these keys, `--where` reads issue fields. Callers that read `tags` must accept strings or numbers.

Tisket keeps every frontmatter key it does not model. An edit can rewrite unquoted numbers under `tags` or keys tisket does not model, including numbers you or another tool write. For example, `1.10` becomes `1.1`. Use quotes to keep the exact text: `'1.10'`.

### Body

The body is everything between the closing `---` of the frontmatter and the `## Scratch Notes` header. It is free-form markdown. A blank line separates it from the frontmatter.

A `## Scratch Notes` line inside a closed code block or HTML block, such as `<!--` or `<pre>`, is body text. Tisket refuses body text with this header outside a code block or HTML block.

A body can leave a code block or an HTML block open. If the issue has scratch notes, tisket writes a closing line and then `<!-- tisket: end of body -->` before the header. Neither line belongs to the body. Tisket omits both from `issue show` and JSON output. In rare cases, tisket writes only the comment line after a blank line to mark an otherwise unclear body end. This example shows the added lines after a body that leaves a code block open:

````text
```sh
make test
```
<!-- tisket: end of body -->

## Scratch Notes
````

Tisket 0.2.6 and earlier did not write the closing line and marker described above. Tisket reads notes in these files if the block stays open to the end, or if fences in the notes do not pair with the body's fences. The next write adds the lines.

Some files remain ambiguous because the same text can be an example. Tisket reads notes as body text when they close the body's block. This includes `-->` after an open `<!--`, even as an arrow, and any `>` after an open `<!DOCTYPE`. It also includes `?>` after `<?`, `]]>` after `<![CDATA[`, and an end tag such as `</pre>`. One lone fence of the same kind has the same effect. Tisket also reads a longer heading such as `## Scratch Notes from Monday` as body text. The same applies to the header directly after an HTML tag line with no blank line between. Version 0.2.6 read both as scratch notes.

The opposite also occurs. If a closed example holds the header between blank lines and a later code block without a language stays open, tisket reads the text after that header as scratch notes.

If a stored body holds a line starting with `## Scratch Notes`, `issue edit --body` refuses a new body that omits that line. A new body can indent the line. The error names the line and gives the steps. `tisket check` warns about each file with such a line in its body.

### Scratch Notes

The `## Scratch Notes` section is optional and comes at the end of the file. Use it for agent working notes, short-lived context, and observations during the work. Manage it with the `tisket scratch` commands, or edit the file directly.

## JSON output format

With `--format json`, each issue looks like this:

```console
$ tisket issue show ab12 --format json
{
  "assignee": "alice",
  "body": "Full body text here.",
  "children": [
    "ef56-a-child-issue"
  ],
  "closed": false,
  "depends_on": [
    "cd34-other-issue"
  ],
  "due_date": "2025-06-15",
  "id": "ab12-fix-the-widget",
  "labels": [
    "bug",
    "frontend"
  ],
  "priority": "3",
  "project": "default",
  "scratch": "Agent notes here.",
  "status": "todo",
  "tags": {
    "sprint": 12
  },
  "title": "Fix the widget"
}

```

Tisket writes a null field as JSON `null`. `tisket issue list --format json` returns an array of these objects.

## Directory layout

```text
repo/
  tisket.yml
  .tisket/
    default/
      project.yml
      ab12-fix-the-widget.md
      cd34-add-tests.md
      .closed/
        ef56-old-bug.md
    backend/
      project.yml
      gh78-api-endpoint.md
```

## Git integration

tisket is git-aware. In a git repository, `issue list` and `issue show`
compare the current issue file with committed versions on other branches.
They compare title, status, priority, assignee, due date, labels, and
dependencies, plus the presence of body and scratch text. They do not
compare the full text or another worktree's uncommitted files.
The results appear as follows:

- In the `issue list` text output, tisket adds a `*` to the status, such as `todo*`, when a compared field differs on a listed branch.
- In `issue show` text output, "Other branches" lists local and remote-tracking branches whose committed trees hold the issue's file at the same path. tisket skips a branch at HEAD's commit. A symbolic ref such as `origin/HEAD` still appears when it resolves to that commit. Each branch name is followed by the compared fields that differ, if any.

This comparison only reads and never blocks. Tisket ignores a git failure without a message.

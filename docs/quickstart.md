<!-- metadata
title: "Quickstart"
description: "Install tisket, initialize a tracker in a git repository, and create and close your first issue."
type: tutorial
-->

# Quickstart

Tisket is a plaintext, git-tracked issue tracker. Each issue is a Markdown file with YAML frontmatter in `.tisket/` inside your git repository. Tisket works offline and needs no external service or API tokens.

## Install

Install `tisket` using one of these package managers:

```sh
brew install cjohnhanson/tap/tisket
cargo install --locked tisket
uv tool install tisket
npm install -g tisket
```

The command is `tisket`, whichever package you install. For other installation methods, see the [README Install section](../README.md#install).

Confirm that `tisket` is installed:

```console
$ tisket --version
tisket 0.2.6

```

## Initialize a tracker

Work in a new empty directory. Initialize a git repository and a tracker:

```console
$ git init -q -b main

$ tisket init

```

`tisket init` prints nothing. It creates `tisket.yml` and `.tisket/default/project.yml`.

## Create an issue

Create an issue. Run `tisket issue list` to see its ID and status:

```console
$ tisket issue create "Write a repository overview" -b 'Create README.md. It must say that this repository keeps issues beside code.'

$ tisket issue list
ID                                STATUS  TITLE
ab12-write-a-repository-overview  todo    Write a repository overview

```

`tisket issue create` prints nothing. Each ID starts with a generated four-character prefix followed by the title's slug. Your prefix will differ from `ab12`.

## Inspect the issue

Commands accept the slug alone. Print the issue with `tisket issue show`. Read the Markdown file in `.tisket/default/` with `cat`. Replace `ab12` with your prefix in the file path:

```console
$ tisket issue show write-a-repository-overview
ab12-write-a-repository-overview (default)

  Title:    Write a repository overview
  Status:   todo

Create README.md. It must say that this repository keeps issues beside code.

$ cat .tisket/default/ab12-write-a-repository-overview.md
---
title: Write a repository overview
status: todo
priority: null
assignee: null
due_date: null
labels: []
depends_on: []
created: [..]
updated: [..]
---

Create README.md. It must say that this repository keeps issues beside code.

```

In the file, `[..]` marks the timestamps from your run.

## Close the issue

Close the issue. List closed issues:

```console
$ tisket issue close write-a-repository-overview

$ tisket issue list --closed
ID                                STATUS  TITLE
ab12-write-a-repository-overview  done    Write a repository overview

```

Closing moves the file into `.tisket/default/.closed/`.

## Next steps

- [Getting started with tisket](getting-started.md): define an issue, save its progress, and finish it from another terminal
- [Workflow](workflow.md): daily issue management past the basics
- [What is Tisket?](what-is-tisket.md): design, file format, status lifecycle
- [CLI reference](cli-reference.md): complete command documentation

Run `tisket prime` to print what tisket is and how to use it for a coding agent's context.


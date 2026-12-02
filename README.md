# tisket

A plaintext, git-tracked issue tracker. Each issue is a markdown file
with YAML frontmatter. The files live in `.tisket/` inside your git
repo. Tisket needs no external service and no API tokens. It works
offline. Coding agents read and write issues as ordinary file
operations instead of calls to a hosted API.

## Install

The command is `tisket`, whichever package you install.

**[Archives of precompiled binaries are available for macOS and
Linux.](https://github.com/cjohnhanson/tisket/releases)** The Linux
binaries are static executables. Each archive holds the binary, its man
pages, the README and the licence. There is no Windows build.

| Package manager | Package | Command |
| --- | --- | --- |
| [Homebrew](https://brew.sh) | [cjohnhanson/tap/tisket](https://github.com/cjohnhanson/homebrew-tap) | `brew install cjohnhanson/tap/tisket` |
| [Cargo](https://doc.rust-lang.org/cargo/) | [tisket](https://crates.io/crates/tisket) | `cargo install --locked tisket` |
| [uv](https://docs.astral.sh/uv/) | [tisket](https://pypi.org/project/tisket/) | `uv tool install tisket` |
| [npm](https://www.npmjs.com) | [tisket](https://www.npmjs.com/package/tisket) | `npm install -g tisket` |

On Debian or Ubuntu, download the `.deb` from the [releases
page](https://github.com/cjohnhanson/tisket/releases) and install it:

```sh
wget https://github.com/cjohnhanson/tisket/releases/download/v0.2.6/tisket_0.2.6-1_amd64.deb
sudo dpkg -i tisket_0.2.6-1_amd64.deb
```

To run it once without installing anything:

```sh
uvx tisket issue list
npx tisket issue list
```

### Building

tisket is written in Rust, so you need a [Rust
installation](https://www.rust-lang.org/) to compile it. tisket compiles
with Rust 1.88 or newer. A C compiler is needed as well, which
`aws-lc-sys` uses for its cryptography.

To build tisket:

```sh
git clone https://github.com/cjohnhanson/tisket
cd tisket
cargo build --release
./target/release/tisket --version
```

## Usage

Follow [Getting started with tisket](docs/getting-started.md) to define
a task, save a checkpoint, and finish from another terminal.

In a git repository, create the tracker and two issues. Then list,
filter, label, show, search, and close them:

```console
$ tisket init

$ tisket issue create "Fix the thing"

$ tisket issue create "Upgrade TLS certificates" -s discovery

$ tisket issue list
ID                             STATUS     TITLE
ab12-fix-the-thing             todo       Fix the thing
cd34-upgrade-tls-certificates  discovery  Upgrade TLS certificates

$ tisket issue list -s todo
ID                  STATUS  TITLE
ab12-fix-the-thing  todo    Fix the thing

$ tisket issue edit ab12 --add-label urgent

$ tisket issue show ab12
ab12-fix-the-thing (default)

  Title:    Fix the thing
  Status:   todo
  Labels:   urgent

$ tisket search "TLS|certificates"
ID                             STATUS     PROJECT  TITLE                     MATCH
cd34-upgrade-tls-certificates  discovery  default  Upgrade TLS certificates  title

$ tisket issue close ab12

$ tisket issue list --closed
ID                  STATUS  TITLE
ab12-fix-the-thing  done    Fix the thing

```

`tisket store list` shows this tracker and the trackers it declares.
`tisket docs` lists the bundled documentation, and `tisket docs <topic>`
prints one page.

## How it works

Each issue is one file. The filename has a 4-character random prefix
and a slug from the title. The file holds YAML frontmatter for the
metadata and a markdown body. Tisket moves a closed issue to
`.closed/`.

```text
.tisket/
  default/                           # project directory
    ab12-fix-the-widget.md           # open issue
    .closed/
      cd34-old-resolved-thing.md     # closed issue
```

An issue moves through a status lifecycle: `discovery` → `todo` →
`in_progress` → `done` (or `cancelled`). An issue can also be `blocked`
or `paused`.

### Scratch notes

Each issue can have a `## Scratch Notes` section below the issue body.
An agent appends its working notes there: investigation logs,
approaches that failed, and partial findings. The problem description
above stays unchanged.

```console
$ tisket scratch cd34 append "Confirmed: the certificates expire on 2026-12-01"

$ tisket scratch cd34 read
Confirmed: the certificates expire on 2026-12-01

```

### Git-aware divergence detection

When you list or show an issue, tisket reads the same file path from
other branches' committed trees. It compares selected fields. If a
compared field, such as status, assignee, or priority, differs,
`issue list` adds a `*` to the status. `issue show` lists branches
holding the file, even when their copies are identical. tisket does
not compare an open issue with its closed copy on another branch.

## Serving over MCP

`tisket serve` offers the same tracker to a Model Context Protocol
client. The library answers both interfaces, so the server returns what
the CLI returns.

- `tisket serve` speaks MCP on stdin and stdout.
- `tisket serve --bind 127.0.0.1:7432` serves over HTTP at `/mcp` on
  that address.
- `tisket serve --access read-write` also allows appending to working
  notes.

The server is read-only by default. With `--access read-write` it adds
one write: appending to an issue's scratch notes. A caller cannot
create an issue, change a status, or edit a body through the server. A
served tracker has no authentication: bind it to `127.0.0.1`, or put a
proxy that authenticates in front of it.

## Documentation

- [What is Tisket?](docs/what-is-tisket.md) — design, file format, status lifecycle
- [Quickstart](docs/quickstart.md) — installation, tracker initialization, first closed issue
- [Getting Started](docs/getting-started.md) — first issue walkthrough
- [Workflow](docs/workflow.md) — daily issue management past the basics
- [How to organize dependencies and epics](docs/how-to-organize-dependencies-and-epics.md)
- [How to reconcile issue state across worktrees](docs/how-to-reconcile-worktree-state.md)
- [File format](docs/file-format.md) — every field of an issue file
- [CLI Reference](docs/cli-reference.md) — complete command documentation

`tisket docs` prints the same pages from the installed binary.

## Related

Tisket belongs to a group of plaintext, git-tracked, agent-readable
tools.

- [zettel](https://github.com/cjohnhanson/zettel) — zettelkasten notes for a repository
- [almanac](https://github.com/cjohnhanson/almanac) — agent skill index, over pluggable sources
- [gaff](https://github.com/cjohnhanson/gaff) — context-lifecycle handler for coding agents
- [missouri](https://github.com/cjohnhanson/missouri) — end-to-end tests as directed graphs of filesystem states
- [mdstore](https://github.com/cjohnhanson/mdstore) — the frontmattered markdown library tisket stores issues with

## License

MIT.

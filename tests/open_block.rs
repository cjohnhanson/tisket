//! A body can leave a code block or an HTML comment open. Such a body
//! still takes scratch notes, and both read back as written, for new
//! issues and for files an earlier version wrote.

use camino::Utf8PathBuf;
use tisket::{CreateIssueOptions, EditIssueOptions, Repo};

struct Tracker {
    dir: tempfile::TempDir,
    repo: Repo,
}

impl Tracker {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::try_from(dir.path().to_path_buf()).unwrap();
        Repo::init(&root).unwrap();
        let repo = Repo::open(&root).unwrap();
        if !repo.list_projects().unwrap().iter().any(|p| p == "default") {
            repo.create_project("default").unwrap();
        }
        Self { dir, repo }
    }

    fn path(&self) -> std::path::PathBuf {
        self.dir.path().join(".tisket/default/aaaa-t.md")
    }

    /// A tracker that holds issue `aaaa` with this text below the front
    /// matter, as another program or an earlier version left it.
    fn holding(text: &str) -> Self {
        let t = Self::new();
        std::fs::write(
            t.path(),
            format!("---\ntitle: T\nstatus: todo\n---\n\n{text}\n"),
        )
        .unwrap();
        t
    }

    fn create(&self, body: &str) -> tisket::Result<String> {
        let opts = CreateIssueOptions {
            body: Some(body.to_string()),
            ..Default::default()
        };
        self.repo.create_issue("New one", "default", opts)
    }

    fn read(&self, id: &str) -> (String, String) {
        let issue = self.repo.find_issue(id).unwrap();
        (issue.body, issue.scratch)
    }

    fn set_body(&self, body: &str) -> tisket::Result<()> {
        self.repo.edit_issue(
            "aaaa",
            EditIssueOptions {
                body: Some(body),
                ..Default::default()
            },
        )
    }

    fn set_status(&self, id: &str) {
        self.repo
            .edit_issue(
                id,
                EditIssueOptions {
                    status: Some("blocked"),
                    ..Default::default()
                },
            )
            .unwrap();
    }
}

fn pair(body: &str, scratch: &str) -> (String, String) {
    (body.to_string(), scratch.to_string())
}

/// Create with `body`, append `notes`, then change a field and close and
/// reopen the issue. Body and notes stay as written at each step.
fn keeps(body: &str, notes: &str) {
    let t = Tracker::new();
    let id = t.create(body).unwrap();
    assert_eq!(t.read(&id), pair(body, ""), "after create");
    t.repo.scratch_append(&id, notes).unwrap();
    assert_eq!(t.read(&id), pair(body, notes), "after append");
    t.set_status(&id);
    t.repo.close_issue(&id, None).unwrap();
    t.repo.reopen_issue(&id, None).unwrap();
    assert_eq!(t.read(&id), pair(body, notes), "after other writes");
    t.repo.scratch_append(&id, "second").unwrap();
    assert_eq!(t.read(&id), pair(body, &format!("{notes}\nsecond")));
    t.repo.scratch_clear(&id).unwrap();
    assert_eq!(t.read(&id), pair(body, ""), "after clear");
}

#[test]
fn an_open_backtick_fence_keeps_body_and_notes() {
    keeps("Run this:\n\n```sh\nmake test", "note one");
}

#[test]
fn an_open_long_fence_keeps_body_and_notes() {
    keeps("Run this:\n\n`````\n```\nmake test\n```", "note one");
}

#[test]
fn an_open_tilde_fence_keeps_body_and_notes() {
    keeps("Run this:\n\n~~~\nmake test", "note one");
}

#[test]
fn an_open_html_comment_keeps_body_and_notes() {
    keeps("Text.\n\n<!-- to do\n\nmore", "note one");
}

#[test]
fn other_open_html_blocks_keep_body_and_notes() {
    for open in [
        "<pre>\ntext",
        "<script>\ntext",
        "<style>\ntext",
        "<textarea>\ntext",
        "<?php\ntext",
        "<![CDATA[\ntext",
        "<!DOCTYPE\ntext",
    ] {
        keeps(open, "note one");
    }
}

#[test]
fn an_indented_open_fence_keeps_body_and_notes() {
    keeps("Run this:\n\n   ```sh\n   make test", "note one");
}

#[test]
fn an_open_fence_in_a_list_item_keeps_body_and_notes() {
    keeps("- Run this:\n\n  ```sh\n  make test", "note one");
}

#[test]
fn an_open_fence_with_crlf_lines_keeps_body_and_notes() {
    keeps(
        "Run this:\r\n\r\n```sh\r\nmake test",
        "note one\r\n\r\nnote two",
    );
}

/// The first fence line in the notes would close the body's open block,
/// or the notes would end inside a block of their own.
#[test]
fn notes_with_code_blocks_keep_an_open_body() {
    for notes in [
        "```\ncargo test\n```",
        "```rust\nfn main() {}\n```",
        "seen:\n\n```\none\n```\n\nand\n\n```sh\ntwo\n```",
        "```\nstill open",
        "--> <!-- x -->",
    ] {
        keeps("Run this:\n\n```\nmake test", notes);
        keeps("Text.\n\n<!-- to do", notes);
    }
}

/// The header text in a block is an example, closed or not.
#[test]
fn a_block_that_holds_the_header_text_stays_in_the_body() {
    for body in [
        "Example:\n\n```\n\n## Scratch Notes\n\n```",
        "Example:\n\n```\n\n## Scratch Notes\n\nnote",
        "Example:\n\n~~~\n## Scratch Notes\n~~~\n\nThen:\n\n```sh\nmake",
        "Example:\n\n```markdown\nb\n\n## Scratch Notes\n\nn\n```\n\nThen:\n\n```\nmake",
        "Example:\n\n```markdown\nb\n\n## Scratch Notes\n\n```rust\nx\n```",
        "Example:\n\n<!--\n\n## Scratch Notes\n\n-->",
    ] {
        keeps(body, "note one");
    }
}

/// A body that ends with the line tisket writes after a body is still
/// the caller's text.
#[test]
fn a_body_that_ends_with_the_end_marker_is_kept() {
    keeps("text\n\n<!-- tisket: end of body -->", "note one");
    keeps("```\ntext\n<!-- tisket: end of body -->", "note one");
    keeps("```\ntext\n```\n<!-- tisket: end of body -->", "note one");
}

/// Files earlier versions wrote: the body, the header, the notes, with
/// nothing between them that closes the body's block.
#[test]
fn notes_after_an_open_block_in_an_earlier_file_are_found_and_kept() {
    for body in [
        "Run this:\n\n```sh\nmake test",
        "Run this:\n\n~~~\nmake test",
        "Text.\n\n<!-- to do",
        "Run this:\n\n  ```\n  make test",
    ] {
        let t = Tracker::holding(&format!("{body}\n\n## Scratch Notes\n\nnote one"));
        assert_eq!(t.read("aaaa"), pair(body, "note one"));
        t.set_status("aaaa");
        assert_eq!(t.read("aaaa"), pair(body, "note one"), "after a field edit");
        t.set_body("New body.").unwrap();
        assert_eq!(t.read("aaaa"), pair("New body.", "note one"));
    }
}

#[test]
fn an_earlier_file_with_crlf_lines_keeps_its_notes() {
    let body = "Run this:\r\n\r\n```\r\nmake test";
    for notes in ["note one", "```\r\nx\r\n```"] {
        let t = Tracker::holding(&format!("{body}\r\n\r\n## Scratch Notes\r\n\r\n{notes}"));
        assert_eq!(t.read("aaaa"), pair(body, notes));
        t.set_body("New body.").unwrap();
        assert_eq!(t.read("aaaa"), pair("New body.", notes));
    }
}

/// Code in the notes pairs its fences with the body's open one, so
/// CommonMark puts the header inside a block that closes.
#[test]
fn notes_with_code_blocks_in_an_earlier_file_are_found_and_kept() {
    let body = "Run this:\n\n```sh\nmake test";
    for notes in [
        "```\ncargo test\n```",
        "seen:\n\n```rust\nfn main() {}\n```",
        "```\none\n```\n\nand\n\n```sh\ntwo\n```",
    ] {
        let t = Tracker::holding(&format!("{body}\n\n## Scratch Notes\n\n{notes}"));
        assert_eq!(t.read("aaaa"), pair(body, notes));
        t.set_body("New body.").unwrap();
        assert_eq!(t.read("aaaa"), pair("New body.", notes));
    }

    let body = "Example:\n\n```\n## Scratch Notes\n```\n\nThen:\n\n```sh\nmake";
    let t = Tracker::holding(&format!("{body}\n\n## Scratch Notes\n\nnote one"));
    assert_eq!(t.read("aaaa"), pair(body, "note one"), "after an example");

    let body = "```\n\n## Scratch Notes\n\n```\n\nThen:\n\n```\nmake";
    let t = Tracker::holding(&format!("{body}\n\n## Scratch Notes\n\n```\nx\n```"));
    assert_eq!(t.read("aaaa"), pair(body, "```\nx\n```"), "the last header");
}

/// Each HTML construct with a named end hides the header as an open
/// fence does. The notes are found, take more text, and outlive a body
/// edit.
#[test]
fn notes_after_each_open_html_construct_in_an_earlier_file_are_kept() {
    for open in [
        "<!-- to do",
        "<script>",
        "<style>",
        "<pre>",
        "<textarea>",
        "<?php",
        "<!DOCTYPE",
        "<![CDATA[",
    ] {
        let body = format!("Fix it\n\n{open}");
        let t = Tracker::holding(&format!("{body}\n\n## Scratch Notes\n\nnote one"));
        assert_eq!(t.read("aaaa"), pair(&body, "note one"));
        t.repo.scratch_append("aaaa", "more").unwrap();
        assert_eq!(t.read("aaaa"), pair(&body, "note one\nmore"));
        t.set_body("Fix it now").unwrap();
        assert_eq!(t.read("aaaa"), pair("Fix it now", "note one\nmore"));
    }
}

/// Issue text whose notes can read as body text: the text, the line that
/// starts the notes, and that line's number below the front matter.
const AMBIGUOUS: [(&str, &str, usize); 16] = [
    // The notes close the body's block.
    (
        "Fix it\n\n<!-- TODO\n\n## Scratch Notes\n\nparser --> store",
        "## Scratch Notes",
        5,
    ),
    (
        "Fix it\n\n<!-- TODO\n\n## Scratch Notes\n\ndone <!-- ok -->",
        "## Scratch Notes",
        5,
    ),
    (
        "x\n\n<!DOCTYPE html\n\n## Scratch Notes\n\n> ship it",
        "## Scratch Notes",
        5,
    ),
    (
        "x\n\n<!DOCTYPE html\n\n## Scratch Notes\n\na --> b",
        "## Scratch Notes",
        5,
    ),
    (
        "x\n\n<?php a\n\n## Scratch Notes\n\nb ?> c",
        "## Scratch Notes",
        5,
    ),
    (
        "x\n\n<![CDATA[ a\n\n## Scratch Notes\n\nb ]]> c",
        "## Scratch Notes",
        5,
    ),
    (
        "x\n\n<pre>\na\n\n## Scratch Notes\n\nb </pre> c",
        "## Scratch Notes",
        6,
    ),
    (
        "x\n\n<script>\na\n\n## Scratch Notes\n\nb </script> c",
        "## Scratch Notes",
        6,
    ),
    (
        "x\n\n<style>\na\n\n## Scratch Notes\n\nb </style> c",
        "## Scratch Notes",
        6,
    ),
    (
        "Run:\n\n```sh\nmake\n\n## Scratch Notes\n\nmake lint\n```",
        "## Scratch Notes",
        6,
    ),
    (
        "Run:\n\n~~~\nmake\n\n## Scratch Notes\n\nmake lint\n~~~",
        "## Scratch Notes",
        6,
    ),
    // A heading 0.2.6 read as the header.
    (
        "body\n\n## Scratch Notes from Monday\n\nnote",
        "## Scratch Notes from Monday",
        3,
    ),
    (
        "body\n\n## Scratch Notes ##\n\nnote",
        "## Scratch Notes ##",
        3,
    ),
    (
        "body\r\n\r\n## Scratch Notes ##\r\n\r\nnote",
        "## Scratch Notes ##",
        3,
    ),
    // No blank line after an HTML tag line.
    (
        "body\n\n<div>x</div>\n## Scratch Notes\n\nnote",
        "## Scratch Notes",
        4,
    ),
    // An example, then notes in a block of their own.
    (
        "```\n## Scratch Notes\n```\n\n<!-- a\n\n## Scratch Notes\n\nb --> c",
        "## Scratch Notes",
        2,
    ),
];

/// `holding` puts five lines before the text.
const LINES_BEFORE: usize = 5;

/// A new body without the line is refused, and the file keeps every
/// byte. The error names the file and the line.
#[test]
fn a_new_body_that_drops_a_header_line_is_refused() {
    for (text, header, line) in AMBIGUOUS {
        let t = Tracker::holding(text);
        let before = std::fs::read_to_string(t.path()).unwrap();
        let err = t.set_body("New body.").unwrap_err();
        assert!(
            matches!(&err, tisket::Error::BodyLineDropped { line: l, text: h, .. }
                if *l == line + LINES_BEFORE && h == header),
            "{text:?}: {err:?}"
        );
        let shown = err.to_string();
        let place = format!(
            "default/aaaa-t.md, line {}: '{header}'",
            line + LINES_BEFORE
        );
        assert!(shown.contains(&place), "{shown}");
        assert_eq!(std::fs::read_to_string(t.path()).unwrap(), before);
    }
}

fn delete_line(t: &Tracker, number: usize) {
    let text = std::fs::read_to_string(t.path()).unwrap();
    let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
    assert!(lines[number - 1].starts_with("## Scratch Notes"));
    lines.remove(number - 1);
    std::fs::write(t.path(), lines.concat()).unwrap();
}

/// The first way out of the refusal: delete the line, add the copied
/// text as notes, and run the edit again.
#[test]
fn the_steps_for_notes_keep_them() {
    for (text, header, line) in AMBIGUOUS {
        if text.matches("## Scratch Notes").count() > 1 {
            continue;
        }
        let notes = text.split_once(header).unwrap().1.trim();
        let t = Tracker::holding(text);
        t.set_body("New body.").unwrap_err();
        delete_line(&t, line + LINES_BEFORE);
        t.repo.scratch_append("aaaa", notes).unwrap();
        t.set_body("New body.").unwrap();
        assert_eq!(t.read("aaaa"), pair("New body.", notes), "{text:?}");
    }
}

/// The second way out: the line is an example, so delete it and run the
/// edit again. Notes under a header of their own stay.
#[test]
fn the_steps_for_an_example_replace_the_body() {
    let example = "Example:\n\n```\n## Scratch Notes\n\nx\n```";
    for (text, notes) in [
        (example.to_string(), ""),
        (format!("{example}\n\n## Scratch Notes\n\nreal"), "real"),
    ] {
        let t = Tracker::holding(&text);
        t.set_body("New body.").unwrap_err();
        delete_line(&t, 4 + LINES_BEFORE);
        t.set_body("New body.").unwrap();
        assert_eq!(t.read("aaaa"), pair("New body.", notes));
    }
}

/// A new body that holds the line is an ordinary edit. If the stored
/// body holds the line twice, one copy in the new body is not enough.
#[test]
fn a_new_body_that_keeps_the_header_line_is_saved() {
    let t = Tracker::holding("Body.\n\n## Scratch Notes from Monday\n\nnote");
    let edited = "Text.\n\n## Scratch Notes from Monday\n\nshorter";
    t.set_body(edited).unwrap();
    assert_eq!(t.read("aaaa"), pair(edited, ""));

    let t = Tracker::holding("Example:\n\n```\n## Scratch Notes\n```");
    let indented = "- Example:\n\n  ```\n  ## Scratch Notes\n  ```";
    t.set_body(indented).unwrap();
    assert_eq!(t.read("aaaa"), pair(indented, ""), "only indented");

    let example = "```\n## Scratch Notes\n```";
    let t = Tracker::holding(&format!(
        "{example}\n\n<!-- a\n\n## Scratch Notes\n\nb --> c"
    ));
    let err = t.set_body(example).unwrap_err();
    assert!(
        matches!(err, tisket::Error::BodyLineDropped { line: 12, .. }),
        "{err:?}"
    );
}

/// Every write that does not replace the body still works on such a
/// file, and keeps the whole body.
#[test]
fn other_writes_keep_an_ambiguous_body() {
    for (text, _, _) in AMBIGUOUS {
        let t = Tracker::holding(text);
        t.set_status("aaaa");
        t.repo.scratch_write("aaaa", "more").unwrap();
        t.repo.close_issue("aaaa", None).unwrap();
        assert_eq!(t.read("aaaa"), pair(text, "more"));
    }
}

/// The whole-body write behind the terminal UI follows the same rule.
#[test]
fn the_shared_body_write_refuses_too() {
    let t = Tracker::holding(AMBIGUOUS[0].0);
    let root = Utf8PathBuf::try_from(t.dir.path().to_path_buf()).unwrap();
    let ws = tisket::workspace::Workspace::open(&root).unwrap();
    let err = tisket::ops::set_body(&t.repo, &ws, "aaaa-t", "New body.").unwrap_err();
    assert!(
        matches!(err, tisket::Error::BodyLineDropped { .. }),
        "{err:?}"
    );
}

/// An example in a closed block is legal, so `check` warns and passes.
#[test]
fn check_warns_about_a_header_line_in_a_body() {
    let check = |t: &Tracker| {
        let config = t.dir.path().join("user.yml");
        std::fs::write(&config, "").unwrap();
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_tisket"))
            .arg("--root")
            .arg(t.dir.path())
            .arg("--user-config")
            .arg(&config)
            .arg("check")
            .output()
            .unwrap();
        (out.status.code(), String::from_utf8(out.stdout).unwrap())
    };
    let t = Tracker::holding(AMBIGUOUS[0].0);
    let (code, out) = check(&t);
    assert_eq!(code, Some(0), "{out}");
    assert!(
        out.contains("1 warning(s):\n  default/aaaa-t.md → body contains '## Scratch Notes'"),
        "{out}"
    );
    assert!(out.ends_with("no problems found\n"), "{out}");

    let t = Tracker::holding("Body.\n\n## Scratch Notes\n\nnote");
    assert_eq!(check(&t), (Some(0), "no problems found\n".to_string()));
}

/// The block that stays open to the end of the file holds the header,
/// so the header counts whatever the notes hold and however it is spaced.
#[test]
fn notes_that_leave_a_block_open_in_an_earlier_file_are_found() {
    let body = "Run this:\n\n```sh\nmake test";
    for (file, notes) in [
        (
            format!("{body}\n\n## Scratch Notes\n\n<!-- later"),
            "<!-- later",
        ),
        (format!("{body}\n## Scratch Notes\nnote one"), "note one"),
    ] {
        assert_eq!(Tracker::holding(&file).read("aaaa"), pair(body, notes));
    }
}

/// An example in a closed block is body text in a file on disk too,
/// whatever other blocks come after it.
#[test]
fn a_closed_example_in_an_existing_file_stays_in_the_body() {
    for body in [
        "```markdown\nb\n\n## Scratch Notes\n\nn\n```",
        "```markdown\nb\n\n## Scratch Notes\n\n```\n\nThen:\n\n```sh\nmake\n```",
        "```markdown\nb\n\n## Scratch Notes\n\nn\n```\n\nThen:\n\n```sh\nmake",
        "```\n## Scratch Notes\n```\n\nThen:\n\n```\nmake",
        "````markdown\nb\n\n## Scratch Notes\n\n```rust\nx\n```\n````",
        "<!--\n\n## Scratch Notes\n\n-->\n\ntext",
        "`````md\nb\n\n## Scratch Notes\n\n```rust\nx\n```\n`````\n\nThen:\n\n`````sh\nmake\n`````",
        // The tight header is not how tisket writes one.
        "```\n## Scratch Notes\n\nx\n```\n\nThen:\n\n```\nmake",
        "```\n\n## Scratch Notes\nx\n```\n\nThen:\n\n```\nmake",
    ] {
        let t = Tracker::holding(body);
        assert_eq!(t.read("aaaa"), pair(body, ""));
        t.repo.scratch_append("aaaa", "note one").unwrap();
        assert_eq!(t.read("aaaa"), pair(body, "note one"));
    }
}

/// The file closes the block in front of the notes, so other markdown
/// programs, and earlier versions, see the header too.
#[test]
fn the_file_closes_the_block_before_the_notes() {
    for (body, closing) in [("```sh\nmake test", "```"), ("<!-- to do", "-->")] {
        let t = Tracker::holding(body);
        t.repo.scratch_append("aaaa", "note one").unwrap();
        let text = std::fs::read_to_string(t.path()).unwrap();
        let end = format!(
            "{body}\n{closing}\n<!-- tisket: end of body -->\n\n## Scratch Notes\n\nnote one\n"
        );
        assert!(text.ends_with(&end), "{text}");
    }
}

/// A person who removes the closing line and leaves the marker loses no
/// body text.
#[test]
fn a_marker_without_a_closing_line_takes_no_body_text() {
    let t =
        Tracker::holding("one\ntwo\n<!-- tisket: end of body -->\n\n## Scratch Notes\n\nnote one");
    assert_eq!(t.read("aaaa"), pair("one\ntwo", "note one"));
}

/// A create that is refused never made a file, so its error must not
/// speak of a file that did not change.
#[test]
fn a_refused_create_says_what_is_true() {
    let t = Tracker::new();
    let err = t
        .create("body\n\n## Scratch Notes\n\nfrom create")
        .unwrap_err()
        .to_string();
    assert!(!err.contains("unchanged"), "{err}");
    assert!(err.starts_with("nothing was written"), "{err}");
    assert!(err.contains("'## Scratch Notes' header"), "{err}");
    assert!(
        !err.contains("open"),
        "names a cause that is not here: {err}"
    );
    let issues = t.repo.list_issues(None, None, None, None, false, &[]);
    assert!(issues.unwrap().is_empty());
}

/// An edit can open a block in front of stored notes, by a new body or
/// by added text.
#[test]
fn an_edit_that_opens_a_block_keeps_the_notes() {
    for notes in ["note one", "a --> b", "make lint\n```", "```\nx\n```"] {
        for open in ["```sh\nmake", "<!-- a", "<?php\nx", "<pre>\nx"] {
            let t = Tracker::holding(&format!("Body.\n\n## Scratch Notes\n\n{notes}"));
            t.set_body(open).unwrap();
            assert_eq!(t.read("aaaa"), pair(open, notes));

            let t = Tracker::holding(&format!("Body.\n\n## Scratch Notes\n\n{notes}"));
            let opts = EditIssueOptions {
                append: Some(open),
                ..Default::default()
            };
            t.repo.edit_issue("aaaa", opts).unwrap();
            assert_eq!(t.read("aaaa"), pair(&format!("Body.\n\n{open}"), notes));
        }
    }
}

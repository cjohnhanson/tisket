use std::fmt;
use std::str::FromStr;

use chrono::Utc;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{Error, Result};

/// The fixed workflow statuses. An issue carries exactly one, and it
/// decides whether the issue is open, closed, or ready for pickup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Discovery,
    Todo,
    InProgress,
    Blocked,
    Paused,
    Done,
    Cancelled,
}

impl Status {
    /// Return true for an active status. The issue is open and workable.
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Discovery | Self::Todo | Self::InProgress | Self::Blocked | Self::Paused
        )
    }

    /// Return true for a terminal status. The issue is closed.
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Cancelled)
    }

    /// Return true for a status that allows pickup for work.
    pub fn is_pickable(self) -> bool {
        matches!(self, Self::Todo | Self::Blocked | Self::Paused)
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::Discovery => "discovery",
            Self::Todo => "todo",
            Self::InProgress => "in_progress",
            Self::Blocked => "blocked",
            Self::Paused => "paused",
            Self::Done => "done",
            Self::Cancelled => "cancelled",
        };
        f.write_str(s)
    }
}

impl FromStr for Status {
    type Err = Error;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s {
            "discovery" => Ok(Self::Discovery),
            "todo" => Ok(Self::Todo),
            "in_progress" => Ok(Self::InProgress),
            "blocked" => Ok(Self::Blocked),
            "paused" => Ok(Self::Paused),
            "done" => Ok(Self::Done),
            "cancelled" => Ok(Self::Cancelled),
            // Legacy alias.
            "backlog" => Ok(Self::Todo),
            _ => Err(Error::InvalidStatus { status: s.into() }),
        }
    }
}

impl Serialize for Status {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Status {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct IssueFrontmatter {
    pub title: String,
    pub status: Status,
    pub priority: Option<String>,
    pub assignee: Option<String>,
    pub due_date: Option<String>,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    /// The issues this one contains. An epic lists its children here.
    /// Containment is not blocking, so `depends_on` keeps its meaning.
    /// An entry can name another store: `alias:id`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<String>,
    pub created: Option<String>,
    pub updated: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub tags: std::collections::BTreeMap<String, yaml_serde::Value>,
    /// Frontmatter keys tisket does not model. They are kept so an edit
    /// never drops a key a user or another tool added.
    #[serde(flatten)]
    pub extra: yaml_serde::Mapping,
}

#[derive(Debug, Clone, Serialize)]
pub struct Issue {
    pub id: String,
    pub project: String,
    pub frontmatter: IssueFrontmatter,
    pub body: String,
    pub scratch: String,
    pub closed: bool,
    pub diverges: bool,
    pub branch_statuses: Vec<crate::git::BranchStatus>,
}

pub fn parse_issue(content: &str) -> Result<(IssueFrontmatter, String, String)> {
    let doc = mdstore::document::parse::<IssueFrontmatter>(content).map_err(|e| match e {
        mdstore::Error::MissingFrontmatter | mdstore::Error::UnclosedFrontmatter => {
            Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, e))
        }
        mdstore::Error::Yaml(ye) => Error::Yaml(ye),
        other => Error::Store(other.to_string()),
    })?;

    let (body, scratch) = split_body_scratch(&doc.body);
    Ok((doc.frontmatter, body, scratch))
}

fn split_body_scratch(content: &str) -> (String, String) {
    match scratch_header(content) {
        Some((start, end)) => (
            content[..start].trim().to_string(),
            content[end..].trim().to_string(),
        ),
        None => (content.trim().to_string(), String::new()),
    }
}

/// Where the scratch header line is: the first level-2 heading, as
/// CommonMark reads the text, whose line is exactly `## Scratch Notes`,
/// trailing spaces aside. Returns the byte range of that line with its
/// newline. A longer heading such as `## Scratch Notes from Tuesday`,
/// or the header inside a code block, stays body text.
pub(crate) fn scratch_header(content: &str) -> Option<(usize, usize)> {
    use pulldown_cmark::{Event, HeadingLevel, Parser, Tag};
    Parser::new(content)
        .into_offset_iter()
        .find_map(|(event, range)| match event {
            Event::Start(Tag::Heading {
                level: HeadingLevel::H2,
                ..
            }) => {
                let start = content[..range.start].rfind('\n').map_or(0, |i| i + 1);
                let end = content[start..]
                    .find('\n')
                    .map_or(content.len(), |i| start + i + 1);
                (content[start..end].trim_end() == SCRATCH_HEADER).then_some((start, end))
            }
            _ => None,
        })
}

const SCRATCH_HEADER: &str = "## Scratch Notes";

/// The text below the frontmatter: the body, then the scratch section
/// when there are scratch notes.
fn join_body_scratch(body: &str, scratch: &str) -> String {
    let mut full_body = body.trim().to_string();
    if !scratch.trim().is_empty() {
        if !full_body.is_empty() {
            full_body.push_str("\n\n");
        }
        full_body.push_str(SCRATCH_HEADER);
        full_body.push_str("\n\n");
        full_body.push_str(scratch.trim());
    }
    full_body
}

/// True when the parser reads back the body and scratch the writer
/// joins. A body that leaves a code block open hides the scratch
/// header after it, and a body that holds the header gives part of
/// itself to the scratch section.
pub(crate) fn round_trips(body: &str, scratch: &str) -> bool {
    let (b, s) = split_body_scratch(&join_body_scratch(body, scratch));
    b == body.trim() && s == scratch.trim()
}

/// Serialize an issue to frontmattered markdown.
///
/// yaml_serde writes the YAML, so a title, label, dependency, or tag
/// value that holds a comma, a quote, a colon, or a backslash is
/// escaped correctly. A file this function cannot parse back breaks
/// every repo-wide command, so nothing here writes YAML by hand. The
/// scratch notes stay a `## Scratch Notes` section after the body, so
/// the parser still splits them out.
///
/// A hand-edited value the writer refuses returns the writer's reason,
/// never an empty string: an empty string written back destroys the
/// issue. `Repo` names the issue file in the error.
pub fn serialize_issue(
    fm: &IssueFrontmatter,
    body: &str,
    scratch: &str,
) -> std::result::Result<String, String> {
    let now = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let filled = IssueFrontmatter {
        title: fm.title.clone(),
        status: fm.status,
        priority: fm.priority.clone(),
        assignee: fm.assignee.clone(),
        due_date: fm.due_date.clone(),
        labels: fm.labels.clone(),
        depends_on: fm.depends_on.clone(),
        children: fm.children.clone(),
        created: Some(fm.created.clone().unwrap_or_else(|| now.clone())),
        updated: Some(fm.updated.clone().unwrap_or(now)),
        tags: fm.tags.clone(),
        extra: fm.extra.clone(),
    };

    let doc = mdstore::document::Document {
        frontmatter: filled,
        body: join_body_scratch(body, scratch),
    };
    mdstore::document::serialize(&doc).map_err(|e| e.to_string())
}

pub fn new_frontmatter(title: &str, status: Status) -> IssueFrontmatter {
    let now = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    IssueFrontmatter {
        title: title.into(),
        status,
        priority: None,
        assignee: None,
        due_date: None,
        labels: vec![],
        depends_on: vec![],
        children: vec![],
        created: Some(now.clone()),
        updated: Some(now),
        tags: std::collections::BTreeMap::new(),
        extra: yaml_serde::Mapping::new(),
    }
}

pub fn update_timestamp(fm: &mut IssueFrontmatter) {
    fm.updated = Some(Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string());
}

#[cfg(test)]
mod tests {
    use super::Status;

    #[test]
    fn is_active_returns_true_for_non_terminal_statuses() {
        assert!(Status::Discovery.is_active());
        assert!(Status::Todo.is_active());
        assert!(Status::InProgress.is_active());
        assert!(Status::Blocked.is_active());
        assert!(Status::Paused.is_active());
    }

    #[test]
    fn is_active_returns_false_for_terminal_statuses() {
        assert!(!Status::Done.is_active());
        assert!(!Status::Cancelled.is_active());
    }

    #[test]
    fn is_terminal_returns_true_for_done_and_cancelled() {
        assert!(Status::Done.is_terminal());
        assert!(Status::Cancelled.is_terminal());
    }

    #[test]
    fn is_terminal_returns_false_for_non_terminal_statuses() {
        assert!(!Status::Discovery.is_terminal());
        assert!(!Status::Todo.is_terminal());
        assert!(!Status::InProgress.is_terminal());
        assert!(!Status::Blocked.is_terminal());
        assert!(!Status::Paused.is_terminal());
    }

    #[test]
    fn is_pickable_returns_true_for_todo_blocked_paused() {
        assert!(Status::Todo.is_pickable());
        assert!(Status::Blocked.is_pickable());
        assert!(Status::Paused.is_pickable());
    }

    #[test]
    fn is_pickable_returns_false_for_non_pickable_statuses() {
        assert!(!Status::Discovery.is_pickable());
        assert!(!Status::InProgress.is_pickable());
        assert!(!Status::Done.is_pickable());
        assert!(!Status::Cancelled.is_pickable());
    }
}

#[cfg(test)]
mod serialize_tests {
    use super::*;

    fn round_trip(
        fm: &IssueFrontmatter,
        body: &str,
        scratch: &str,
    ) -> (IssueFrontmatter, String, String) {
        let text = serialize_issue(fm, body, scratch).expect("these fields serialize");
        parse_issue(&text).expect("a serialized issue must parse back")
    }

    #[test]
    fn metacharacters_in_fields_round_trip() {
        // Commas, brackets, quotes, colons, and a backslash are what a
        // hand-rolled writer gets wrong. Each must survive a round
        // trip through serialize and parse.
        let mut tags = std::collections::BTreeMap::new();
        tags.insert(
            "note".to_string(),
            yaml_serde::Value::String("has: colon, and \"quote\"".to_string()),
        );
        let fm = IssueFrontmatter {
            title: r#"a: "quoted", [x] and a \ backslash"#.to_string(),
            status: Status::InProgress,
            priority: Some("high: now".to_string()),
            assignee: Some("a, b".to_string()),
            due_date: Some("2025-06-15".to_string()),
            labels: vec!["a, b".to_string(), "[c]".to_string()],
            depends_on: vec!["x: y".to_string()],
            children: vec![],
            created: Some("2000-01-01T00:00:00Z".to_string()),
            updated: Some("2000-01-02T00:00:00Z".to_string()),
            tags,
            extra: yaml_serde::Mapping::new(),
        };
        let (back, body, scratch) = round_trip(&fm, "the body", "some scratch");
        assert_eq!(back.title, fm.title);
        assert_eq!(back.labels, fm.labels);
        assert_eq!(back.depends_on, fm.depends_on);
        assert_eq!(back.priority, fm.priority);
        assert_eq!(back.assignee, fm.assignee);
        assert_eq!(back.tags, fm.tags);
        assert_eq!(body, "the body");
        assert_eq!(scratch, "some scratch");
    }

    #[test]
    fn unknown_frontmatter_keys_survive_an_edit() {
        let source = "---\ntitle: t\nstatus: todo\npriority:\nassignee:\nlabels: []\ndepends_on: []\ncreated: \"2020-01-01T00:00:00Z\"\nupdated: \"2020-01-01T00:00:00Z\"\nsprint: 42\nowner: alice\n---\n\nbody\n";
        let (mut fm, body, scratch) = parse_issue(source).unwrap();
        assert!(fm.extra.contains_key("sprint"), "unknown key captured");
        update_timestamp(&mut fm);
        let (back, _, _) = round_trip(&fm, &body, &scratch);
        assert_eq!(
            back.extra.get("owner").and_then(|v| v.as_str()),
            Some("alice")
        );
        assert_eq!(
            back.extra.get("sprint").and_then(yaml_serde::Value::as_i64),
            Some(42)
        );
    }

    /// Only a line that is exactly the header starts the scratch notes.
    /// A body heading that begins with the same words used to split the
    /// body there, and the next `scratch write` deleted the rest of it.
    #[test]
    fn a_longer_heading_stays_in_the_body() {
        let body = "intro\n\n## Scratch Notes from Tuesday\n\nmeeting text";
        let (b, s) = split_body_scratch(&format!("{body}\n\n## Scratch Notes\n\nreal"));
        assert_eq!(b, body);
        assert_eq!(s, "real");
    }

    /// A header inside a fenced code block is an example, not a header.
    #[test]
    fn a_header_in_a_code_fence_stays_in_the_body() {
        let body = "The file looks like this:\n\n```markdown\nbody\n\n## Scratch Notes\n\nnotes\n```\n\nafter the example";
        let (b, s) = split_body_scratch(body);
        assert_eq!(b, body);
        assert_eq!(s, "");
    }

    #[test]
    fn a_header_in_a_tilde_fence_stays_in_the_body() {
        let body = "Example:\n\n~~~\n## Scratch Notes\n~~~";
        assert_eq!(split_body_scratch(body), (body.to_string(), String::new()));
    }

    #[test]
    fn a_header_in_an_indented_fence_stays_in_the_body() {
        let body = "Example:\n\n  ```\n## Scratch Notes\n  ```";
        assert_eq!(split_body_scratch(body), (body.to_string(), String::new()));
    }

    /// A line that opens and closes backticks is inline code, not a
    /// fence, so the header after it is found.
    #[test]
    fn a_header_after_an_inline_backtick_line_is_found() {
        let (b, s) =
            split_body_scratch("```tisket init``` sets it up.\n\n## Scratch Notes\n\nnote");
        assert_eq!(b, "```tisket init``` sets it up.");
        assert_eq!(s, "note");
    }

    #[test]
    fn a_header_with_trailing_spaces_is_found() {
        let (b, s) = split_body_scratch("body\n\n## Scratch Notes  \n\nnote");
        assert_eq!((b.as_str(), s.as_str()), ("body", "note"));
    }

    /// A body that leaves a fence open hides the header written after
    /// it, so the pair does not round-trip and the write is refused.
    #[test]
    fn an_unclosed_fence_does_not_round_trip() {
        assert!(!round_trips("Run this:\n\n```sh\nmake test", "note"));
        assert!(round_trips("Run this:\n\n```sh\nmake test", ""));
        assert!(round_trips("Run this:\n\n```sh\nmake test\n```", "note"));
    }
}

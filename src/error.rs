#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a tisket repository (tisket.yml not found)")]
    NotInitialized,

    #[error("already initialized (tisket.yml exists)")]
    AlreadyInitialized,

    #[error("project '{0}' not found")]
    ProjectNotFound(String),

    #[error("project '{0}' already exists")]
    ProjectAlreadyExists(String),

    #[error("issue '{0}' not found")]
    IssueNotFound(String),

    /// `issue close --project` names a project that does not hold the
    /// issue. The issue exists, so "not found" would be false.
    #[error("issue '{0}' is in project '{1}', not '{2}'")]
    IssueInAnotherProject(String, String, String),

    #[error("ambiguous prefix '{0}': more than one issue matches")]
    AmbiguousPrefix(String),

    #[error("issue '{0}' already exists")]
    IssueAlreadyExists(String),

    #[error("store: {0}")]
    Store(String),

    /// A served tracker takes its arguments from the network, and a
    /// wrong type is a caller mistake, not an empty filter.
    #[error("'{0}' must be a string")]
    InvalidArgument(String),

    /// A request refused for a reason the message states in full.
    #[error("{0}")]
    Refused(String),

    #[error("{tool} needs the '{arg}' argument")]
    MissingArgument { tool: String, arg: String },

    #[error("invalid selector '{0}'; a selector is namespace:value")]
    InvalidSelector(String),

    #[error("alias '{0}' is not declared in stores.yml")]
    UndeclaredStore(String),

    #[error(
        "'{0}' is in tracker '{1}'. A declared tracker is read-only. Run the command from the tracker that owns the issue."
    )]
    ForeignWrite(String, String),

    #[error("issue '{0}' is not closed")]
    IssueNotClosed(String),

    #[error("issue '{0}' is already closed")]
    IssueAlreadyClosed(String),

    #[error("issue '{0}' is closed")]
    IssueClosed(String),

    /// The front matter holds a value the YAML writer refuses, such as
    /// `owner: {{ name }}`, which parses as a mapping used as a key.
    /// Writing anyway would empty the file.
    #[error(
        "issue '{path}' is unchanged: a frontmatter value cannot be saved ({reason}). Quote or correct the value, then run again."
    )]
    FrontmatterUnwritable { path: String, reason: String },

    /// A close would write over a closed issue that has the same ID.
    #[error(
        "a closed copy of issue '{0}' already exists. Review both files, keep the text you want, then rename or remove the closed copy and retry."
    )]
    ClosedCopyExists(String),

    /// A move would write over an issue of the same ID in the target
    /// project.
    #[error(
        "issue '{0}' already exists in project '{1}'. Rename one of the two files, then retry."
    )]
    IssueExistsInProject(String, String),

    /// The parser would not read back the body and scratch the writer
    /// joins, so writing would hide or move the scratch notes.
    #[error(
        "issue '{path}' is unchanged: body text contains an unclosed code block or a '## Scratch Notes' heading. Close the code block or remove the heading from the body, then run again. Use tisket scratch append or tisket scratch write for scratch notes."
    )]
    ScratchUnreadable { path: String },

    /// Text for `--body` or `--append` holds the scratch header. Writing
    /// it would give the file a second scratch section.
    #[error(
        "body text contains a '## Scratch Notes' section. Remove that section from the text passed to --body or --append; use tisket scratch write to replace scratch notes or tisket scratch append to add to them."
    )]
    BodyHoldsScratch,

    #[error("'{status}' is not a valid status")]
    InvalidStatus { status: String },

    #[error("unknown field '{0}'")]
    UnknownField(String),

    #[error("{0}")]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Yaml(#[from] yaml_serde::Error),

    #[error("{0}")]
    Docs(String),

    #[error("git: {0}")]
    Git(String),
}

pub type Result<T> = std::result::Result<T, Error>;

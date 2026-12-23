use camino::{Utf8Path, Utf8PathBuf};
use grep_matcher::Matcher;
use grep_regex::RegexMatcher;

use crate::config::{ProjectConfig, TisketConfig};
use crate::error::{Error, Result};

/// True when the text names one document, not a path.
///
/// An ID is joined onto a project directory to make a file path, so it
/// must hold no separator, no parent component, and no root. A served
/// tracker takes this text from the network.
fn is_plain_stem(input: &str) -> bool {
    !input.is_empty()
        && !input.contains('/')
        && !input.contains('\\')
        && input != "."
        && input != ".."
        && !input.starts_with('.')
        && !input.contains('\0')
}
use crate::git::{self, GitContext};
use crate::issue::Status;
use crate::issue::{self, Issue};
use crate::selector::{self, Selector};
use crate::slug::{extract_prefix, generate_prefix, slugify};

#[derive(serde::Serialize)]
pub struct SearchResult {
    pub issue: Issue,
    pub matched_fields: Vec<String>,
}

#[derive(Default)]
pub struct CreateIssueOptions {
    pub priority: Option<String>,
    pub assignee: Option<String>,
    pub due_date: Option<String>,
    pub labels: Option<String>,
    pub depends_on: Option<String>,
    pub children: Option<String>,
    pub status: Option<Status>,
    pub body: Option<String>,
}

#[derive(Default)]
pub struct EditIssueOptions<'a> {
    pub status: Option<&'a str>,
    pub assignee: Option<&'a str>,
    pub due_date: Option<&'a str>,
    pub title: Option<&'a str>,
    pub priority: Option<u8>,
    pub labels: Option<&'a str>,
    pub add_label: Option<&'a str>,
    pub remove_label: Option<&'a str>,
    pub depends_on: Option<&'a str>,
    pub children: Option<&'a str>,
    pub body: Option<&'a str>,
    pub append: Option<&'a str>,
    pub tags: &'a [(String, String)],
    pub untags: &'a [String],
}

pub struct Repo {
    pub root: Utf8PathBuf,
    pub config: TisketConfig,
    pub git: Option<GitContext>,
    /// The issue directory, already checked against the store root.
    /// The loader and the Repo must agree on which directory this
    /// tracker holds, so both take it from the same function.
    issues_dir: Utf8PathBuf,
    /// The authority to read and write inside the issue directory, and
    /// nowhere else.
    ///
    /// A checked path is a check every caller must remember. A handle
    /// is a check none of them can skip: the operating system refuses
    /// a name that leaves the directory, whoever built it.
    issues: mdstore::confined::StoreDir,
    /// Where a skipped file's warning goes. The command line prints it
    /// as it happens. The terminal UI holds the screen, so a line
    /// written to stderr would land on top of it; it collects instead.
    warnings: Warnings,
}

/// The destination of the warnings a tracker-wide read produces.
enum Warnings {
    Stderr,
    Collect(std::cell::RefCell<Vec<String>>),
}

impl Repo {
    /// Open a tracker whose warnings are collected rather than printed.
    /// [`Repo::take_warnings`] hands them over.
    pub fn open_quiet(root: &Utf8Path) -> Result<Self> {
        let mut repo = Self::open(root)?;
        repo.warnings = Warnings::Collect(std::cell::RefCell::default());
        Ok(repo)
    }

    /// The warnings collected since the last call. Empty for a tracker
    /// opened with [`Repo::open`], which prints them instead.
    pub fn take_warnings(&self) -> Vec<String> {
        match &self.warnings {
            Warnings::Stderr => Vec::new(),
            Warnings::Collect(cell) => cell.take(),
        }
    }

    fn warn(&self, message: String) {
        match &self.warnings {
            Warnings::Stderr => eprintln!("{message}"),
            Warnings::Collect(cell) => cell.borrow_mut().push(message),
        }
    }

    pub fn open(root: &Utf8Path) -> Result<Self> {
        let config_path = root.join("tisket.yml");
        if !config_path.exists() {
            return Err(Error::NotInitialized);
        }
        let content = std::fs::read_to_string(&config_path)?;
        let config: TisketConfig = yaml_serde::from_str(&content)?;
        let git = GitContext::open(root)?;
        // Resolve the directory once, here, through the one function
        // that decides containment.
        let issues_dir = mdstore::store::document_dir(root.as_std_path(), &config.tisket_dir)
            .map_err(|e| Error::Store(e.to_string()))?;
        let issues_dir = Utf8PathBuf::try_from(issues_dir)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let issues = mdstore::confined::StoreDir::open(issues_dir.as_std_path())
            .map_err(|e| Error::Store(e.to_string()))?;
        Ok(Repo {
            root: root.to_owned(),
            config,
            git,
            issues_dir,
            issues,
            warnings: Warnings::Stderr,
        })
    }

    /// Read one issue through the handle.
    ///
    /// The caller passes the path it already built. The name is taken
    /// back off it against the issue directory, so a path that does
    /// not sit inside the tracker is refused rather than read.
    fn read_issue_file(&self, path: &Utf8Path) -> Result<String> {
        let rel = self.relative(path)?;
        self.issues
            .read(&rel)
            .map_err(|e| Error::Store(e.to_string()))
    }

    /// Take the tracker's write lock. Every public method that reads
    /// an issue and writes it back holds the lock from the read to the
    /// write, so a parallel writer cannot write over a change it never
    /// read. Such a method takes it once, at its start, and calls only
    /// helpers that do not take it again.
    fn lock(&self) -> Result<mdstore::confined::StoreLock> {
        self.issues.lock().map_err(|e| Error::Store(e.to_string()))
    }

    /// Serialize an issue read from `source`. Front matter the YAML
    /// writer cannot emit is refused with that file's path, before
    /// anything is written.
    fn serialize(
        source: &Utf8Path,
        fm: &issue::IssueFrontmatter,
        body: &str,
        scratch: &str,
    ) -> Result<String> {
        if !issue::reads_back(body, scratch) {
            return Err(Error::ScratchUnreadable {
                path: source.to_string(),
                reason: "body text contains a '## Scratch Notes' header outside a code block. That header would turn part of the body into scratch notes. Remove the header from the body. Add scratch notes with tisket scratch append or tisket scratch write.",
            });
        }
        issue::serialize_issue(fm, body, scratch).map_err(|reason| Error::FrontmatterUnwritable {
            path: source.to_string(),
            reason,
        })
    }

    /// Write one issue through the handle.
    fn write_issue_file(&self, path: &Utf8Path, contents: &str) -> Result<()> {
        let rel = self.relative(path)?;
        self.issues
            .write(&rel, contents)
            .map_err(|e| Error::Store(e.to_string()))
    }

    /// Move one issue inside the tracker.
    fn rename_issue_file(&self, from: &Utf8Path, to: &Utf8Path) -> Result<()> {
        let from = self.relative(from)?;
        let to = self.relative(to)?;
        self.issues
            .rename(&from, &to)
            .map_err(|e| Error::Store(e.to_string()))
    }

    /// Remove one issue through the handle.
    fn remove_issue_file(&self, path: &Utf8Path) -> Result<()> {
        let rel = self.relative(path)?;
        self.issues
            .remove(&rel)
            .map_err(|e| Error::Store(e.to_string()))
    }

    /// Create a directory inside the tracker.
    fn create_issue_dir(&self, path: &Utf8Path) -> Result<()> {
        let rel = self.relative(path)?;
        self.issues
            .create_dir_all(&rel)
            .map_err(|e| Error::Store(e.to_string()))
    }

    fn relative(&self, path: &Utf8Path) -> Result<String> {
        path.strip_prefix(&self.issues_dir)
            .map(|rel| rel.as_str().to_string())
            .map_err(|_| Error::IssueNotFound(path.to_string()))
    }

    /// Issue stems in one project directory, through the handle.
    ///
    /// A project that does not exist yet holds no issues. A link
    /// planted among them is skipped by type rather than resolved.
    fn issue_stems(&self, project: &str) -> Result<Vec<String>> {
        // A directory the tracker refuses holds no issues, and one
        // project must not take down a tracker-wide command such as
        // `issue list` or `search`. A directory the tracker cannot
        // read is a different thing: a permissions failure reported as
        // an empty project answers zero issues with a success status,
        // and `issue show` then calls an existing issue missing.
        //
        // cap-std reports both as PermissionDenied. The errno is what
        // separates them, and mdstore carries it for this reason.
        let scan = match self.issues.scan(project) {
            Ok(scan) => scan,
            Err(e) if e.refused_by_confinement() => {
                self.warn(format!("warning: skipping {project}: {e}"));
                return Ok(Vec::new());
            }
            Err(e) => return Err(Error::Store(e.to_string())),
        };
        Ok(scan.entries.into_iter().map(|e| e.stem).collect())
    }

    /// Project directory names, through the handle.
    fn project_names(&self) -> Vec<String> {
        self.issues.subdirectories("")
    }

    pub fn tisket_dir(&self) -> Utf8PathBuf {
        self.issues_dir.clone()
    }

    // -- Init --

    pub fn init(root: &Utf8Path) -> Result<()> {
        let config_path = root.join("tisket.yml");
        if config_path.exists() {
            return Err(Error::AlreadyInitialized);
        }
        let content = "tisket_dir: .tisket\n";
        std::fs::write(&config_path, content)?;

        let default_project_dir = root.join(".tisket").join("default");
        std::fs::create_dir_all(&default_project_dir)?;
        std::fs::write(default_project_dir.join("project.yml"), "name: default\n")?;

        Ok(())
    }

    // -- Projects --

    pub fn create_project(&self, name: &str) -> Result<()> {
        // A project name becomes a directory under the tracker, and a
        // served tracker takes it from the network. is_plain_stem is
        // applied to issue ids for exactly this reason.
        if !mdstore::is_plain_stem(name) {
            return Err(Error::ProjectNotFound(name.into()));
        }
        let project_dir = self.tisket_dir().join(name);
        if project_dir.exists() {
            return Err(Error::ProjectAlreadyExists(name.into()));
        }
        // The name is caller text. is_plain_stem already refuses a
        // name that spells a path, and the handle refuses one that
        // gets past it.
        self.issues
            .create_dir_all(name)
            .map_err(|e| Error::Store(e.to_string()))?;
        let content = format!("name: {name}\n");
        self.issues
            .write(&format!("{name}/project.yml"), &content)
            .map_err(|e| Error::Store(e.to_string()))?;
        Ok(())
    }

    pub fn list_projects(&self) -> Result<Vec<String>> {
        // The handle lists the directory, so a link pointing at
        // another tracker is skipped by type rather than walked. Dot
        // names are already omitted, which is what keeps .closed out.
        let mut projects: Vec<String> = self
            .project_names()
            .into_iter()
            .filter(|name| self.issues.is_document(&format!("{name}/project.yml")))
            .collect();
        projects.sort();
        Ok(projects)
    }

    pub fn load_project(&self, name: &str) -> Result<ProjectConfig> {
        if !mdstore::is_plain_stem(name) {
            return Err(Error::ProjectNotFound(name.into()));
        }
        // Through the handle, and in the same order list_projects
        // asks: is the directory one the tracker holds, and does it
        // carry a project.yml. Path::exists follows a link, so it
        // cannot answer the first question. Both must be asked. The
        // handle follows a relative link that stays beneath the root,
        // while the listing skips that link by dirent type, so a
        // project named through one would otherwise read and write
        // another project's issues.
        if !self.project_names().iter().any(|p| p == name) {
            return Err(Error::ProjectNotFound(name.into()));
        }
        let rel = format!("{name}/project.yml");
        if !self.issues.is_document(&rel) {
            return Err(Error::ProjectNotFound(name.into()));
        }
        // is_document already answered whether the project is there,
        // so a read failure past this point is a fault and never a
        // missing project. Mapping one onto ProjectNotFound would make
        // an unreadable or non-UTF-8 project.yml report as absent
        // while list_projects still shows it.
        let content = self
            .issues
            .read(&rel)
            .map_err(|e| Error::Store(e.to_string()))?;
        let config: ProjectConfig = yaml_serde::from_str(&content)?;
        Ok(config)
    }

    // -- ID resolution --

    /// Resolve an ID that the user gave to the full filename stem.
    /// The input can be a full ID such as "ab12-fix-the-widget", a short
    /// prefix such as "ab12", a slug such as "fix-the-widget", or a legacy
    /// ID with no prefix.
    pub fn resolve_id(&self, input: &str) -> Result<String> {
        // An ID names one file inside a project directory. It is never a
        // path. Without this check, an input such as "../../secrets"
        // joins onto the project directory and reaches a file outside
        // the tracker, which every caller of this function then reads or
        // writes. The served tracker takes this input from the network.
        if !is_plain_stem(input) {
            return Err(Error::IssueNotFound(input.to_string()));
        }

        // Try an exact match first. This covers a full ID and a legacy ID.
        let projects = self.list_projects()?;
        for proj in &projects {
            let project_dir = self.tisket_dir().join(proj);
            if project_dir.join(format!("{input}.md")).exists() {
                return Ok(input.to_string());
            }
            let closed_dir = project_dir.join(".closed");
            if closed_dir.join(format!("{input}.md")).exists() {
                return Ok(input.to_string());
            }
        }

        // If the input looks like a 4-character prefix, scan for files with
        // that prefix.
        if input.len() == 4
            && input
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        {
            let prefix_dash = format!("{input}-");
            let mut matches = Vec::new();
            for proj in &projects {
                self.scan_prefix_matches(proj, &prefix_dash, &mut matches)?;
                self.scan_prefix_matches(&format!("{proj}/.closed"), &prefix_dash, &mut matches)?;
            }
            match matches.len() {
                0 => {}
                1 => return Ok(matches.into_iter().next().unwrap()),
                _ => {
                    return Err(Error::AmbiguousPrefix(input.into()));
                }
            }
        }

        // Match the input against the slug part of each prefixed filename.
        let mut slug_matches = Vec::new();
        for proj in &projects {
            self.scan_slug_matches(proj, input, &mut slug_matches)?;
            self.scan_slug_matches(&format!("{proj}/.closed"), input, &mut slug_matches)?;
        }
        if slug_matches.len() == 1 {
            return Ok(slug_matches.into_iter().next().unwrap());
        }

        Err(Error::IssueNotFound(input.into()))
    }

    /// Issue stems in one directory whose id begins with this prefix.
    ///
    /// The handle lists the directory, so a link planted among the
    /// issues is skipped by type rather than resolved.
    fn scan_prefix_matches(
        &self,
        rel: &str,
        prefix_dash: &str,
        out: &mut Vec<String>,
    ) -> Result<()> {
        for stem in self.issue_stems(rel)? {
            if stem.starts_with(prefix_dash) && !out.contains(&stem) {
                out.push(stem);
            }
        }
        Ok(())
    }

    /// Issue stems whose slug matches, whatever their prefix.
    fn scan_slug_matches(&self, rel: &str, slug: &str, out: &mut Vec<String>) -> Result<()> {
        for stem in self.issue_stems(rel)? {
            if let Some((_, file_slug)) = extract_prefix(&stem)
                && file_slug == slug
                && !out.contains(&stem)
            {
                out.push(stem);
            }
        }
        Ok(())
    }

    /// Collect every short-ID prefix that exists in any project.
    fn collect_existing_prefixes(&self) -> Result<Vec<String>> {
        let projects = self.list_projects()?;
        let mut prefixes = Vec::new();
        for proj in &projects {
            self.collect_prefixes_from_dir(proj, &mut prefixes)?;
            self.collect_prefixes_from_dir(&format!("{proj}/.closed"), &mut prefixes)?;
        }
        Ok(prefixes)
    }

    fn collect_prefixes_from_dir(&self, rel: &str, out: &mut Vec<String>) -> Result<()> {
        for stem in self.issue_stems(rel)? {
            if let Some((prefix, _)) = extract_prefix(&stem)
                && !out.iter().any(|p| p == prefix)
            {
                out.push(prefix.to_string());
            }
        }
        Ok(())
    }

    /// Return true if the slug already exists in any project. Ignore prefixes.
    fn slug_exists(&self, slug: &str) -> Result<bool> {
        let projects = self.list_projects()?;
        for proj in &projects {
            if self.slug_exists_in_dir(proj, slug)? {
                return Ok(true);
            }
            if self.slug_exists_in_dir(&format!("{proj}/.closed"), slug)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn slug_exists_in_dir(&self, rel: &str, slug: &str) -> Result<bool> {
        for stem in self.issue_stems(rel)? {
            if let Some((_, file_slug)) = extract_prefix(&stem) {
                if file_slug == slug {
                    return Ok(true);
                }
            } else if stem == slug {
                // A legacy file with no prefix.
                return Ok(true);
            }
        }
        Ok(false)
    }

    // -- Issues --

    pub fn create_issue(
        &self,
        title: &str,
        project: &str,
        opts: CreateIssueOptions,
    ) -> Result<String> {
        let _lock = self.lock()?;
        // Verify that the project exists.
        let _project_config = self.load_project(project)?;

        let slug = slugify(title);

        // Reject a duplicate slug. Prefixes do not make a slug unique.
        if self.slug_exists(&slug)? {
            return Err(Error::IssueAlreadyExists(slug));
        }

        // Generate a unique prefix.
        let existing_prefixes = self.collect_existing_prefixes()?;
        let prefix = generate_prefix(&existing_prefixes);
        let id = format!("{prefix}-{slug}");

        let project_dir = self.tisket_dir().join(project);
        let issue_path = project_dir.join(format!("{id}.md"));

        let mut fm = issue::new_frontmatter(title, opts.status.unwrap_or(Status::Todo));
        fm.priority = opts.priority;
        fm.assignee = opts.assignee;
        fm.due_date = opts.due_date;
        if let Some(l) = opts.labels {
            fm.labels = l.split(',').map(|s| s.trim().to_string()).collect();
        }
        if let Some(d) = opts.depends_on {
            fm.depends_on = d.split(',').map(|s| s.trim().to_string()).collect();
        }
        if let Some(c) = opts.children {
            fm.children = c.split(',').map(|s| s.trim().to_string()).collect();
        }

        let body = opts.body.as_deref().unwrap_or("");
        let content = Self::serialize(&issue_path, &fm, body, "")?;
        self.write_issue_file(&issue_path, &content)?;

        Ok(id)
    }

    pub fn list_issues(
        &self,
        project: Option<&str>,
        status_filter: Option<&str>,
        label_filter: Option<&str>,
        assignee_filter: Option<&str>,
        closed: bool,
        selectors: &[Selector],
    ) -> Result<Vec<Issue>> {
        let projects = match project {
            Some(p) => {
                // Verify that the project exists.
                let _ = self.load_project(p)?;
                vec![p.to_string()]
            }
            None => self.list_projects()?,
        };

        // A status names a set of issues, not a directory, and a
        // terminal status lives under .closed. One rule serves the
        // flag and the served argument: the --closed flag picks the
        // closed directory, a status filter reads both directories,
        // and neither reads .closed by accident.
        let wanted = match status_filter {
            Some(text) => Some(text.parse::<Status>().map_err(|_| {
                Error::Store(format!(
                    "'{text}' is not a status; use discovery, todo, in_progress, blocked, paused, done, or cancelled"
                ))
            })?),
            None => None,
        };

        let mut issues = Vec::new();
        for proj in &projects {
            let closed_rel = format!("{proj}/.closed");
            if closed {
                self.collect_issues_from_dir(&closed_rel, proj, true, &mut issues)?;
            } else {
                self.collect_issues_from_dir(proj, proj, false, &mut issues)?;
                if wanted.is_some() {
                    self.collect_issues_from_dir(&closed_rel, proj, true, &mut issues)?;
                }
            }
        }

        if let Some(s) = wanted {
            issues.retain(|i| i.frontmatter.status == s);
        }

        if let Some(label) = label_filter {
            issues.retain(|i| i.frontmatter.labels.iter().any(|l| l == label));
        }

        if let Some(assignee) = assignee_filter {
            issues.retain(|i| i.frontmatter.assignee.as_deref() == Some(assignee));
        }

        if !selectors.is_empty() {
            issues.retain(|i| selector::matches_all(selectors, i));
        }

        // Add the git divergence flag to each issue.
        if let Some(git) = &self.git {
            for iss in &mut issues {
                let rel_path = self.issue_path_for(&iss.id, &iss.project, iss.closed);
                if let Ok(statuses) = git.branch_statuses(&rel_path) {
                    let diverges = statuses.iter().any(|bs| {
                        !git::diff_fields(&iss.frontmatter, &iss.body, &iss.scratch, bs).is_empty()
                    });
                    iss.diverges = diverges;
                }
            }
        }

        issues.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(issues)
    }

    fn collect_issues_from_dir(
        &self,
        rel: &str,
        project: &str,
        closed: bool,
        out: &mut Vec<Issue>,
    ) -> Result<()> {
        let dir = self.tisket_dir().join(rel);
        for stem in self.issue_stems(rel)? {
            {
                let path = dir.join(format!("{stem}.md"));
                let id = stem;
                // One unreadable or unparseable issue must not take
                // down a tracker-wide command. Skip it by name, the
                // way the workspace loader does.
                let Ok(content) = self.read_issue_file(&path) else {
                    self.warn(format!("warning: skipping {id}: unreadable"));
                    continue;
                };
                let (fm, body, scratch) = match issue::parse_issue(&content) {
                    Ok(parsed) => parsed,
                    Err(e) => {
                        self.warn(format!("warning: skipping {id}: {e}"));
                        continue;
                    }
                };
                out.push(Issue {
                    id,
                    project: project.into(),
                    frontmatter: fm,
                    body,
                    scratch,
                    closed,
                    diverges: false,
                    branch_statuses: vec![],
                });
            }
        }
        Ok(())
    }

    pub fn issue_path(&self, id: &str) -> Result<Utf8PathBuf> {
        let resolved = self.resolve_id(id)?;
        let projects = self.list_projects()?;
        for proj in &projects {
            let project_dir = self.tisket_dir().join(proj);

            let active_path = project_dir.join(format!("{resolved}.md"));
            if active_path.exists() {
                return Ok(active_path
                    .strip_prefix(&self.root)
                    .unwrap_or(&active_path)
                    .to_owned());
            }

            let closed_path = project_dir.join(".closed").join(format!("{resolved}.md"));
            if closed_path.exists() {
                return Ok(closed_path
                    .strip_prefix(&self.root)
                    .unwrap_or(&closed_path)
                    .to_owned());
            }
        }
        Err(Error::IssueNotFound(id.into()))
    }

    fn issue_path_for(&self, id: &str, project: &str, closed: bool) -> Utf8PathBuf {
        let tisket_dir = Utf8PathBuf::from(&self.config.tisket_dir);
        if closed {
            tisket_dir
                .join(project)
                .join(".closed")
                .join(format!("{id}.md"))
        } else {
            tisket_dir.join(project).join(format!("{id}.md"))
        }
    }

    pub fn find_issue(&self, id: &str) -> Result<Issue> {
        let resolved = self.resolve_id(id)?;
        let projects = self.list_projects()?;
        for proj in &projects {
            let project_dir = self.tisket_dir().join(proj);

            // Look for an open issue.
            let active_path = project_dir.join(format!("{resolved}.md"));
            if active_path.exists() {
                let content = self.read_issue_file(&active_path)?;
                let (fm, body, scratch) = issue::parse_issue(&content)?;
                let mut iss = Issue {
                    id: resolved.clone(),
                    project: proj.clone(),
                    frontmatter: fm,
                    body,
                    scratch,
                    closed: false,
                    diverges: false,
                    branch_statuses: vec![],
                };
                self.enrich_git_info(&mut iss);
                return Ok(iss);
            }

            // Look for a closed issue.
            let closed_path = project_dir.join(".closed").join(format!("{resolved}.md"));
            if closed_path.exists() {
                let content = self.read_issue_file(&closed_path)?;
                let (fm, body, scratch) = issue::parse_issue(&content)?;
                let mut iss = Issue {
                    id: resolved.clone(),
                    project: proj.clone(),
                    frontmatter: fm,
                    body,
                    scratch,
                    closed: true,
                    diverges: false,
                    branch_statuses: vec![],
                };
                self.enrich_git_info(&mut iss);
                return Ok(iss);
            }
        }
        Err(Error::IssueNotFound(id.into()))
    }

    fn enrich_git_info(&self, iss: &mut Issue) {
        if let Some(git) = &self.git {
            let rel_path = self.issue_path_for(&iss.id, &iss.project, iss.closed);
            if let Ok(statuses) = git.branch_statuses(&rel_path) {
                let diverges = statuses.iter().any(|bs| {
                    !git::diff_fields(&iss.frontmatter, &iss.body, &iss.scratch, bs).is_empty()
                });
                iss.diverges = diverges;
                iss.branch_statuses = statuses;
            }
        }
    }

    pub fn edit_issue(&self, id: &str, opts: EditIssueOptions<'_>) -> Result<()> {
        let _lock = self.lock()?;
        let iss = self.find_issue(id)?;
        if iss.closed {
            return Err(Error::IssueClosed(id.into()));
        }

        let project_dir = self.tisket_dir().join(&iss.project);
        let issue_path = project_dir.join(format!("{}.md", iss.id));
        let content = self.read_issue_file(&issue_path)?;
        let (mut fm, mut body, scratch) = issue::parse_issue(&content)?;

        if let Some(new_status) = opts.status {
            fm.status = new_status.parse::<Status>()?;
        }

        if let Some(new_assignee) = opts.assignee {
            fm.assignee = Some(new_assignee.to_string());
        }

        if let Some(new_due) = opts.due_date {
            fm.due_date = Some(new_due.to_string());
        }

        if let Some(new_title) = opts.title {
            fm.title = new_title.to_string();
        }

        if let Some(p) = opts.priority {
            fm.priority = Some(p.to_string());
        }

        // Body text that holds a scratch header would give the file a
        // second scratch section, or replace the stored notes with a
        // stale copy. The scratch commands own that section.
        for text in [opts.body, opts.append].into_iter().flatten() {
            if issue::scratch_header(text).is_some() {
                return Err(Error::BodyHoldsScratch);
            }
        }

        let was_open = issue::leaves_block_open(&body);
        if let Some(new_body) = opts.body {
            body = new_body.to_string();
        }

        if let Some(append_text) = opts.append {
            if body.is_empty() {
                body = append_text.to_string();
            } else {
                body.push_str("\n\n");
                body.push_str(append_text);
            }
        }

        // The writer of this text is present and can close the block. A
        // body that was open before this edit does not stop the edit.
        if !scratch.is_empty() && !was_open && issue::leaves_block_open(&body) {
            return Err(Error::ScratchUnreadable {
                path: issue_path.to_string(),
                reason: "the new body text leaves a code block or an HTML comment open before the stored scratch notes. Close the block or comment in the body text, then run again.",
            });
        }

        if let Some(l) = opts.labels {
            fm.labels = l.split(',').map(|s| s.trim().to_string()).collect();
        }

        if let Some(label) = opts.add_label
            && !fm.labels.iter().any(|l| l == label)
        {
            fm.labels.push(label.to_string());
        }

        if let Some(label) = opts.remove_label {
            fm.labels.retain(|l| l != label);
        }

        if let Some(d) = opts.depends_on {
            fm.depends_on = d.split(',').map(|s| s.trim().to_string()).collect();
        }
        if let Some(c) = opts.children {
            fm.children = c.split(',').map(|s| s.trim().to_string()).collect();
        }

        for (key, value) in opts.tags {
            fm.tags.insert(key.clone(), tag_value(value));
        }

        for key in opts.untags {
            fm.tags.remove(key);
        }

        issue::update_timestamp(&mut fm);
        let new_content = Self::serialize(&issue_path, &fm, &body, &scratch)?;
        self.write_issue_file(&issue_path, &new_content)?;
        Ok(())
    }

    // -- Scratch notes --

    pub fn scratch_read(&self, id: &str) -> Result<String> {
        let iss = self.find_issue(id)?;
        Ok(iss.scratch)
    }

    pub fn scratch_append(&self, id: &str, text: &str) -> Result<()> {
        let _lock = self.lock()?;
        let iss = self.find_issue(id)?;
        let project_dir = self.tisket_dir().join(&iss.project);
        let issue_path = if iss.closed {
            project_dir.join(".closed").join(format!("{}.md", iss.id))
        } else {
            project_dir.join(format!("{}.md", iss.id))
        };
        let content = self.read_issue_file(&issue_path)?;
        let (fm, body, scratch) = issue::parse_issue(&content)?;
        let new_scratch = if scratch.is_empty() {
            text.to_string()
        } else {
            format!("{scratch}\n{text}")
        };
        let new_content = Self::serialize(&issue_path, &fm, &body, &new_scratch)?;
        self.write_issue_file(&issue_path, &new_content)?;
        Ok(())
    }

    pub fn scratch_write(&self, id: &str, text: &str) -> Result<()> {
        let _lock = self.lock()?;
        let iss = self.find_issue(id)?;
        let project_dir = self.tisket_dir().join(&iss.project);
        let issue_path = if iss.closed {
            project_dir.join(".closed").join(format!("{}.md", iss.id))
        } else {
            project_dir.join(format!("{}.md", iss.id))
        };
        let content = self.read_issue_file(&issue_path)?;
        let (fm, body, _) = issue::parse_issue(&content)?;
        let new_content = Self::serialize(&issue_path, &fm, &body, text)?;
        self.write_issue_file(&issue_path, &new_content)?;
        Ok(())
    }

    pub fn scratch_clear(&self, id: &str) -> Result<()> {
        self.scratch_write(id, "")
    }

    pub fn move_issue(&self, id: &str, target_project: &str) -> Result<()> {
        let _lock = self.lock()?;
        let iss = self.find_issue(id)?;

        // Verify that the target project exists.
        let _ = self.load_project(target_project)?;

        if iss.project == target_project {
            return Ok(());
        }

        let source_dir = self.tisket_dir().join(&iss.project);
        let target_dir = self.tisket_dir().join(target_project);

        // The rename replaces whatever has the target name, so an issue
        // of the same ID in the target project, open or closed, would be
        // lost.
        let file_name = format!("{}.md", iss.id);
        if target_dir.join(&file_name).exists()
            || target_dir.join(".closed").join(&file_name).exists()
        {
            return Err(Error::IssueExistsInProject(
                iss.id.clone(),
                target_project.to_string(),
            ));
        }

        let (source_path, target_path) = if iss.closed {
            let closed_source = source_dir.join(".closed").join(format!("{}.md", iss.id));
            let closed_target_dir = target_dir.join(".closed");
            self.create_issue_dir(&closed_target_dir)?;
            (
                closed_source,
                closed_target_dir.join(format!("{}.md", iss.id)),
            )
        } else {
            (
                source_dir.join(format!("{}.md", iss.id)),
                target_dir.join(format!("{}.md", iss.id)),
            )
        };

        // One confined rename. Both ends go through the handle, so
        // neither can leave the tracker, and the move stays atomic. A
        // read, write and remove leaves a copy at both names when the
        // remove fails.
        self.rename_issue_file(&source_path, &target_path)
    }

    /// Add a `## Scratch Notes` section to the issue file. Do nothing if the
    /// file already has one.
    pub fn ensure_scratch_notes(&self, id: &str) -> Result<()> {
        let _lock = self.lock()?;
        let iss = self.find_issue(id)?;
        if iss.closed {
            return Ok(());
        }
        if !iss.scratch.is_empty() {
            return Ok(());
        }
        let project_dir = self.tisket_dir().join(&iss.project);
        let issue_path = project_dir.join(format!("{}.md", iss.id));
        let mut content = self.read_issue_file(&issue_path)?;
        if !content.contains("\n## Scratch Notes") {
            if !content.ends_with('\n') {
                content.push('\n');
            }
            content.push_str("\n## Scratch Notes\n");
        }
        self.write_issue_file(&issue_path, &content)?;
        Ok(())
    }

    pub fn close_issue(&self, id: &str, status: Option<&str>) -> Result<()> {
        let _lock = self.lock()?;
        let iss = self.find_issue(id)?;
        if iss.closed {
            return Err(Error::IssueAlreadyClosed(id.into()));
        }

        let terminal_status = match status {
            Some(s) => s.parse::<Status>()?,
            None => Status::Done,
        };
        let project_dir = self.tisket_dir().join(&iss.project);
        let issue_path = project_dir.join(format!("{}.md", iss.id));
        let closed_dir = project_dir.join(".closed");
        let closed_path = closed_dir.join(format!("{}.md", iss.id));
        if closed_path.exists() {
            return Err(Error::ClosedCopyExists(iss.id.clone()));
        }

        let content = self.read_issue_file(&issue_path)?;
        let (mut fm, body, scratch) = issue::parse_issue(&content)?;
        fm.status = terminal_status;
        issue::update_timestamp(&mut fm);

        let new_content = Self::serialize(&issue_path, &fm, &body, &scratch)?;
        self.create_issue_dir(&closed_dir)?;
        self.write_issue_file(&closed_path, &new_content)?;
        self.remove_issue_file(&issue_path)?;

        Ok(())
    }

    pub fn reopen_issue(&self, id: &str, status: Option<&str>) -> Result<()> {
        let _lock = self.lock()?;
        let iss = self.find_issue(id)?;
        if !iss.closed {
            return Err(Error::IssueNotClosed(id.into()));
        }

        let reopen_status = match status {
            Some(s) => s.parse::<Status>()?,
            None => Status::Todo,
        };
        let project_dir = self.tisket_dir().join(&iss.project);
        let closed_path = project_dir.join(".closed").join(format!("{}.md", iss.id));
        let active_path = project_dir.join(format!("{}.md", iss.id));

        let content = self.read_issue_file(&closed_path)?;
        let (mut fm, body, scratch) = issue::parse_issue(&content)?;
        fm.status = reopen_status;
        issue::update_timestamp(&mut fm);

        let new_content = Self::serialize(&closed_path, &fm, &body, &scratch)?;
        self.write_issue_file(&active_path, &new_content)?;
        self.remove_issue_file(&closed_path)?;

        // Remove the .closed/ directory if it is now empty. Every
        // entry counts, a dotfile included, so a directory that still
        // holds something is never removed.
        let closed_rel = format!("{}/.closed", iss.project);
        if self.issues.dir_is_empty(&closed_rel) {
            self.issues
                .remove_dir(&closed_rel)
                .map_err(|e| Error::Store(e.to_string()))?;
        }

        Ok(())
    }

    /// Give a closed issue another terminal status, in one write. The
    /// issue stays under `.closed`.
    pub fn set_closed_status(&self, id: &str, status: Status) -> Result<()> {
        let _lock = self.lock()?;
        if !status.is_terminal() {
            return Err(Error::InvalidStatus {
                status: status.to_string(),
            });
        }
        let iss = self.find_issue(id)?;
        if !iss.closed {
            return Err(Error::IssueNotClosed(id.into()));
        }
        let path = self
            .tisket_dir()
            .join(&iss.project)
            .join(".closed")
            .join(format!("{}.md", iss.id));
        let content = self.read_issue_file(&path)?;
        let (mut fm, body, scratch) = issue::parse_issue(&content)?;
        fm.status = status;
        issue::update_timestamp(&mut fm);
        self.write_issue_file(&path, &Self::serialize(&path, &fm, &body, &scratch)?)
    }

    // -- Search --

    pub fn search(&self, pattern: &str, project: Option<&str>) -> Result<Vec<SearchResult>> {
        let matcher = RegexMatcher::new_line_matcher(pattern)
            .map_err(|e| Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, e)))?;

        let projects = match project {
            Some(p) => {
                let _ = self.load_project(p)?;
                vec![p.to_string()]
            }
            None => self.list_projects()?,
        };

        let mut results = Vec::new();

        for proj in &projects {
            // Search the open issues.
            self.search_issues_in_dir(proj, proj, false, &matcher, &mut results)?;

            // Search the closed issues.
            self.search_issues_in_dir(
                &format!("{proj}/.closed"),
                proj,
                true,
                &matcher,
                &mut results,
            )?;
        }

        results.sort_by(|a, b| a.issue.id.cmp(&b.issue.id));
        Ok(results)
    }

    fn search_issues_in_dir(
        &self,
        rel: &str,
        project: &str,
        closed: bool,
        matcher: &RegexMatcher,
        out: &mut Vec<SearchResult>,
    ) -> Result<()> {
        let dir = self.tisket_dir().join(rel);
        for stem in self.issue_stems(rel)? {
            let path = dir.join(format!("{stem}.md"));
            let content = self.read_issue_file(&path)?;
            let (fm, body, scratch) = issue::parse_issue(&content)?;

            // Match against the parsed field values, not the raw YAML
            // lines. A raw-line scan couples the search to the byte
            // form of the frontmatter: a block-style list puts each
            // label on its own `- item` line, which carries no field
            // name, so a line scan drops the match. A body line that
            // happens to start with `status:` would also classify as a
            // frontmatter match.
            let hit = |s: &str| matcher.find(s.as_bytes()).unwrap_or(None).is_some();
            let mut matched_fields: Vec<String> = Vec::new();
            let check = |field: &str, matched: bool, fields: &mut Vec<String>| {
                if matched && !fields.iter().any(|f| f == field) {
                    fields.push(field.to_string());
                }
            };
            check("title", hit(&fm.title), &mut matched_fields);
            check("status", hit(&fm.status.to_string()), &mut matched_fields);
            check(
                "priority",
                fm.priority.as_deref().is_some_and(hit),
                &mut matched_fields,
            );
            check(
                "assignee",
                fm.assignee.as_deref().is_some_and(hit),
                &mut matched_fields,
            );
            check(
                "due_date",
                fm.due_date.as_deref().is_some_and(hit),
                &mut matched_fields,
            );
            check(
                "labels",
                fm.labels.iter().any(|l| hit(l)),
                &mut matched_fields,
            );
            check(
                "depends_on",
                fm.depends_on.iter().any(|d| hit(d)),
                &mut matched_fields,
            );

            if !matched_fields.is_empty() {
                let id = path.file_stem().unwrap_or("").to_string();
                out.push(SearchResult {
                    issue: Issue {
                        id,
                        project: project.into(),
                        frontmatter: fm,
                        body,
                        scratch,
                        closed,
                        diverges: false,
                        branch_statuses: vec![],
                    },
                    matched_fields,
                });
            }
        }

        Ok(())
    }
}

/// The YAML value that stores a tag's text.
///
/// A tag can hold an identifier, so a number is stored only when it
/// prints as the same text. Text with an exponent stays a string,
/// because YAML and JSON print an exponent differently.
fn tag_value(text: &str) -> yaml_serde::Value {
    let number = if let Ok(n) = text.parse::<i64>() {
        Some(yaml_serde::Number::from(n))
    } else {
        text.parse::<f64>().ok().map(yaml_serde::Number::from)
    };
    match number {
        Some(n) if n.to_string() == text && !text.contains('e') => yaml_serde::Value::Number(n),
        _ => yaml_serde::Value::String(text.to_string()),
    }
}

#[cfg(test)]
mod search_tests {
    use super::*;

    #[test]
    fn an_id_that_is_a_path_is_refused() {
        // An ID is joined onto a project directory. A served tracker
        // takes this text from the network, so a path here reads and
        // writes files outside the tracker.
        for bad in [
            "../../secrets",
            "../sibling",
            "/etc/passwd",
            "a/b",
            "..",
            ".",
            ".hidden",
            "",
        ] {
            assert!(!is_plain_stem(bad), "{bad} must be refused");
        }
    }

    #[test]
    fn an_ordinary_id_is_accepted() {
        for good in [
            "ab12-fix-the-widget",
            "ab12",
            "fix-the-widget",
            "legacy_id",
            "zz99-old-note",
        ] {
            assert!(is_plain_stem(good), "{good} must be accepted");
        }
    }

    /// The match classification must come from the parsed fields, not
    /// from the raw YAML lines. A block-style label list puts each
    /// label on its own `- item` line; a raw-line scan drops that
    /// match because the line carries no field name.
    #[test]
    fn search_matches_block_style_labels() {
        let dir = std::env::temp_dir().join(format!("tisket-search-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let root = Utf8PathBuf::try_from(dir.clone()).unwrap();
        Repo::init(&root).unwrap();
        let repo = Repo::open(&root).unwrap();
        repo.create_project("core").unwrap();
        std::fs::write(
            dir.join(".tisket/core/ab12-add-search.md"),
            "---\ntitle: Add search functionality\nstatus: todo\npriority: null\nassignee: null\ndue_date: null\nlabels:\n- feature\n- search\n- ui\ndepends_on: []\ncreated: '2026-01-01T00:00:00Z'\nupdated: '2026-01-01T00:00:00Z'\n---\nbody\n",
        )
        .unwrap();
        let results = repo.search("search", None).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(
            results[0].matched_fields,
            vec!["title".to_string(), "labels".to_string()],
            "the term matches the title and a block-style label"
        );
    }

    /// The predicate above refuses a path-shaped id. This asserts that
    /// the handle refuses one anyway, so a caller that reaches the
    /// filesystem without the predicate still cannot leave.
    #[test]
    fn an_issue_path_cannot_leave_the_tracker() {
        let base = std::env::temp_dir().join(format!("tisket-escape-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("tracker/.tisket/default")).unwrap();
        std::fs::write(base.join("tracker/tisket.yml"), "tisket_dir: .tisket\n").unwrap();
        std::fs::write(
            base.join("tracker/.tisket/default/project.yml"),
            "name: default\n",
        )
        .unwrap();
        std::fs::write(base.join("secret.md"), "SECRET").unwrap();

        let root = Utf8PathBuf::try_from(base.join("tracker")).unwrap();
        let repo = Repo::open(&root).unwrap();
        let outside = repo.tisket_dir().join("../../secret.md");

        assert!(repo.read_issue_file(&outside).is_err(), "a climbing read");
        assert!(
            repo.write_issue_file(&outside, "overwritten").is_err(),
            "a climbing write"
        );
        assert!(
            repo.remove_issue_file(&outside).is_err(),
            "a climbing delete"
        );
        // The source must exist, or the call fails on ENOENT and the
        // assertion proves nothing. An ambient rename here would move
        // the issue out of the tracker and this test would still pass.
        let inside = repo.tisket_dir().join("default/x.md");
        std::fs::write(inside.as_std_path(), "INSIDE").unwrap();
        assert!(
            repo.rename_issue_file(&inside, &outside).is_err(),
            "a climbing move carried an issue out"
        );
        assert!(
            inside.exists(),
            "the issue left the tracker; the source name is gone"
        );
        // And the same move inwards.
        assert!(
            repo.rename_issue_file(&outside, &inside).is_err(),
            "a climbing move brought a file in"
        );
        assert_eq!(
            std::fs::read_to_string(base.join("secret.md")).unwrap(),
            "SECRET",
            "the file outside the tracker changed"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    /// load_project and list_projects must answer the same question.
    ///
    /// Path::exists follows a link, so it lets one layer call a linked
    /// project directory present while the other refuses it. The user
    /// then gets a store error naming a temporary staging file.
    #[test]
    fn a_linked_project_is_missing_to_both_layers() {
        let base = tracker("linkedproj");
        std::fs::create_dir_all(base.join("elsewhere")).unwrap();
        std::fs::write(base.join("elsewhere/project.yml"), "name: elsewhere\n").unwrap();
        std::os::unix::fs::symlink(base.join("elsewhere"), base.join("tracker/.tisket/linked"))
            .unwrap();

        let root = Utf8PathBuf::try_from(base.join("tracker")).unwrap();
        let repo = Repo::open(&root).unwrap();

        assert!(!repo.list_projects().unwrap().iter().any(|p| p == "linked"));
        match repo.load_project("linked") {
            Err(Error::ProjectNotFound(_)) => {}
            other => panic!("the two layers disagree: {other:?}"),
        }

        // A relative link that stays inside the store. The handle
        // follows this one, because it never leaves the root, while
        // the listing skips it by dirent type. Asking the two layers
        // different questions let a project named 'mirror' read and
        // write default's issues.
        std::os::unix::fs::symlink("default", base.join("tracker/.tisket/mirror")).unwrap();
        assert!(!repo.list_projects().unwrap().iter().any(|p| p == "mirror"));
        match repo.load_project("mirror") {
            Err(Error::ProjectNotFound(_)) => {}
            other => panic!("an in-store link is a project to one layer: {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// One refused directory must not take down the tracker.
    ///
    /// A single `.closed` linked outside must not abort `issue list`
    /// or `search` for every other project. issue_stems must absorb
    /// the scan error, the way the read layer absorbs one bad file.
    #[test]
    fn one_refused_directory_does_not_abort_the_tracker() {
        let base = tracker("badclosed");
        // The directory beyond the link holds a real issue. Left
        // empty, an implementation that follows the link returns the
        // same empty list, and the assertion proves nothing.
        std::fs::create_dir_all(base.join("elsewhere")).unwrap();
        std::fs::write(
            base.join("elsewhere/zzzz-outside.md"),
            "---\ntitle: Outside\nstatus: done\n---\n\nbody\n",
        )
        .unwrap();
        std::os::unix::fs::symlink(
            base.join("elsewhere"),
            base.join("tracker/.tisket/default/.closed"),
        )
        .unwrap();

        let root = Utf8PathBuf::try_from(base.join("tracker")).unwrap();
        let repo = Repo::open(&root).unwrap();

        // The scan itself, before the read layer hides the
        // difference. An ambient scan lists the outside stem and the
        // read then refuses it, so both answers are empty at the
        // list_issues level. Here they differ.
        let stems = repo.issue_stems("default/.closed").unwrap();
        assert!(
            stems.is_empty(),
            "the scan walked through the link and listed {stems:?}"
        );

        // --closed is what reaches .closed. A plain list never scans
        // it, so an assertion on a plain list covers nothing here.
        let closed = repo.list_issues(None, None, None, None, true, &[]).unwrap();
        assert!(
            closed.iter().all(|i| i.id != "zzzz-outside"),
            "an issue from outside the tracker was listed"
        );
        assert!(closed.is_empty(), "a refused directory yielded issues");

        // A status filter reaches .closed too, and must survive it.
        let filtered = repo
            .list_issues(None, Some("todo"), None, None, false, &[])
            .unwrap();
        assert_eq!(
            filtered.len(),
            1,
            "the open issue vanished with the bad .closed"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A directory the tracker cannot read is a fault, not an empty
    /// project. A swallowed scan failure answers zero closed issues
    /// with a success status, and `issue show` then calls an existing
    /// issue missing.
    #[test]
    fn an_unreadable_closed_directory_is_an_error_not_an_empty_project() {
        let base = tracker("lockedclosed");
        let closed = base.join("tracker/.tisket/default/.closed");
        std::fs::create_dir_all(&closed).unwrap();
        std::fs::write(
            closed.join("cccc-done.md"),
            "---\ntitle: Done\nstatus: done\n---\n\nbody\n",
        )
        .unwrap();
        let root = Utf8PathBuf::try_from(base.join("tracker")).unwrap();
        let repo = Repo::open(&root).unwrap();
        assert_eq!(
            repo.list_issues(None, None, None, None, true, &[])
                .unwrap()
                .len(),
            1,
            "the closed issue is not there to begin with"
        );

        let mut perms = std::fs::metadata(&closed).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o000);
        std::fs::set_permissions(&closed, perms).unwrap();
        let listed = repo.list_issues(None, None, None, None, true, &[]);
        let mut perms = std::fs::metadata(&closed).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
        std::fs::set_permissions(&closed, perms).unwrap();

        assert!(
            listed.is_err(),
            "a locked .closed listed as an empty project: {listed:?}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A project that exists but cannot be read is not missing.
    ///
    /// A read failure mapped onto ProjectNotFound calls a mode-000
    /// project.yml absent while list_projects still shows it. That is
    /// the split load_project exists to close.
    #[test]
    fn an_unreadable_project_is_not_reported_as_missing() {
        let base = tracker("lockedproj");
        let cfg = base.join("tracker/.tisket/default/project.yml");
        let root = Utf8PathBuf::try_from(base.join("tracker")).unwrap();
        let repo = Repo::open(&root).unwrap();
        assert!(repo.list_projects().unwrap().iter().any(|p| p == "default"));

        let mut perms = std::fs::metadata(&cfg).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o000);
        std::fs::set_permissions(&cfg, perms).unwrap();
        let loaded = repo.load_project("default");
        let mut perms = std::fs::metadata(&cfg).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o644);
        std::fs::set_permissions(&cfg, perms).unwrap();

        // Still listed, so it exists. Whatever load says, it must not
        // say missing.
        assert!(repo.list_projects().unwrap().iter().any(|p| p == "default"));
        match loaded {
            Err(Error::ProjectNotFound(_)) => {
                panic!("an unreadable project was reported as missing")
            }
            Ok(_) => panic!("a mode-000 project.yml was read"),
            Err(_) => {}
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    fn tracker(tag: &str) -> std::path::PathBuf {
        let base = std::env::temp_dir().join(format!("tisket-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("tracker/.tisket/default")).unwrap();
        std::fs::write(base.join("tracker/tisket.yml"), "tisket_dir: .tisket\n").unwrap();
        std::fs::write(
            base.join("tracker/.tisket/default/project.yml"),
            "name: default\n",
        )
        .unwrap();
        std::fs::write(
            base.join("tracker/.tisket/default/aaaa-real.md"),
            "---\ntitle: Real\nstatus: todo\n---\n\nbody\n",
        )
        .unwrap();
        base
    }
}

#[cfg(test)]
mod unwritable_frontmatter_tests {
    use super::*;

    /// `owner: {{ name }}` parses as a mapping whose key is a mapping.
    /// The YAML writer refuses such a key, and the old writer turned
    /// that refusal into an empty file and a zero exit.
    const HAND_EDITED: &str = "---\ntitle: Real\nstatus: todo\nowner: {{ name }}\n---\n\nbody\n\n## Scratch Notes\n\nkeep me\n";

    fn tracker(tag: &str) -> (std::path::PathBuf, Repo) {
        let base =
            std::env::temp_dir().join(format!("tisket-unwritable-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join(".tisket/default")).unwrap();
        std::fs::write(base.join("tisket.yml"), "tisket_dir: .tisket\n").unwrap();
        std::fs::write(base.join(".tisket/default/project.yml"), "name: default\n").unwrap();
        std::fs::write(base.join(".tisket/default/aaaa-real.md"), HAND_EDITED).unwrap();
        let root = Utf8PathBuf::try_from(base.clone()).unwrap();
        let repo = Repo::open(&root).unwrap();
        (base, repo)
    }

    fn file(base: &std::path::Path) -> String {
        std::fs::read_to_string(base.join(".tisket/default/aaaa-real.md")).unwrap()
    }

    #[test]
    fn edit_refuses_and_keeps_the_file() {
        let (base, repo) = tracker("edit");
        let opts = EditIssueOptions {
            add_label: Some("x"),
            ..Default::default()
        };
        assert!(matches!(
            repo.edit_issue("aaaa", opts),
            Err(Error::FrontmatterUnwritable { .. })
        ));
        assert_eq!(file(&base), HAND_EDITED);
    }

    #[test]
    fn scratch_append_refuses_and_keeps_the_file() {
        let (base, repo) = tracker("append");
        assert!(matches!(
            repo.scratch_append("aaaa", "more"),
            Err(Error::FrontmatterUnwritable { .. })
        ));
        assert_eq!(file(&base), HAND_EDITED);
    }

    #[test]
    fn scratch_write_refuses_and_keeps_the_file() {
        let (base, repo) = tracker("write");
        assert!(matches!(
            repo.scratch_write("aaaa", "new"),
            Err(Error::FrontmatterUnwritable { .. })
        ));
        assert_eq!(file(&base), HAND_EDITED);
    }

    #[test]
    fn close_refuses_and_keeps_the_file() {
        let (base, repo) = tracker("close");
        assert!(matches!(
            repo.close_issue("aaaa", None),
            Err(Error::FrontmatterUnwritable { .. })
        ));
        assert_eq!(file(&base), HAND_EDITED);
        assert!(!base.join(".tisket/default/.closed").exists());
    }

    /// The refusal names the file, so the person knows which issue to
    /// fix.
    #[test]
    fn the_refusal_names_the_issue_file() {
        let (_base, repo) = tracker("names");
        let err = repo.scratch_append("aaaa", "more").unwrap_err();
        assert!(err.to_string().contains("aaaa-real.md"), "{err}");
    }

    /// Move the hand-edited issue into `.closed`, as a closed issue.
    fn closed_tracker(tag: &str) -> (std::path::PathBuf, Repo, String) {
        let (base, repo) = tracker(tag);
        let closed = HAND_EDITED.replace("status: todo", "status: done");
        std::fs::remove_file(base.join(".tisket/default/aaaa-real.md")).unwrap();
        std::fs::create_dir_all(base.join(".tisket/default/.closed")).unwrap();
        std::fs::write(base.join(".tisket/default/.closed/aaaa-real.md"), &closed).unwrap();
        (base, repo, closed)
    }

    #[test]
    fn reopen_refuses_and_keeps_the_file() {
        let (base, repo, closed) = closed_tracker("reopen");
        assert!(matches!(
            repo.reopen_issue("aaaa", None),
            Err(Error::FrontmatterUnwritable { .. })
        ));
        assert_eq!(
            std::fs::read_to_string(base.join(".tisket/default/.closed/aaaa-real.md")).unwrap(),
            closed
        );
        assert!(!base.join(".tisket/default/aaaa-real.md").exists());
    }

    #[test]
    fn set_closed_status_refuses_and_keeps_the_file() {
        let (base, repo, closed) = closed_tracker("setclosed");
        assert!(matches!(
            repo.set_closed_status("aaaa", Status::Cancelled),
            Err(Error::FrontmatterUnwritable { .. })
        ));
        assert_eq!(
            std::fs::read_to_string(base.join(".tisket/default/.closed/aaaa-real.md")).unwrap(),
            closed
        );
    }
}

#[cfg(test)]
mod no_overwrite_tests {
    use super::*;

    const OPEN: &str = "---\ntitle: Open copy\nstatus: todo\n---\n\nopen body\n";
    const CLOSED: &str = "---\ntitle: Closed copy\nstatus: done\n---\n\nclosed body\n";

    fn tracker(tag: &str) -> (std::path::PathBuf, Repo) {
        let base =
            std::env::temp_dir().join(format!("tisket-overwrite-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for project in ["default", "other"] {
            std::fs::create_dir_all(base.join(format!(".tisket/{project}"))).unwrap();
            std::fs::write(
                base.join(format!(".tisket/{project}/project.yml")),
                format!("name: {project}\n"),
            )
            .unwrap();
        }
        std::fs::write(base.join("tisket.yml"), "tisket_dir: .tisket\n").unwrap();
        let root = Utf8PathBuf::try_from(base.clone()).unwrap();
        let repo = Repo::open(&root).unwrap();
        (base, repo)
    }

    fn read(base: &std::path::Path, rel: &str) -> String {
        std::fs::read_to_string(base.join(rel)).unwrap()
    }

    #[test]
    fn close_refuses_to_replace_a_closed_copy() {
        let (base, repo) = tracker("close");
        std::fs::create_dir_all(base.join(".tisket/default/.closed")).unwrap();
        std::fs::write(base.join(".tisket/default/aaaa-same.md"), OPEN).unwrap();
        std::fs::write(base.join(".tisket/default/.closed/aaaa-same.md"), CLOSED).unwrap();
        assert!(matches!(
            repo.close_issue("aaaa-same", None),
            Err(Error::ClosedCopyExists(_))
        ));
        assert_eq!(read(&base, ".tisket/default/aaaa-same.md"), OPEN);
        assert_eq!(read(&base, ".tisket/default/.closed/aaaa-same.md"), CLOSED);
    }

    #[test]
    fn move_refuses_to_replace_an_issue_of_the_same_name() {
        let (base, repo) = tracker("move");
        std::fs::write(base.join(".tisket/default/aaaa-same.md"), OPEN).unwrap();
        std::fs::write(base.join(".tisket/other/aaaa-same.md"), CLOSED).unwrap();
        let moved = repo.move_issue("aaaa-same", "other");
        assert!(
            matches!(moved, Err(Error::IssueExistsInProject(_, _))),
            "{moved:?}"
        );
        assert_eq!(read(&base, ".tisket/default/aaaa-same.md"), OPEN);
        assert_eq!(read(&base, ".tisket/other/aaaa-same.md"), CLOSED);
    }

    /// A closed issue moves into the target's `.closed`, so a closed
    /// copy of the same id there would be replaced.
    #[test]
    fn move_refuses_to_replace_a_closed_copy_in_the_target() {
        let (base, repo) = tracker("moveclosed");
        std::fs::create_dir_all(base.join(".tisket/default/.closed")).unwrap();
        std::fs::create_dir_all(base.join(".tisket/other/.closed")).unwrap();
        std::fs::write(base.join(".tisket/default/.closed/aaaa-same.md"), CLOSED).unwrap();
        let theirs = CLOSED.replace("closed", "theirs");
        std::fs::write(base.join(".tisket/other/.closed/aaaa-same.md"), &theirs).unwrap();
        let moved = repo.move_issue("aaaa-same", "other");
        assert!(
            matches!(moved, Err(Error::IssueExistsInProject(_, _))),
            "{moved:?}"
        );
        assert_eq!(read(&base, ".tisket/default/.closed/aaaa-same.md"), CLOSED);
        assert_eq!(read(&base, ".tisket/other/.closed/aaaa-same.md"), theirs);
    }
}

#[cfg(test)]
mod body_scratch_header_tests {
    use super::*;

    const ISSUE: &str =
        "---\ntitle: T\nstatus: todo\n---\n\nOriginal body.\n\n## Scratch Notes\n\nnote one\n";

    fn tracker(tag: &str) -> (std::path::PathBuf, Repo) {
        let base =
            std::env::temp_dir().join(format!("tisket-bodyhdr-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join(".tisket/default")).unwrap();
        std::fs::write(base.join("tisket.yml"), "tisket_dir: .tisket\n").unwrap();
        std::fs::write(base.join(".tisket/default/project.yml"), "name: default\n").unwrap();
        std::fs::write(base.join(".tisket/default/aaaa-t.md"), ISSUE).unwrap();
        let root = Utf8PathBuf::try_from(base.clone()).unwrap();
        (base.clone(), Repo::open(&root).unwrap())
    }

    fn file(base: &std::path::Path) -> String {
        std::fs::read_to_string(base.join(".tisket/default/aaaa-t.md")).unwrap()
    }

    /// Issue bvzk: a body that holds the scratch header used to be
    /// written as is, which gave the file a second scratch section.
    #[test]
    fn edit_body_with_a_scratch_header_is_refused() {
        let (base, repo) = tracker("body");
        let opts = EditIssueOptions {
            body: Some("New body.\n\n## Scratch Notes\n\nnote one\n"),
            ..Default::default()
        };
        let r = repo.edit_issue("aaaa", opts);
        assert!(matches!(r, Err(Error::BodyHoldsScratch)), "{r:?}");
        assert_eq!(file(&base), ISSUE);
    }

    #[test]
    fn edit_append_with_a_scratch_header_is_refused() {
        let (base, repo) = tracker("append");
        let opts = EditIssueOptions {
            append: Some("more\n\n## Scratch Notes\n\nx"),
            ..Default::default()
        };
        let r = repo.edit_issue("aaaa", opts);
        assert!(matches!(r, Err(Error::BodyHoldsScratch)), "{r:?}");
        assert_eq!(file(&base), ISSUE);
    }

    /// A header inside a code fence is an example and passes.
    #[test]
    fn edit_body_with_a_fenced_example_is_kept() {
        let (base, repo) = tracker("fenced");
        let new_body = "Example:\n\n```\n## Scratch Notes\n```";
        let opts = EditIssueOptions {
            body: Some(new_body),
            ..Default::default()
        };
        repo.edit_issue("aaaa", opts).unwrap();
        let iss = repo.find_issue("aaaa").unwrap();
        assert_eq!(iss.body, new_body);
        assert_eq!(iss.scratch, "note one");
        assert_eq!(file(&base).matches("\n## Scratch Notes\n").count(), 2);
    }

    /// A body that leaves a fence open would hide the scratch header
    /// written after it, and the next write would drop the notes.
    #[test]
    fn edit_body_with_an_unclosed_fence_is_refused() {
        let (base, repo) = tracker("unclosed");
        let opts = EditIssueOptions {
            body: Some("Run this:\n\n```sh\nmake test"),
            ..Default::default()
        };
        let r = repo.edit_issue("aaaa", opts);
        assert!(matches!(r, Err(Error::ScratchUnreadable { .. })), "{r:?}");
        assert_eq!(file(&base), ISSUE);
    }

    /// A line that opens and closes backticks is not a fence, so the
    /// scratch section after it stays readable and single.
    #[test]
    fn scratch_after_an_inline_backtick_line_reads_back() {
        let (base, repo) = tracker("inline");
        let opts = EditIssueOptions {
            body: Some("```tisket init``` sets it up."),
            ..Default::default()
        };
        repo.edit_issue("aaaa", opts).unwrap();
        repo.scratch_write("aaaa", "replaced").unwrap();
        assert_eq!(repo.scratch_read("aaaa").unwrap(), "replaced");
        assert_eq!(file(&base).matches("\n## Scratch Notes\n").count(), 1);
    }

    /// `issue create --body` keeps the body whole or refuses it.
    #[test]
    fn create_with_a_scratch_header_in_the_body_is_refused() {
        let (base, repo) = tracker("create");
        let opts = CreateIssueOptions {
            body: Some("body\n\n## Scratch Notes\n\nfrom create".to_string()),
            ..Default::default()
        };
        let r = repo.create_issue("New one", "default", opts);
        assert!(matches!(r, Err(Error::ScratchUnreadable { .. })), "{r:?}");
        let files = std::fs::read_dir(base.join(".tisket/default"))
            .unwrap()
            .count();
        assert_eq!(files, 2, "only project.yml and the first issue");
    }
}

#[cfg(test)]
mod parallel_write_tests {
    use super::*;

    /// Two writers, each with its own tracker handle as two processes
    /// would have, append to one issue at once. Without one lock around
    /// each read-modify-write, a write based on a stale read drops the
    /// other writer's line.
    #[test]
    fn parallel_scratch_appends_lose_no_line() {
        let base = std::env::temp_dir().join(format!("tisket-parallel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join(".tisket/default")).unwrap();
        std::fs::write(base.join("tisket.yml"), "tisket_dir: .tisket\n").unwrap();
        std::fs::write(base.join(".tisket/default/project.yml"), "name: default\n").unwrap();
        std::fs::write(
            base.join(".tisket/default/aaaa-shared.md"),
            "---\ntitle: Shared\nstatus: todo\n---\n\nbody\n",
        )
        .unwrap();
        let root = Utf8PathBuf::try_from(base.clone()).unwrap();

        let writers: Vec<_> = (0..2)
            .map(|w| {
                let root = root.clone();
                std::thread::spawn(move || {
                    let repo = Repo::open(&root).unwrap();
                    for i in 0..40 {
                        repo.scratch_append("aaaa", &format!("w{w}-{i}")).unwrap();
                    }
                })
            })
            .collect();
        for w in writers {
            w.join().unwrap();
        }

        let scratch = Repo::open(&root)
            .unwrap()
            .find_issue("aaaa")
            .unwrap()
            .scratch;
        let lines = scratch.lines().filter(|l| l.starts_with('w')).count();
        assert_eq!(lines, 80, "{scratch}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A tracker with projects `default` and `other`, and issue aaaa in
    /// `default`.
    fn tracker(tag: &str) -> (std::path::PathBuf, Utf8PathBuf) {
        let base = std::env::temp_dir().join(format!("tisket-race-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for project in ["default", "other"] {
            std::fs::create_dir_all(base.join(format!(".tisket/{project}"))).unwrap();
            std::fs::write(
                base.join(format!(".tisket/{project}/project.yml")),
                format!("name: {project}\n"),
            )
            .unwrap();
        }
        std::fs::write(base.join("tisket.yml"), "tisket_dir: .tisket\n").unwrap();
        std::fs::write(
            base.join(".tisket/default/aaaa-shared.md"),
            "---\ntitle: Shared\nstatus: todo\n---\n\nbody\n",
        )
        .unwrap();
        let root = Utf8PathBuf::try_from(base.clone()).unwrap();
        (base, root)
    }

    /// Run `a` and `b` 30 times each, at once, each on its own tracker
    /// handle as two processes would have.
    fn race(
        root: &Utf8Path,
        a: impl Fn(&Repo, usize) + Send + 'static,
        b: impl Fn(&Repo, usize) + Send + 'static,
    ) {
        let (ra, rb) = (root.to_owned(), root.to_owned());
        let ta = std::thread::spawn(move || {
            let repo = Repo::open(&ra).unwrap();
            (0..30).for_each(|i| a(&repo, i));
        });
        let tb = std::thread::spawn(move || {
            let repo = Repo::open(&rb).unwrap();
            (0..30).for_each(|i| b(&repo, i));
        });
        ta.join().unwrap();
        tb.join().unwrap();
    }

    fn count(text: &str, prefix: &str) -> usize {
        text.lines().filter(|l| l.starts_with(prefix)).count()
    }

    fn append_scratch(repo: &Repo, i: usize) {
        repo.scratch_append("aaaa", &format!("s{i}")).unwrap();
    }

    fn append_body(repo: &Repo, i: usize) {
        let text = format!("e{i}");
        let opts = EditIssueOptions {
            append: Some(&text),
            ..Default::default()
        };
        repo.edit_issue("aaaa", opts).unwrap();
    }

    /// edit_issue beside scratch_append.
    #[test]
    fn parallel_edits_and_scratch_appends_lose_nothing() {
        let (base, root) = tracker("edit");
        race(&root, append_scratch, append_body);
        let iss = Repo::open(&root).unwrap().find_issue("aaaa").unwrap();
        assert_eq!(count(&iss.scratch, "s"), 30, "{}", iss.scratch);
        assert_eq!(count(&iss.body, "e"), 30, "{}", iss.body);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// scratch_write beside edit_issue: the body edits survive.
    #[test]
    fn parallel_scratch_writes_keep_body_edits() {
        let (base, root) = tracker("swrite");
        race(
            &root,
            |repo, i| repo.scratch_write("aaaa", &format!("w{i}")).unwrap(),
            append_body,
        );
        let iss = Repo::open(&root).unwrap().find_issue("aaaa").unwrap();
        assert_eq!(count(&iss.body, "e"), 30, "{}", iss.body);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// close_issue, set_closed_status and reopen_issue beside
    /// scratch_append.
    #[test]
    fn parallel_close_and_reopen_lose_no_scratch_line() {
        let (base, root) = tracker("close");
        race(&root, append_scratch, |repo, _| {
            repo.close_issue("aaaa", None).unwrap();
            repo.set_closed_status("aaaa", Status::Cancelled).unwrap();
            repo.reopen_issue("aaaa", None).unwrap();
        });
        let iss = Repo::open(&root).unwrap().find_issue("aaaa").unwrap();
        assert_eq!(count(&iss.scratch, "s"), 30, "{}", iss.scratch);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// move_issue beside scratch_append.
    #[test]
    fn parallel_moves_lose_no_scratch_line() {
        let (base, root) = tracker("move");
        race(&root, append_scratch, |repo, i| {
            let to = if i % 2 == 0 { "other" } else { "default" };
            repo.move_issue("aaaa", to).unwrap();
        });
        let iss = Repo::open(&root).unwrap().find_issue("aaaa").unwrap();
        assert_eq!(count(&iss.scratch, "s"), 30, "{}", iss.scratch);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Two create_issue loops create the same 30 titles at once. A slug
    /// is unique, so one of each pair is refused and each slug has one
    /// file.
    #[test]
    fn parallel_creates_of_one_title_make_one_issue() {
        let (base, root) = tracker("create");
        let create = |repo: &Repo, i| {
            let r = repo.create_issue(&format!("t{i}"), "default", CreateIssueOptions::default());
            assert!(
                matches!(r, Ok(_) | Err(Error::IssueAlreadyExists(_))),
                "{r:?}"
            );
        };
        race(&root, create, create);
        let names: Vec<String> = std::fs::read_dir(base.join(".tisket/default"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".md") && n != "aaaa-shared.md")
            .collect();
        assert_eq!(names.len(), 30, "{names:?}");
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod tag_value_tests {
    use super::*;
    use crate::ops::IssueRecord;
    use serde_json::json;

    /// Set the tag `v` to `text`, then make an edit that names no tag.
    /// Return the value as the file holds it, the value as JSON, and
    /// whether `--where v:<text>` finds the issue.
    fn stored(text: &str) -> (String, serde_json::Value, bool) {
        let dir = tempfile::tempdir().unwrap();
        let root = Utf8Path::from_path(dir.path()).unwrap();
        let file = root.join(".tisket/default/aaaa-t.md");
        std::fs::create_dir_all(root.join(".tisket/default")).unwrap();
        std::fs::write(root.join("tisket.yml"), "tisket_dir: .tisket\n").unwrap();
        std::fs::write(root.join(".tisket/default/project.yml"), "name: default\n").unwrap();
        std::fs::write(&file, "---\ntitle: T\nstatus: todo\n---\n\nbody\n").unwrap();

        let repo = Repo::open(root).unwrap();
        let tags = [("v".to_string(), text.to_string())];
        let set = EditIssueOptions {
            tags: &tags,
            ..Default::default()
        };
        repo.edit_issue("aaaa", set).unwrap();
        let unrelated = EditIssueOptions {
            add_label: Some("x"),
            ..Default::default()
        };
        repo.edit_issue("aaaa", unrelated).unwrap();

        let content = std::fs::read_to_string(&file).unwrap();
        let line = content
            .lines()
            .find_map(|l| l.strip_prefix("  v: "))
            .unwrap_or_else(|| panic!("no tag line in {content}"))
            .to_string();
        let record = IssueRecord::from(&repo.find_issue("aaaa").unwrap());
        let selector = selector::parse_selector(&format!("v:{text}")).unwrap();
        let found = repo
            .list_issues(None, None, None, None, false, &[selector])
            .unwrap();
        (line, record.tags["v"].clone(), found.len() == 1)
    }

    /// Check every case before failing, so one run shows each value that
    /// changed.
    fn check(cases: &[(&str, &str, serde_json::Value)]) {
        let wrong: Vec<String> = cases
            .iter()
            .filter_map(|(text, line, json)| {
                let got = stored(text);
                (got != ((*line).to_string(), json.clone(), true)).then(|| {
                    format!(
                        "--tag v={text}: file `{}`, JSON {}, found by --where {}",
                        got.0, got.1, got.2
                    )
                })
            })
            .collect();
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    }

    /// Text that a number would print differently stays text. The YAML
    /// writer quotes it where a plain scalar would read as another type.
    #[test]
    fn a_value_that_is_not_a_plain_number_keeps_its_text() {
        let cases = [
            // Past the range of a float, so the YAML reader takes the
            // plain scalar as a string and the writer adds no quotes.
            ("35e036442344", "35e036442344"),
            ("012345678901", "'012345678901'"),
            ("1e5", "'1e5'"),
            ("00123", "'00123'"),
            ("1234567e8", "'1234567e8'"),
            // YAML prints these two as given, but JSON prints `3e+42`.
            ("3e42", "'3e42'"),
            ("1e16", "'1e16'"),
            ("1.10", "'1.10'"),
            ("+5", "'+5'"),
            ("-0", "'-0'"),
            ("1_000", "1_000"),
            ("18446744073709551615", "'18446744073709551615'"),
            ("0x1F", "'0x1F'"),
            ("NaN", "NaN"),
            (".nan", "'.nan'"),
            ("inf", "inf"),
            (".inf", "'.inf'"),
            ("true", "'true'"),
            ("null", "'null'"),
            ("", "''"),
            ("2026-01-02T03:04:05.100Z", "2026-01-02T03:04:05.100Z"),
        ];
        check(&cases.map(|(text, line)| (text, line, json!(text))));
    }

    #[test]
    fn a_plain_number_stays_a_number() {
        check(&[
            ("5", "5", json!(5)),
            ("0", "0", json!(0)),
            ("-7", "-7", json!(-7)),
            (
                "9223372036854775807",
                "9223372036854775807",
                json!(i64::MAX),
            ),
            ("2.5", "2.5", json!(2.5)),
            ("2.0", "2.0", json!(2.0)),
        ]);
    }
}

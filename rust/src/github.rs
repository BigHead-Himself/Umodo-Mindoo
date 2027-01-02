//! GitHub, for recodoos (the menu's Issues switch and Branch list) and for `mindoo gh`, which the user's own gh-i
//! skill uses too (2026-12-02).
//!
//! The repositories are the user's, `repositories` in their settings: `project` (one of their `projects`), `folder` (the
//! local checkout), `issues` (true: filed straight away, unless the menu's "Manual review" is on; "ask": always shown to the
//! user first; false: never). GitHub is reached through the GitHub CLI (`gh`) logged in as the user: Mindoo keeps no token.
//!
//! A recodoo with Issues on: AI1 sorts its requests into the ones done in the session (commits only) and the ones
//! worth tracking, and lists those in _.recodoo `"github": {"issues": [...]}` by their number in recodoo.md's
//! Requests; Mindoo files them (`after_folder`) with the request's own text, its screenshots, the recodoo's context
//! and an environment line, about a second apart (GitHub's limit on content-creating requests), and adds a "GitHub"
//! section to the recodoo (repository, branch to work on, the issues, how to close them). The wording Mindoo adds is
//! in prompts\recodoo-github.md.
//!
//! A recodoo with several project/branch pairs (targets.rs, 2026-12-25) has one repository entry for each pair whose
//! project has one: _.recodoo `"github": {"repos": [...]}`, each with its own branch, issues and parent issue
//! (`gh_repos`; before that date `"github"` was the one entry itself).
//!
//! An issue only goes to a repository of a project that the recodoo works on. When AI1 writes an entry for another one, it is
//! not filed, rather than filed in the wrong place (`match_entries`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::targets::{self, Target};
use crate::triage::{self, Set};
use crate::{config, files, util, win};

// --- the user's repositories --------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Repo {
    /// owner/name
    pub slug: String,
    pub project: String,
    pub path: Option<PathBuf>,
    /// on | ask | off
    pub issues: String,
}

impl Repo {
    pub fn short(&self) -> &str {
        self.slug.rsplit('/').next().unwrap_or(&self.slug)
    }

    pub fn files_issues(&self) -> bool {
        self.issues != "off"
    }

    /// The checkout, when it is there.
    pub fn dir(&self) -> Option<&Path> {
        self.path.as_deref().filter(|p| p.is_dir())
    }
}

fn repo_from(r: &Value) -> Repo {
    let get = |k: &str| r[k].as_str().unwrap_or("").trim().to_string();
    let issues = match (&r["issues"], get("issues").to_ascii_lowercase().as_str()) {
        (Value::Bool(false), _) | (_, "off" | "no" | "false") => "off",
        (_, "ask" | "review") => "ask",
        _ => "on",
    };
    Repo {
        slug: get("repository"),
        project: crate::process::canonical_project(&get("project")),
        path: Some(PathBuf::from(config::folder(&get("folder")))).filter(|p| !p.as_os_str().is_empty()),
        issues: issues.into(),
    }
}

/// The user's repositories, in their order (looked up again after 2 s: the menu asks at each frame).
pub fn repos() -> Vec<Repo> {
    static LAST: Mutex<Option<(Instant, Vec<Repo>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((t, v)) = last.as_ref() {
        if t.elapsed() < Duration::from_secs(2) {
            return v.clone();
        }
    }
    let v: Vec<Repo> = config::setting_things("repositories", "repository").iter().map(repo_from).filter(|r| r.slug.contains('/')).collect();
    *last = Some((Instant::now(), v.clone()));
    v
}

/// The repositories of a project ("" or AUTO: all of them).
pub fn repos_of(project: &str) -> Vec<Repo> {
    let p = project.trim().to_uppercase();
    repos().into_iter().filter(|r| p.is_empty() || p == "AUTO" || r.project.eq_ignore_ascii_case(&p)).collect()
}

/// A project (not AUTO) has a repository: the menu gives it a Branch list, and its icon says so.
pub fn has_repo(project: &str) -> bool {
    let p = project.trim();
    !p.is_empty() && !p.eq_ignore_ascii_case("AUTO") && !repos_of(p).is_empty()
}

pub fn find(slug: &str) -> Option<Repo> {
    repos().into_iter().find(|r| r.slug.eq_ignore_ascii_case(slug.trim()))
}

/// The Issues button can be on: a repository of the project (any, for AUTO) files issues.
pub fn issues_available(project: &str) -> bool {
    repos_of(project).iter().any(|r| r.files_issues())
}

/// A session's recodoo files issues (the session's _.recodoo: Issues on, and a project of its pairs has a repository that files
/// them): its recodoo.md then has the GitHub layout (`layout`).
pub fn files_issues(info: &Value) -> bool {
    info["issues"].as_bool().unwrap_or(false) && targets::of(info).iter().any(|t| issues_available(&t.project))
}

// --- git ----------------------------------------------------------------------------------------------------

/// A git command in a checkout, with no window and no prompt (and no optional locks: the user may be using it):
/// its output when it succeeded.
fn git(path: &Path, args: &[&str], secs: u64) -> Option<String> {
    let mut c = Command::new("git");
    c.arg("-C").arg(path).args(args).env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0");
    let (code, out, _) = util::run(c, Duration::from_secs(secs))?;
    (code == 0).then(|| String::from_utf8_lossy(&out).trim_end().to_string())
}

/// A checkout's state: the branch checked out ("HEAD" when detached), its commit, the files changed and not
/// committed, the repository's default branch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Checkout {
    pub branch: String,
    pub head: String,
    pub dirty: usize,
    pub default: String,
}

pub fn checkout(path: &Path) -> Option<Checkout> {
    let branch = git(path, &["rev-parse", "--abbrev-ref", "HEAD"], 10)?;
    let head = git(path, &["rev-parse", "--short", "HEAD"], 10).unwrap_or_default();
    let dirty = git(path, &["status", "--porcelain"], 30).map(|s| s.lines().filter(|l| !l.trim().is_empty()).count()).unwrap_or(0);
    Some(Checkout { branch, head, dirty, default: default_branch(path) })
}

/// origin's HEAD, else main or master (local or on origin), else "main".
pub fn default_branch(path: &Path) -> String {
    if let Some(b) = git(path, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"], 10).and_then(|s| s.strip_prefix("origin/").map(String::from)) {
        return b;
    }
    for b in ["main", "master"] {
        for r in [format!("refs/remotes/origin/{b}"), format!("refs/heads/{b}")] {
            if git(path, &["rev-parse", "--verify", "--quiet", &r], 10).is_some() {
                return b.into();
            }
        }
    }
    "main".into()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    pub name: String,
    pub current: bool,
    pub default: bool,
    /// Only on GitHub (origin/<name>), not on this PC yet.
    pub remote_only: bool,
}

pub fn branches(path: &Path) -> Vec<Branch> {
    let Some(out) = git(path, &["for-each-ref", "--sort=-committerdate", "--format=%(HEAD)\t%(refname)", "refs/heads", "refs/remotes/origin"], 15) else {
        return Vec::new();
    };
    parse_branches(&out, &default_branch(path))
}

/// `git for-each-ref` lines (`*\trefs/heads/x` for the checked-out one), newest first: the checked-out branch, then
/// the default one, then the other local ones, then those only on origin (each group newest first).
fn parse_branches(out: &str, default: &str) -> Vec<Branch> {
    let mut local: Vec<(String, bool)> = Vec::new();
    let mut remote: Vec<String> = Vec::new();
    for l in out.lines() {
        let (head, r) = l.split_once('\t').unwrap_or(("", l));
        if let Some(n) = r.strip_prefix("refs/heads/") {
            local.push((n.to_string(), head.trim() == "*"));
        } else if let Some(n) = r.strip_prefix("refs/remotes/origin/") {
            if n != "HEAD" {
                remote.push(n.to_string());
            }
        }
    }
    let mut v: Vec<Branch> = local.iter().map(|(n, cur)| Branch { name: n.clone(), current: *cur, default: n == default, remote_only: false }).collect();
    for n in remote {
        if !local.iter().any(|(l, _)| *l == n) {
            v.push(Branch { default: n == default, name: n, current: false, remote_only: true });
        }
    }
    v.sort_by_key(|b| (!b.current, !b.default, b.remote_only)); // stable: newest first within each group
    v
}

// --- the menu's Branch list ---------------------------------------------------------------------------------

/// One entry of the Branch list. `value`: "" = AUTO (AI chooses), "+new" = a new branch (AI names it), else
/// "<owner/name>:<branch>" (what the menu passes on, the session's _.recodoo `branch`).
#[derive(Clone, Debug, PartialEq)]
pub struct BranchItem {
    pub label: String,
    pub value: String,
    pub note: String,
    pub dim: bool,
}

pub const NEW: &str = "+new";
/// At most this many branches of a repository in the list.
const MAX_PER_REPO: usize = 12;

fn base_items() -> Vec<BranchItem> {
    vec![
        BranchItem { label: "AUTO".into(), value: String::new(), note: "AI chooses".into(), dim: false },
        BranchItem { label: "New branch".into(), value: NEW.into(), note: "AI names it".into(), dim: false },
    ]
}

/// The menu's choice, read back.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Auto,
    New,
    Branch { repo: String, name: String },
}

pub fn parse_pick(v: &str) -> Pick {
    match v.trim() {
        "" | "AUTO" | "auto" => Pick::Auto,
        NEW => Pick::New,
        v => match v.split_once(':') {
            Some((repo, name)) if repo.contains('/') && !name.is_empty() => Pick::Branch { repo: repo.into(), name: name.into() },
            _ => Pick::Auto,
        },
    }
}

struct Cached {
    at: Instant,
    items: Vec<BranchItem>,
}

static CACHE: Mutex<Option<HashMap<String, Cached>>> = Mutex::new(None);
static BUSY: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static FETCHED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Grows each time a Branch list was read again (the menu draws again).
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// The Branch list of a project, at once: what was read last (AUTO and New branch only, the first time), read again
/// in the background when older than 15 s. Project AUTO: AUTO and New branch only (AI1 chooses the project too).
pub fn menu_items(project: &str) -> Vec<BranchItem> {
    let p = project.trim().to_uppercase();
    if p.is_empty() || p == "AUTO" || repos_of(&p).iter().all(|r| r.dir().is_none()) {
        return base_items();
    }
    let (items, stale) = {
        let mut c = CACHE.lock().unwrap();
        match c.get_or_insert_with(HashMap::new).get(&p) {
            Some(x) => (x.items.clone(), x.at.elapsed() > Duration::from_secs(15)),
            None => (base_items(), true),
        }
    };
    if stale {
        let fresh = BUSY.lock().unwrap().get_or_insert_with(HashSet::new).insert(p.clone());
        if fresh {
            std::thread::spawn(move || {
                let items = build_items(&p);
                CACHE.lock().unwrap().get_or_insert_with(HashMap::new).insert(p.clone(), Cached { at: Instant::now(), items });
                BUSY.lock().unwrap().get_or_insert_with(HashSet::new).remove(&p);
                GENERATION.fetch_add(1, Ordering::Relaxed);
            });
        }
    }
    items
}

/// `git fetch` (so branches made on GitHub show), at most every github/fetch-minutes per repository.
fn maybe_fetch(r: &Repo, path: &Path) {
    let every = config::setting_num("github/fetch-minutes");
    if every <= 0.0 {
        return;
    }
    {
        let mut f = FETCHED.lock().unwrap();
        let f = f.get_or_insert_with(HashMap::new);
        if f.get(&r.slug).is_some_and(|t| t.elapsed().as_secs_f64() < every * 60.0) {
            return;
        }
        f.insert(r.slug.clone(), Instant::now());
    }
    let _ = git(path, &["fetch", "--quiet", "--prune", "origin"], 30);
}

pub fn build_items(project: &str) -> Vec<BranchItem> {
    let rs: Vec<Repo> = repos_of(project).into_iter().filter(|r| r.dir().is_some()).collect();
    let many = rs.len() > 1;
    let mut v = base_items();
    for r in &rs {
        let path = r.dir().unwrap();
        maybe_fetch(r, path);
        for b in branches(path).into_iter().take(MAX_PER_REPO) {
            let note = match (b.current, b.default, b.remote_only) {
                (true, true, _) => "checked out · default",
                (true, false, _) => "checked out",
                (false, true, true) => "default · on GitHub only",
                (false, true, false) => "default",
                (false, false, true) => "on GitHub only",
                _ => "",
            };
            let label = if many { format!("{} · {}", r.short(), b.name) } else { b.name.clone() };
            v.push(BranchItem { label, value: format!("{}:{}", r.slug, b.name), note: note.into(), dim: b.remote_only });
        }
    }
    v
}

// --- a snapshot of the checkouts (for AI1) ------------------------------------------------------------------

/// Each repository with its checkout's state now.
pub fn snapshot() -> Value {
    let list: Vec<Value> = repos()
        .iter()
        .map(|r| {
            let mut j = json!({"repo": r.slug, "project": r.project, "issues": r.issues});
            if let Some(p) = &r.path {
                j["path"] = p.display().to_string().into();
                if let Some(c) = p.is_dir().then(|| checkout(p)).flatten() {
                    j["branch"] = c.branch.into();
                    j["head"] = c.head.into();
                    j["dirty"] = c.dirty.into();
                    j["default"] = c.default.into();
                }
            }
            j
        })
        .collect();
    json!({"t": util::now_s() * 1000.0, "repos": list})
}

/// git.tcore in a session folder (recodoo's start: the branch each checkout was on when the session began).
pub fn write_snapshot(dir: &Path) {
    if repos().is_empty() || !dir.is_dir() {
        return;
    }
    let v = snapshot();
    if dir.is_dir() {
        let _ = files::write_track(dir, "git", &[v], 0);
    }
}

fn snapshot_of(raw: &Path) -> Value {
    files::records(&files::track(raw, "git"), 0).pop().unwrap_or_else(|| {
        let v = snapshot();
        let _ = files::write_track(raw, "git", std::slice::from_ref(&v), 0);
        v
    })
}

fn snap_repo<'a>(snap: &'a Value, slug: &str) -> Option<&'a Value> {
    snap["repos"].as_array()?.iter().find(|r| r["repo"].as_str().is_some_and(|s| s.eq_ignore_ascii_case(slug)))
}

// --- gh ----------------------------------------------------------------------------------------------------

fn gh_exe() -> PathBuf {
    if let Some(p) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&p) {
            let c = dir.join("gh.exe");
            if c.is_file() {
                return c;
            }
        }
    }
    PathBuf::from(r"C:\Program Files\GitHub CLI\gh.exe")
}

/// The GitHub CLI: Ok(stdout) or Err(what it said).
pub fn gh(args: &[String], input: Option<&str>, cwd: Option<&Path>) -> Result<String, String> {
    let mut c = Command::new(gh_exe());
    c.args(args).env("GH_PROMPT_DISABLED", "1").env("GH_NO_UPDATE_NOTIFIER", "1").env("NO_COLOR", "1").env("GH_SPINNER_DISABLED", "1");
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    let (code, out, err) = util::run_input(c, input.map(|s| s.as_bytes().to_vec()), Duration::from_secs(180)).ok_or("gh did not start (is the GitHub CLI installed?)")?;
    let out = String::from_utf8_lossy(&out).trim().to_string();
    if code == 0 {
        Ok(out)
    } else {
        Err(format!("{out}\n{}", String::from_utf8_lossy(&err).trim()).trim().to_string())
    }
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// PRIVATE, PUBLIC or INTERNAL.
pub fn visibility(slug: &str) -> Result<String, String> {
    gh(&strs(&["repo", "view", slug, "--json", "visibility", "-q", ".visibility"]), None, None).map(|s| s.trim().to_uppercase())
}

/// The open issues: (number, title, labels).
pub fn open_issues(slug: &str) -> Result<Vec<(u64, String, Vec<String>)>, String> {
    let out = gh(&strs(&["issue", "list", "--repo", slug, "--state", "open", "--limit", "200", "--json", "number,title,labels"]), None, None)?;
    let v: Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    Ok(v.as_array()
        .map(|a| {
            a.iter()
                .map(|i| {
                    let labels = i["labels"].as_array().map(|l| l.iter().filter_map(|x| x["name"].as_str().map(String::from)).collect()).unwrap_or_default();
                    (i["number"].as_u64().unwrap_or(0), i["title"].as_str().unwrap_or("").to_string(), labels)
                })
                .collect()
        })
        .unwrap_or_default())
}

fn issue_number(text: &str) -> Option<(u64, String)> {
    let i = text.find("https://github.com/")?;
    let url: String = text[i..].chars().take_while(|c| !c.is_whitespace()).collect();
    let n = url.split("/issues/").nth(1)?.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok()?;
    Some((n, url))
}

/// What to file: a new issue, or a comment on an open one (`existing`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub title: String,
    /// Bug, Feature, Task (the repository's issue types; dropped when it has none).
    pub kind: String,
    pub body: String,
    /// Files to upload (paths as the body names them, relative to `cwd`), each with its alt text.
    pub attach: Vec<(String, String)>,
    pub labels: Vec<String>,
    pub existing: Option<u64>,
    pub parent: Option<u64>,
}

/// Files one draft: Ok((number, url)) (for a comment: the issue's number and the comment's url).
pub fn file(slug: &str, d: &Draft, cwd: Option<&Path>) -> Result<(u64, String), String> {
    let attach: Vec<String> = d.attach.iter().flat_map(|(p, alt)| ["--attach".to_string(), if alt.is_empty() { p.clone() } else { format!("{p}#{alt}") }]).collect();
    if let Some(n) = d.existing {
        let mut a = strs(&["issue", "comment", &n.to_string(), "--repo", slug, "--body-file", "-"]);
        a.extend(attach);
        return match gh(&a, Some(&d.body), cwd) {
            Ok(out) => Ok((n, out.lines().last().unwrap_or("").to_string())),
            Err(e) if e.contains("#issuecomment-") => Ok((n, e.lines().find(|l| l.contains("#issuecomment-")).unwrap_or("").to_string())),
            Err(e) => Err(e),
        };
    }
    let mut tries = vec![true];
    if !d.kind.is_empty() || !d.labels.is_empty() {
        tries.push(false); // again without type and labels (a repository without issue types, a label that failed)
    }
    let mut last = String::new();
    for full in tries {
        let mut a = strs(&["issue", "create", "--repo", slug, "--title", &d.title, "--body-file", "-"]);
        if full && !d.kind.is_empty() {
            a.extend(["--type".to_string(), d.kind.clone()]);
        }
        if full {
            for l in &d.labels {
                a.extend(["--label".to_string(), l.clone()]);
            }
        }
        if let Some(p) = d.parent {
            a.extend(["--parent".to_string(), p.to_string()]);
        }
        a.extend(attach.iter().cloned());
        match gh(&a, Some(&d.body), cwd) {
            Ok(out) => return issue_number(&out).ok_or_else(|| format!("gh printed no issue: {}", util::cut(&out, 200))),
            // made, but an attachment failed: the url is printed all the same
            Err(e) if issue_number(&e).is_some() => return Ok(issue_number(&e).unwrap()),
            Err(e) => last = e,
        }
    }
    Err(util::cut(&last, 400))
}

/// The label exists (made when missing; an error is left for `file` to notice).
fn ensure_label(slug: &str, label: &str) {
    if label.is_empty() {
        return;
    }
    let _ = gh(&strs(&["label", "create", label, "--repo", slug, "--color", "42dbad", "--description", "Filed by Mindoo or gh-i"]), None, None);
}

fn pause() {
    let s = config::setting_num("github/pause-seconds");
    std::thread::sleep(Duration::from_secs_f64(if s > 0.0 { s.min(30.0) } else { 1.0 }));
}

// --- the environment line -----------------------------------------------------------------------------------

fn reg(name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};
    let key = win::wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let value = win::wide(name);
    let mut buf = vec![0u16; 256];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as _, &mut len) };
    if r == 0 {
        return Some(win::from_wide(&buf[..(len as usize / 2)]));
    }
    let mut dw = 0u32;
    let mut len = 4u32;
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), value.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut dw as *mut u32 as _, &mut len) };
    (r == 0).then(|| dw.to_string())
}

/// "Windows 11 Pro 25H2 (build 26200.7171)" (the registry still says "Windows 10" on Windows 11).
pub fn os_line() -> String {
    let build: u32 = reg("CurrentBuild").and_then(|b| b.trim().parse().ok()).unwrap_or(0);
    let mut name = reg("ProductName").unwrap_or_else(|| "Windows".into());
    if build >= 22000 {
        name = name.replace("Windows 10", "Windows 11");
    }
    let ver = reg("DisplayVersion").map(|v| format!(" {v}")).unwrap_or_default();
    let ubr = reg("UBR").map(|u| format!(".{u}")).unwrap_or_default();
    format!("{name}{ver} (build {build}{ubr})")
}

/// The version of what the checkout builds: Cargo.toml, package.json, manifest.json or pyproject.toml at its top.
pub fn app_version(path: &Path) -> Option<String> {
    let read = |f: &str| std::fs::read_to_string(path.join(f)).ok();
    if let Some(t) = read("Cargo.toml") {
        let (mut sec, mut name, mut ver) = (String::new(), String::new(), String::new());
        for l in t.lines().map(str::trim) {
            if l.starts_with('[') {
                sec = l.to_string();
                continue;
            }
            let val = |l: &str| l.split_once('=').map(|(_, v)| v.trim().trim_matches('"').to_string()).unwrap_or_default();
            if (sec == "[package]" || sec == "[workspace.package]") && l.starts_with("version") && ver.is_empty() {
                ver = val(l);
            }
            if sec == "[package]" && l.starts_with("name") && name.is_empty() {
                name = val(l);
            }
        }
        if !ver.is_empty() {
            let name = if name.is_empty() { win::file_name(path) } else { name };
            return Some(format!("{name} {ver} (Cargo.toml)"));
        }
    }
    for f in ["package.json", "manifest.json"] {
        if let Some(v) = read(f).and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            if let Some(ver) = v["version"].as_str() {
                let name = v["name"].as_str().map(String::from).unwrap_or_else(|| win::file_name(path));
                return Some(format!("{name} {ver} ({f})"));
            }
        }
    }
    if let Some(t) = read("pyproject.toml") {
        if let Some(l) = t.lines().map(str::trim).find(|l| l.starts_with("version") && l.contains('=')) {
            return Some(format!("{} {} (pyproject.toml)", win::file_name(path), l.split_once('=').unwrap().1.trim().trim_matches('"')));
        }
    }
    None
}

/// One line about where the issue was filed from, gathered by Mindoo (not written by an AI): Windows, the app's
/// version, the checkout's branch and commit, the time. `app`: the app's name and version when the caller knows it.
pub fn environment(path: Option<&Path>, app: Option<&str>) -> String {
    let mut parts = vec![os_line()];
    let co = path.filter(|p| p.is_dir()).and_then(checkout);
    match (app.filter(|a| !a.trim().is_empty()), path.and_then(app_version)) {
        (Some(a), _) => parts.push(a.trim().to_string()),
        (None, Some(v)) => parts.push(v),
        _ => {}
    }
    if let Some(c) = &co {
        let dirty = match c.dirty {
            0 => String::new(),
            1 => " (1 uncommitted change)".into(),
            n => format!(" ({n} uncommitted changes)"),
        };
        parts.push(format!("branch `{}` @ {}{dirty}", c.branch, c.head));
    }
    let t = util::local();
    parts.push(format!("{:04}-{:02}-{:02} {:02}:{:02}", t.y, t.mo, t.d, t.h, t.mi));
    format!("**Environment** (gathered automatically): {}", parts.join(" · "))
}

// --- recodoo.md's parts -------------------------------------------------------------------------------------

/// The text AI1 wrote: recodoo.md without Mindoo's GitHub section (at the end, or at the end of the
/// Personal Setup part) and the raw stream's line at the end; line ends "\n".
fn ai_text(md: &str) -> String {
    let mut t = md.replace("\r\n", "\n");
    if let (Some(a), Some(b)) = (t.find(MARK_START), t.find(MARK_END)) {
        if a < b {
            t.replace_range(a..b + MARK_END.len(), "");
        }
    }
    if let Some(i) = t.find("\n---\n\nRaw stream") {
        t.truncate(i);
    }
    t
}

/// The headings outside code blocks: (line index, level, title).
fn headings(lines: &[&str]) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut fence: Option<&str> = None;
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        if let Some(f) = fence {
            if t.starts_with(f) {
                fence = None;
            }
            continue;
        }
        if let Some(f) = ["```", "~~~"].into_iter().find(|f| t.starts_with(f)) {
            fence = Some(f);
            continue;
        }
        let level = l.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&level) && l[level..].starts_with(' ') {
            out.push((i, level, l[level..].trim().to_string()));
        }
    }
    out
}

/// The H1 title, and the paragraphs between it and the first "## " heading (the classic layout).
fn intro(md: &str) -> (String, String) {
    let text = ai_text(md);
    let mut title = String::new();
    let mut out = Vec::new();
    for l in text.lines() {
        if l.starts_with("## ") {
            break;
        }
        if let Some(t) = l.strip_prefix("# ").filter(|_| title.is_empty()) {
            title = t.trim().to_string();
            continue;
        }
        out.push(l);
    }
    (title, out.join("\n").trim().to_string())
}

/// The text of a "## <name>" section (to the next "## " heading; the classic layout).
fn section(md: &str, name: &str) -> String {
    let text = ai_text(md);
    let mut out = Vec::new();
    let mut on = false;
    for l in text.lines() {
        if let Some(h) = l.strip_prefix("## ") {
            if on {
                break;
            }
            on = h.trim().to_lowercase().starts_with(&name.to_lowercase());
            continue;
        }
        if on {
            out.push(l);
        }
    }
    out.join("\n").trim().to_string()
}

/// recodoo.md's GitHub layout (2026-12-04, with Issues on): "# Summary" (filed), "# Personal Setup" (never filed),
/// "# GitHub Content" (filed): its "## Parent issue: <title>" section, then a "### Request <n>: <title>" section for
/// each request (prompts\recodoo-structure.md).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub summary: String,
    pub parent_title: String,
    pub parent: String,
    /// number -> (its heading's title, its text)
    pub requests: BTreeMap<u32, (String, String)>,
}

fn trim_sep(s: &str) -> &str {
    s.trim_start_matches(|c: char| matches!(c, '.' | ':' | ')' | '-' | '–' | '—' | '·') || c.is_whitespace()).trim_end()
}

/// A request's heading: "Request 2: Title", "Sub-issue 2 - Title", "2. Title" -> (2, "Title").
fn request_heading(h: &str) -> Option<(u32, String)> {
    let lower = h.to_ascii_lowercase();
    let prefixed = ["request", "sub-issue", "subissue", "issue"].iter().find_map(|p| lower.strip_prefix(p).map(|r| &h[h.len() - r.len()..]));
    let rest = prefixed.unwrap_or(h).trim_start_matches(|c: char| c.is_whitespace() || c == '#');
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() || digits.len() > 3 {
        return None;
    }
    let after = &rest[digits.len()..];
    // without "Request": "2. Title" or "2: Title" (not "3 things to know")
    if prefixed.is_none() && !after.starts_with(['.', ':', ')']) {
        return None;
    }
    Some((digits.parse().ok()?, trim_sep(after).to_string()))
}

/// recodoo.md's GitHub layout, when it has one (a "# GitHub Content" heading).
pub fn layout(md: &str) -> Option<Layout> {
    let text = ai_text(md);
    let lines: Vec<&str> = text.lines().collect();
    let hs = headings(&lines);
    let h1: Vec<(usize, String)> = hs.iter().filter(|h| h.1 == 1).map(|h| (h.0, h.2.to_ascii_lowercase())).collect();
    let gi = h1.iter().position(|(_, t)| t.starts_with("github content"))?;
    let end_of = |k: usize| h1.get(k + 1).map(|x| x.0).unwrap_or(lines.len());
    let slice = |a: usize, b: usize| lines[a.min(b)..b].join("\n").trim().to_string();
    let mut lay = Layout::default();
    if let Some(si) = h1.iter().position(|(_, t)| t.starts_with("summary")) {
        lay.summary = slice(h1[si].0 + 1, end_of(si));
    }
    let (g0, g1) = (h1[gi].0, end_of(gi));
    let inner: Vec<&(usize, usize, String)> = hs.iter().filter(|h| h.0 > g0 && h.0 < g1 && h.1 >= 2).collect();
    // Requests start at their headings; the first other "## " heading is the parent; any other heading (an "Open
    // questions" under a request, say) stays in the section it is in, with its heading.
    enum Cur {
        Parent,
        Req(u32),
    }
    let mut cur = Cur::Parent;
    let mut seen_parent = false;
    let first = inner.first().map(|x| x.0).unwrap_or(g1);
    lay.parent = slice(g0 + 1, first);
    for (k, h) in inner.iter().enumerate() {
        let stop = inner.get(k + 1).map(|x| x.0).unwrap_or(g1);
        let body = slice(h.0 + 1, stop);
        let join = |a: &str, b: String| [a.to_string(), b].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
        if let Some((n, t)) = request_heading(&h.2) {
            lay.requests.insert(n, (t, body));
            cur = Cur::Req(n);
        } else if !seen_parent && h.1 == 2 && matches!(cur, Cur::Parent) {
            seen_parent = true;
            let t = h.2.as_str();
            let title = if t.to_ascii_lowercase().starts_with("parent issue") { trim_sep(&t["parent issue".len()..]) } else { t };
            lay.parent_title = title.trim().to_string();
            lay.parent = join(&lay.parent, body);
        } else {
            let with_head = slice(h.0, stop);
            match cur {
                Cur::Parent => lay.parent = join(&lay.parent, with_head),
                Cur::Req(n) => {
                    if let Some(r) = lay.requests.get_mut(&n) {
                        r.1 = join(&r.1, with_head);
                    }
                }
            }
        }
    }
    Some(lay)
}

/// recodoo.md's requests: number -> text (the GitHub layout's "### Request <n>" sections, else the classic layout's
/// "## Requests" list).
pub fn requests(md: &str) -> BTreeMap<u32, String> {
    match layout(md) {
        Some(l) => l.requests.into_iter().map(|(n, (_, t))| (n, t)).collect(),
        None => classic_requests(md),
    }
}

/// The classic layout's "## Requests" ("1. ..." items): number -> the item's text, its first line's "1. " and the
/// indent of the lines after it taken off.
fn classic_requests(md: &str) -> BTreeMap<u32, String> {
    let sec = section(md, "Requests");
    let mut out: BTreeMap<u32, String> = BTreeMap::new();
    let mut cur: Option<(u32, usize, Vec<String>)> = None;
    let start = |l: &str| -> Option<(u32, usize, String)> {
        let lead = l.len() - l.trim_start().len();
        if lead > 1 {
            return None;
        }
        let t = l.trim_start();
        let digits: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() || digits.len() > 3 {
            return None;
        }
        let rest = &t[digits.len()..];
        let rest = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))?;
        Some((digits.parse().ok()?, lead + digits.len() + 2, rest.to_string()))
    };
    for l in sec.lines() {
        if let Some((n, w, first)) = start(l) {
            if let Some((k, _, lines)) = cur.take() {
                out.insert(k, lines.join("\n").trim_end().to_string());
            }
            cur = Some((n, w, vec![first]));
        } else if let Some((_, w, lines)) = cur.as_mut() {
            let lead = l.len() - l.trim_start().len();
            lines.push(l[lead.min(*w)..].to_string());
        }
    }
    if let Some((k, _, lines)) = cur {
        out.insert(k, lines.join("\n").trim_end().to_string());
    }
    out
}

/// `![alt](path)` in a text: (alt, path).
fn images(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("![") {
        let after = &rest[i + 2..];
        let found = (|| {
            let close = after.find(']')?;
            let alt = &after[..close];
            if alt.contains('\n') {
                return None;
            }
            let p = after[close + 1..].strip_prefix('(')?;
            let end = p.find(')')?;
            let path = &p[..end];
            (!path.is_empty() && !path.contains(char::is_whitespace)).then(|| (alt.to_string(), path.to_string(), close + 2 + end + 1))
        })();
        match found {
            Some((alt, path, len)) => {
                out.push((alt, path));
                rest = &after[len..];
            }
            None => rest = after,
        }
    }
    out
}

/// What recodoo.md says under each screenshot of its filed parts when Screenshots is off.
pub const OMITTED: &str = "(omitted from GitHub)";

fn is_omitted_line(l: &str) -> bool {
    l.trim().trim_matches(['*', '_']).trim().eq_ignore_ascii_case(OMITTED)
}

/// A text without the pictures in `drop` (all of them: None) and the "(omitted from GitHub)" lines; a line that held
/// only pictures goes too.
fn without_pictures(text: &str, drop: Option<&[(String, String)]>) -> String {
    let all = images(text);
    let gone: Vec<&(String, String)> = all.iter().filter(|i| drop.is_none_or(|d| d.contains(i))).collect();
    let mut out: Vec<String> = Vec::new();
    for l in text.lines() {
        if is_omitted_line(l) {
            continue;
        }
        let mut t = l.to_string();
        for (alt, path) in &gone {
            t = t.replace(&format!("![{alt}]({path})"), "");
        }
        if t.trim().is_empty() && !l.trim().is_empty() {
            continue; // it held only pictures
        }
        if t.trim().is_empty() && out.last().is_some_and(|p| p.trim().is_empty()) {
            continue;
        }
        out.push(t.trim_end().to_string());
    }
    out.join("\n").trim().to_string()
}

/// recodoo.md with "(omitted from GitHub)" under each picture of its filed parts (Summary, GitHub Content): the
/// Screenshots button was off, so the issues go without them.
pub fn mark_omitted(md: &str) -> String {
    let nl = if md.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = md.split(nl).collect();
    let mut out: Vec<String> = Vec::new();
    let mut filed = false;
    let mut fence: Option<&str> = None;
    for (i, l) in lines.iter().enumerate() {
        out.push(l.to_string());
        let t = l.trim_start();
        if let Some(f) = fence {
            if t.starts_with(f) {
                fence = None;
            }
            continue;
        }
        if let Some(f) = ["```", "~~~"].into_iter().find(|f| t.starts_with(f)) {
            fence = Some(f);
            continue;
        }
        if l.starts_with("# ") {
            let h = l[2..].trim().to_ascii_lowercase();
            filed = h.starts_with("summary") || h.starts_with("github content");
            continue;
        }
        if l.starts_with(MARK_START) || l.starts_with("Raw stream") {
            filed = false;
        }
        if filed && !images(l).is_empty() && !lines.get(i + 1).is_some_and(|n| is_omitted_line(n)) {
            let indent: String = l.chars().take_while(|c| c.is_whitespace()).collect();
            out.push(format!("{indent}{OMITTED}"));
        }
    }
    out.join(nl)
}

// --- depersonalizing ----------------------------------------------------------------------------------------

/// The roots that paths from this PC are made general from, longest first: (root, what a path inside it starts
/// with instead ("" = relative), what the root alone becomes).
fn roots(repo: Option<&Repo>) -> Vec<(String, String, String)> {
    let mut v: Vec<(String, String, String)> = Vec::new();
    for r in repos() {
        if let Some(p) = &r.path {
            let me = repo.is_some_and(|x| x.slug.eq_ignore_ascii_case(&r.slug));
            v.push((p.display().to_string(), if me { String::new() } else { r.short().to_string() }, r.short().to_string()));
        }
    }
    if let Some(r) = repo {
        if let Some(p) = &r.path {
            let p = p.display().to_string();
            v.retain(|x| !x.0.eq_ignore_ascii_case(&p));
            v.push((p, String::new(), r.short().to_string()));
        }
    }
    if let Some(home) = std::env::var_os("USERPROFILE").map(|h| h.to_string_lossy().to_string()).filter(|h| h.len() > 3) {
        for (sub, var) in [(r"\AppData\Local\Temp", "%TEMP%"), (r"\AppData\Local", "%LOCALAPPDATA%"), (r"\AppData\Roaming", "%APPDATA%"), ("", "%USERPROFILE%")] {
            v.push((format!("{home}{sub}"), var.to_string(), var.to_string()));
        }
    }
    // each also with / and as Git Bash writes it (/c/Users/...)
    let mut all = Vec::new();
    for (root, inside, alone) in v {
        let root = root.trim_end_matches(['\\', '/']).to_string();
        let fwd = root.replace('\\', "/");
        let bash = match fwd.as_bytes() {
            [d, b':', ..] => Some(format!("/{}{}", (*d as char).to_ascii_lowercase(), &fwd[2..])),
            _ => None,
        };
        for r in [Some(root.clone()), Some(fwd), bash].into_iter().flatten() {
            if !all.iter().any(|(x, _, _): &(String, String, String)| x.eq_ignore_ascii_case(&r)) {
                all.push((r, inside.clone(), alone.clone()));
            }
        }
    }
    all.sort_by_key(|(r, _, _)| std::cmp::Reverse(r.len()));
    all
}

fn path_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '~' | '$' | '%' | '+' | '@')
}

/// Windows' own folders, fine to name.
fn system_path(p: &str) -> bool {
    let l = p.to_ascii_lowercase().replace('/', "\\");
    ["c:\\windows", "c:\\program files"].iter().any(|s| l.starts_with(s))
}

/// Paths from this PC made fit for GitHub: inside the repository's checkout, relative to it; inside another of the
/// user's checkouts, "<its name>\..."; in the user's profile, %USERPROFILE% (%LOCALAPPDATA%, %APPDATA%, %TEMP%); any
/// other absolute path (Windows' own folders apart) shortened to "…\<its last part>" and listed in `shortened`.
/// Pictures' paths are left alone (gh uploads the files and rewrites them).
pub fn depersonalize(text: &str, repo: Option<&Repo>, shortened: &mut Vec<String>) -> String {
    // the pictures' paths, out of the way
    let pics = images(text);
    let mut t = text.to_string();
    for (i, (alt, path)) in pics.iter().enumerate() {
        t = t.replacen(&format!("![{alt}]({path})"), &format!("![{alt}](\u{E000}{i}\u{E001})"), 1);
    }
    // known roots
    let roots = roots(repo);
    let lower = t.to_ascii_lowercase();
    let mut out = String::with_capacity(t.len());
    let mut i = 0;
    'scan: while i < t.len() {
        let prev_ok = i == 0 || !t[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric());
        if prev_ok {
            for (root, inside, alone) in &roots {
                let lr = root.to_ascii_lowercase();
                if !lower[i..].starts_with(&lr) {
                    continue;
                }
                let j = i + root.len();
                match t[j..].chars().next() {
                    Some(sep @ ('\\' | '/')) => {
                        if inside.is_empty() {
                            i = j + 1; // relative
                        } else {
                            out.push_str(inside);
                            out.push(sep);
                            i = j + 1;
                        }
                        continue 'scan;
                    }
                    Some(c) if path_char(c) => {}
                    _ => {
                        out.push_str(alone);
                        i = j;
                        continue 'scan;
                    }
                }
            }
        }
        let c = t[i..].chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    // absolute paths left: shortened to their last part
    let t = out;
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len());
    let mut i = 0;
    while i < t.len() {
        let at_drive = b[i].is_ascii_alphabetic()
            && b.get(i + 1) == Some(&b':')
            && matches!(b.get(i + 2), Some(b'\\') | Some(b'/'))
            && (i == 0 || !(b[i - 1] as char).is_ascii_alphanumeric());
        if at_drive {
            let in_ticks = i > 0 && b[i - 1] == b'`';
            let rest = &t[i..];
            let mut end = if in_ticks {
                rest.find(['`', '\n']).unwrap_or(rest.len())
            } else {
                rest.find(|c: char| c.is_whitespace() || matches!(c, '`' | '"' | '\'' | '<' | '>' | '|' | '*' | '(' | ')' | '[' | ']' | ','))
                    .unwrap_or(rest.len())
            };
            while end > 3 && rest[..end].ends_with(['.', ':', ';']) {
                end -= 1;
            }
            let p = &rest[..end];
            if system_path(p) {
                out.push_str(p);
            } else {
                let trail = if p.ends_with(['\\', '/']) { "\\" } else { "" };
                let last = p.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or("");
                let last = if last.ends_with(':') { "" } else { last };
                out.push_str(&format!("…\\{last}{trail}"));
                if !shortened.iter().any(|x| x == p) {
                    shortened.push(p.to_string());
                }
            }
            i += end.max(1);
            continue;
        }
        let c = t[i..].chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    for (i, (_, path)) in pics.iter().enumerate() {
        out = out.replacen(&format!("\u{E000}{i}\u{E001}"), path, 1);
    }
    out
}

/// What in a text for GitHub still points at this PC or at the person who asked: absolute paths left after
/// `depersonalize`, and "the user" / "usual routine" (fine only when "the user" means any user of the program).
pub fn personal_hits(text: &str, repo: Option<&Repo>) -> Vec<String> {
    let mut paths = Vec::new();
    let mapped = depersonalize(text, repo, &mut paths);
    let mut hits: Vec<String> = paths.into_iter().map(|p| format!("a path from this PC: {p}")).collect();
    let lower = mapped.to_lowercase();
    for ph in ["the user", "usual routine"] {
        let found = lower.match_indices(ph).any(|(i, _)| {
            let before_ok = i == 0 || !lower[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric());
            let after = lower[i + ph.len()..].chars().next();
            before_ok && !after.is_some_and(|c| c.is_alphanumeric())
        });
        if found {
            hits.push(format!("\"{ph}\""));
        }
    }
    hits
}

/// A text as Mindoo files it: Screenshots on, the pictures on disk attached ((path, alt), paths from `folder`) and
/// the others taken out; off, every picture taken out (and the "(omitted from GitHub)" lines); then `depersonalize`.
fn for_github(text: &str, folder: Option<&Path>, screenshots: bool, repo: Option<&Repo>, shortened: &mut Vec<String>) -> (String, Vec<(String, String)>) {
    let mut attach: Vec<(String, String)> = Vec::new();
    let mut missing: Vec<(String, String)> = Vec::new();
    for (alt, p) in images(text) {
        let file = folder.map(|f| f.join(p.replace('/', "\\"))).unwrap_or_else(|| PathBuf::from(&p));
        if screenshots && file.is_file() {
            if !attach.iter().any(|(x, _)| *x == p) {
                attach.push((p, alt));
            }
        } else {
            missing.push((alt, p));
        }
    }
    let body = if screenshots { without_pictures(text, Some(&missing)) } else { without_pictures(text, None) };
    (depersonalize(&body, repo, shortened), attach)
}

// --- the wording (prompts\recodoo-github.md) ----------------------------------------------------------------

fn templates() -> String {
    let t = std::fs::read_to_string(config::prompts().join("recodoo-github.md")).unwrap_or_default();
    format!("\n{}", t.replace("\r\n", "\n"))
}

/// A section as one line (the ones put inside a sentence or a list item).
fn oneline(t: String) -> String {
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A "=== key" section of recodoo-github.md, its {{NAME}} placeholders filled.
pub fn tpl(all: &str, key: &str, vals: &[(&str, &str)]) -> String {
    let mut t = all
        .split("\n=== ")
        .skip(1)
        .find_map(|sec| {
            let (head, body) = sec.split_once('\n')?;
            (head.trim() == key).then(|| body.trim().to_string())
        })
        .unwrap_or_default();
    for (k, v) in vals {
        t = t.replace(&format!("{{{{{k}}}}}"), v);
    }
    t
}

fn mindoo_exe() -> String {
    std::env::current_exe()
        .ok()
        .filter(|p| p.exists() && win::file_name(p).eq_ignore_ascii_case("mindoo.exe") && !p.display().to_string().contains(r"\target\"))
        .unwrap_or_else(|| config::root().join(r"bin\mindoo.exe"))
        .display()
        .to_string()
}

// --- AI1's part ---------------------------------------------------------------------------------------------

/// The GitHub part of AI1's prompt ({{GITHUB}} in recodoo-ai1.md): "" unless the session has Issues on or a branch
/// chosen in the menu, and a project of its pairs (any, for AUTO) has a repository. Writes the open issues to
/// open-issues.md in the session folder (Issues on).
pub fn ai1_text(info: &Value, raw: &Path) -> String {
    let issues = info["issues"].as_bool().unwrap_or(false);
    let ts = targets::of(info);
    let suggestions = info["suggestions"].as_bool().unwrap_or(false);
    if !issues && ts.iter().all(|t| t.pick() == Pick::Auto) {
        return String::new();
    }
    let mut rs: Vec<Repo> = Vec::new();
    // The selected projects are only suggestions: their repositories first, then all others.
    let others = if suggestions { repos() } else { vec![] };
    for r in ts.iter().flat_map(|t| repos_of(&t.project)).chain(others) {
        if !rs.contains(&r) {
            rs.push(r);
        }
    }
    if rs.is_empty() {
        return String::new();
    }
    let all = templates();
    let snap = snapshot_of(raw);
    let mut lines = Vec::new();
    let mut open = String::new();
    // GitHub is asked about all of them at once: with every project to choose from, there can be many.
    let ask = |r: &Repo| (issues && r.files_issues()).then(|| (visibility(&r.slug), open_issues(&r.slug)));
    let asked: Vec<_> = std::thread::scope(|s| rs.iter().map(|r| s.spawn(move || ask(r))).collect::<Vec<_>>().into_iter().map(|t| t.join().ok().flatten()).collect());
    for (r, known) in rs.iter().zip(asked) {
        let s = snap_repo(&snap, &r.slug);
        let mut l = format!("- `{}` (project {})", r.slug, if r.project.is_empty() { "?" } else { &r.project });
        if let Some(p) = &r.path {
            l.push_str(&format!(", checked out in `{}`", p.display()));
        }
        if let Some(s) = s.filter(|s| s["branch"].is_string()) {
            let dirty = s["dirty"].as_u64().unwrap_or(0);
            l.push_str(&format!(
                ", on branch `{}`{} when the session began; default branch `{}`",
                s["branch"].as_str().unwrap_or(""),
                if dirty > 0 { format!(" ({dirty} files changed, not committed)") } else { String::new() },
                s["default"].as_str().unwrap_or("main")
            ));
        }
        if let Some((seen_by, list)) = known {
            if let Ok(v) = seen_by {
                l.push_str(&format!("; {}", v.to_lowercase()));
            }
            match list {
                Ok(list) => {
                    open.push_str(&format!("## {} ({} open)\n\n", r.slug, list.len()));
                    for (n, t, labels) in list {
                        let lb = if labels.is_empty() { String::new() } else { format!(" [{}]", labels.join(", ")) };
                        open.push_str(&format!("- #{n} {t}{lb}\n"));
                    }
                    open.push('\n');
                }
                Err(e) => open.push_str(&format!("## {}\n\n(could not be read: {})\n\n", r.slug, util::cut(&e, 200))),
            }
        } else if issues {
            l.push_str("; no issues are filed here (the user's settings)");
        }
        lines.push(l);
    }
    let branch = ai1_branches(&all, &ts, suggestions);
    let issues_text = if issues {
        let f = raw.join("open-issues.md");
        let _ = std::fs::write(&f, format!("# Open issues (read {})\n\n{open}", util::local().stamp()));
        let shots = if info["screenshots"].as_bool().unwrap_or(false) {
            " and the screenshots under it"
        } else {
            " without its screenshots (Screenshots is off: they stay on disk, so the text says what they show)"
        };
        let mut t = tpl(&all, "ai1-issues", &[("OPEN_ISSUES", &f.display().to_string()), ("SCREENSHOTS", shots), ("PRIORITY", chosen_priority(&info["priority"]))]);
        for (also, key) in [(ts.len() > 1 || suggestions, "ai1-issues-several"), (info["file_only"].as_bool().unwrap_or(false), "ai1-issues-file-only")] {
            if also {
                t += &format!("\n{}", tpl(&all, key, &[]));
            }
        }
        t
    } else {
        String::new()
    };
    let entries = tpl(&all, if suggestions { "ai1-entries-suggested" } else if ts.len() > 1 { "ai1-entries-several" } else { "ai1-entries-one" }, &[]);
    tpl(&all, "ai1", &[("REPOS", &lines.join("\n")), ("BRANCH", &branch), ("ISSUES", &issues_text), ("ENTRIES", &oneline(entries))])
}

/// What AI1 is told about the branch, or about each pair's. `more`: it can add projects of its own to them.
fn ai1_branches(all: &str, ts: &[Target], more: bool) -> String {
    let auto = || tpl(all, "ai1-branch-auto", &[]);
    let new = || tpl(all, "ai1-branch-new", &[]);
    if let ([t], false) = (ts, more) {
        return match t.pick() {
            Pick::Auto => auto(),
            Pick::New => new(),
            Pick::Branch { repo, name } => tpl(all, "ai1-branch-pick", &[("REPO", &repo), ("NAME", &name)]),
        };
    }
    let picks: Vec<Pick> = ts.iter().map(|t| t.pick()).collect();
    let mut lines = Vec::new();
    for (i, (t, p)) in ts.iter().zip(&picks).enumerate() {
        let project = if t.auto_project() { "the project you choose".to_string() } else { format!("`{}`", t.project) };
        let what = match p {
            Pick::Auto => "AUTO, left to you".to_string(),
            Pick::New => "a new branch, which you name".into(),
            Pick::Branch { repo, name } => format!("`{name}` of `{repo}`, chosen by the user (nothing to decide)"),
        };
        lines.push(format!("{}. {project}: {what}", i + 1));
    }
    let mut out = vec![tpl(all, "ai1-branch-several", &[("PAIRS", &lines.join("\n"))])];
    if more {
        out.push(tpl(all, "ai1-branch-others", &[]));
    }
    if more || picks.contains(&Pick::Auto) {
        out.push(format!("For AUTO: {}", tpl(all, "ai1-branch-auto-rule", &[])));
    }
    if picks.contains(&Pick::New) {
        out.push(format!("For a new branch: {}", tpl(all, "ai1-branch-new-rule", &[])));
    }
    out.join("\n\n")
}

// --- after the recodoo's folder is made ---------------------------------------------------------------------

/// Some of a finished recodoo's issues wait until the user has read them.
pub fn waits_for_review(meta: &Value) -> bool {
    gh_repos(&meta["github"]).iter().any(|g| g["status"] == "review")
}

const MARK_START: &str = "<!-- mindoo:github -->";
const MARK_END: &str = "<!-- /mindoo:github -->";

/// The repository a recodoo is about: the branch's (chosen in the menu), else AI1's, else the project's (the one
/// whose checkout holds the recodoo's cwd, else the first).
fn which_repo(project: &str, pick: &Pick, ai1: &Value, cwd: &str) -> Option<Repo> {
    if let Pick::Branch { repo, .. } = pick {
        if let Some(r) = find(repo) {
            return Some(r);
        }
    }
    let rs = repos_of(project);
    if let Some(s) = ai1["repo"].as_str() {
        if let Some(r) = rs.iter().find(|r| r.slug.eq_ignore_ascii_case(s.trim())) {
            return Some(r.clone());
        }
    }
    let cwd = cwd.to_lowercase();
    rs.iter()
        .filter(|r| r.path.as_ref().is_some_and(|p| cwd.starts_with(&p.display().to_string().to_lowercase())))
        .max_by_key(|r| r.path.as_ref().map(|p| p.as_os_str().len()).unwrap_or(0))
        .or(rs.first())
        .cloned()
}

/// The recodoo's repository entries (_.recodoo `"github"`): `repos`, or the one entry of a recodoo from before
/// 2026-12-25 (and of an AI1 that wrote just one).
pub fn gh_repos(github: &Value) -> Vec<Value> {
    match github["repos"].as_array() {
        Some(a) => a.clone(),
        None if github.as_object().is_some_and(|o| !o.is_empty()) => vec![github.clone()],
        None => Vec::new(),
    }
}

fn set_gh_repos(meta: &mut Value, list: Vec<Value>) {
    meta["github"] = json!({"repos": list});
}

/// Which of AI1's entries goes with which pair (Null: none): the pairs with a chosen branch first (an entry naming
/// it, else one that names none, else any of that repository), then the others, each the next entry of a repository
/// of its project. Also the entries that go with no pair.
fn match_entries(ts: &[Target], entries: &[Value]) -> (Vec<Value>, Vec<Value>) {
    let slug = |e: &Value| e["repo"].as_str().unwrap_or("").trim().to_string();
    if let ([t], [e]) = (ts, entries) {
        // One pair, one entry: they belong together, also when AI1 misspelt the repository or left it out. But not when it is the
        // one of another project: its issues would be filed here, where they don't belong.
        let elsewhere = find(&slug(e)).is_some_and(|r| match t.pick() {
            Pick::Branch { repo, .. } => !r.slug.eq_ignore_ascii_case(&repo),
            _ => !r.project.eq_ignore_ascii_case(&t.project),
        });
        return if elsewhere { (vec![Value::Null], vec![e.clone()]) } else { (vec![e.clone()], Vec::new()) };
    }
    let fits = |t: &Target, e: &Value| match t.pick() {
        Pick::Branch { repo, .. } => slug(e).eq_ignore_ascii_case(&repo),
        _ => repos_of(&t.project).iter().any(|r| r.slug.eq_ignore_ascii_case(&slug(e))),
    };
    let named = |e: &Value| e["branch"].as_str().unwrap_or("").trim().to_string();
    let mut out = vec![Value::Null; ts.len()];
    let mut left: Vec<Option<&Value>> = entries.iter().map(Some).collect();
    for pass in 0..4 {
        for (i, t) in ts.iter().enumerate() {
            let chosen = if let Pick::Branch { name, .. } = t.pick() { Some(name) } else { None };
            if !out[i].is_null() || chosen.is_some() != (pass < 3) {
                continue;
            }
            let ok = |e: &Value| {
                fits(t, e)
                    && match pass {
                        0 => Some(named(e)) == chosen,
                        1 => named(e).is_empty(),
                        _ => true,
                    }
            };
            if let Some(k) = left.iter().position(|e| e.is_some_and(ok)) {
                out[i] = left[k].take().unwrap().clone();
            }
        }
    }
    (out, left.into_iter().flatten().cloned().collect())
}

/// The text after "Branch to work on:", the branch it names, and that name again when the branch is to be made.
fn branch_line(all: &str, pick: &Pick, ai1_branch: &str, co: &Checkout, recodoo_name: &str) -> (String, String, Option<String>) {
    let default = if co.default.is_empty() { "main".to_string() } else { co.default.clone() };
    let slugged = |s: &str| crate::process::slug(s);
    // (text, the new branch's name when one is to be made)
    let (text, target, new) = match pick {
        Pick::Branch { name, .. } if *name == default => {
            (tpl(all, "branch-pick-default", &[("NAME", name)]), name.clone(), None)
        }
        Pick::Branch { name, .. } => (tpl(all, "branch-pick", &[("NAME", name)]), name.clone(), None),
        Pick::New => {
            let n = ai1_branch.strip_prefix("new:").map(slugged).filter(|s| !s.is_empty()).unwrap_or_else(|| slugged(recodoo_name));
            (tpl(all, "branch-new", &[("NAME", &n), ("DEFAULT", &default)]), n.clone(), Some(n))
        }
        Pick::Auto => {
            let a = ai1_branch.trim();
            if let Some(n) = a.strip_prefix("new:").map(slugged).filter(|s| !s.is_empty()) {
                (tpl(all, "branch-auto-new", &[("NAME", &n), ("DEFAULT", &default)]), n.clone(), Some(n))
            } else if a.is_empty() || a == "current" || a == co.branch {
                if co.branch == default || co.branch.is_empty() || co.branch == "HEAD" {
                    // never the default branch unless the user picks it
                    let n = slugged(recodoo_name);
                    (tpl(all, "branch-auto-new", &[("NAME", &n), ("DEFAULT", &default)]), n.clone(), Some(n))
                } else {
                    (tpl(all, "branch-auto-current", &[("NAME", &co.branch)]), co.branch.clone(), None)
                }
            } else if a == default {
                let n = slugged(recodoo_name);
                (tpl(all, "branch-auto-new", &[("NAME", &n), ("DEFAULT", &default)]), n.clone(), Some(n))
            } else {
                (tpl(all, "branch-auto-pick", &[("NAME", a)]), a.to_string(), None)
            }
        }
    };
    let mut text = oneline(text);
    if target != co.branch && !co.branch.is_empty() {
        text.push(' ');
        text.push_str(&oneline(tpl(all, "branch-switch", &[("CHECKED_OUT", &co.branch), ("DEFAULT", &default)])));
    }
    (text, target, new)
}

/// The requests tracked as issues in one repository (an entry of _.recodoo "github" "repos").
fn issue_entries(g: &Value) -> Vec<Value> {
    g["issues"].as_array().cloned().unwrap_or_default()
}

fn kind_of(v: &Value) -> String {
    match v["type"].as_str().unwrap_or("").trim().to_lowercase().as_str() {
        "bug" => "Bug",
        "feature" | "enhancement" => "Feature",
        "task" => "Task",
        _ => "",
    }
    .into()
}

/// The recodoo's title: _.recodoo's, else the parent issue's heading (GitHub layout), else recodoo.md's first
/// heading.
fn recodoo_title(md: &str, meta: &Value) -> String {
    let num = meta["recodoo"].as_u64().unwrap_or(0);
    meta["title"]
        .as_str()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .or_else(|| layout(md).map(|l| l.parent_title).filter(|t| !t.is_empty()))
        .or_else(|| Some(intro(md).0).filter(|t| !t.is_empty()))
        .unwrap_or_else(|| format!("Recodoo {num:05}"))
}

/// The recodoo's screenshots go to GitHub with its issues (the menu's Screenshots button; a recodoo from before the
/// button: yes, as then).
fn screenshots_on(g: &Value) -> bool {
    g["screenshots"].as_bool().unwrap_or(true)
}

/// The priority chosen for the recodoo in the menu (one from before that: the usual one).
fn chosen_priority(v: &Value) -> &'static str {
    v.as_str().and_then(triage::priority).unwrap_or_else(triage::usual)
}

/// What a new issue of a recodoo gets: the priority that AI1 gave it, else the recodoo's, and whether it is to be done now or
/// some day. A status that says more is for who works on it. `filed`: the recodoo's issues are only filed.
fn sorted(e: &Value, g: &Value, filed: bool) -> (&'static str, &'static str) {
    let p = e["priority"].as_str().and_then(triage::priority).unwrap_or_else(|| chosen_priority(&g["priority"]));
    let later = filed || e["later"].as_bool().unwrap_or(false);
    let s = e["status"].as_str().and_then(triage::status).filter(|s| [triage::TODO, triage::BACKLOG].contains(s));
    (p, s.unwrap_or(if later { triage::BACKLOG } else { triage::TODO }))
}

/// The parent of a recodoo's issues is as important as the most important of them.
fn sorted_parent(entries: &[Value], g: &Value, filed: bool) -> (&'static str, &'static str) {
    let all: Vec<_> = entries.iter().filter(|e| e["existing"].is_null()).map(|e| sorted(e, g, filed)).collect();
    let p = all.iter().map(|x| x.0).min_by_key(|p| triage::rank(Some(p))).unwrap_or_else(|| chosen_priority(&g["priority"]));
    (p, if all.iter().any(|x| x.1 == triage::TODO) { triage::TODO } else { triage::BACKLOG })
}

/// What a recodoo's issues share, when no parent issue holds it: the Summary and the parent section (GitHub layout),
/// or the intro and the Context (classic).
fn shared_context(md: &str) -> String {
    match layout(md) {
        Some(l) => [l.summary, l.parent].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n"),
        None => {
            let (_, intro_text) = intro(md);
            let context = section(md, "Context");
            [intro_text, if context.is_empty() { context } else { format!("## Context\n\n{context}") }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n")
        }
    }
}

/// The footer line of a recodoo's issues.
fn made_by(meta: &Value) -> String {
    let ai1 = &meta["ai1"];
    format!(
        "Filed by Mindoo from recodoo {:05}: a recorded session (voice, screen and actions) written up by AI1 ({}, {})",
        meta["recodoo"].as_u64().unwrap_or(0),
        ai1["model"].as_str().unwrap_or("?"),
        ai1["effort"].as_str().unwrap_or("?")
    )
}

/// The drafts of a recodoo's issues in one repository (`g`, its entry). `with_context`: no parent issue holds them, so
/// each one carries what they share, folded. Absolute paths shortened on the way go to `shortened`.
fn recodoo_drafts(folder: &Path, meta: &Value, g: &Value, with_context: bool, shortened: &mut Vec<String>) -> Vec<(Value, Draft)> {
    let md = std::fs::read_to_string(folder.join(meta["file"].as_str().unwrap_or(""))).unwrap_or_default();
    let reqs = requests(&md);
    let heads: BTreeMap<u32, String> = layout(&md).map(|l| l.requests.into_iter().map(|(n, (t, _))| (n, t)).collect()).unwrap_or_default();
    let title = recodoo_title(&md, meta);
    let entries = issue_entries(g);
    let num = meta["recodoo"].as_u64().unwrap_or(0);
    let repo = g["repo"].as_str().and_then(find);
    let path = g["path"].as_str().map(PathBuf::from);
    let env = environment(path.as_deref(), None);
    let label = config::setting("github/label");
    let labels: Vec<String> = if label.is_empty() { vec![] } else { vec![label] };
    let shots = screenshots_on(g);
    let total = reqs.len();
    let made_by = made_by(meta);
    let context = shared_context(&md);
    let context_block = if with_context && !context.is_empty() { format!("<details><summary>Context</summary>\n\n{context}\n\n</details>\n\n") } else { String::new() };
    let mut out = Vec::new();
    for e in entries {
        let Some(r) = e["request"].as_u64() else { continue };
        let text = reqs.get(&(r as u32)).cloned().unwrap_or_default();
        if text.is_empty() {
            continue;
        }
        let existing = e["existing"].as_u64();
        let body = if existing.is_some() {
            format!("Mentioned again in recodoo {num:05}, \"{title}\" (request {r}):\n\n{text}\n\n---\n<sub>{made_by}.</sub>\n\n{env}\n")
        } else {
            let later = if e["later"].as_bool().unwrap_or(false) { "Filed for later: not part of the session's own work.\n\n" } else { "" };
            format!("{text}\n\n---\n{later}<sub>{made_by}. Request {r} of {total}.</sub>\n\n{context_block}{env}\n")
        };
        let (body, attach) = for_github(&body, Some(folder), shots, repo.as_ref(), shortened);
        let title_i = e["title"]
            .as_str()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .or_else(|| heads.get(&(r as u32)).cloned().filter(|t| !t.is_empty()))
            .unwrap_or_else(|| util::cut(text.lines().next().unwrap_or(""), 70));
        let title_i = depersonalize(&title_i, repo.as_ref(), shortened);
        out.push((e.clone(), Draft { title: title_i, kind: kind_of(&e), body, attach, labels: labels.clone(), existing, parent: None }));
    }
    out
}

/// The parent issue's draft (the Summary and the parent section; classic: the intro and the Context), when the
/// recodoo files at least github/parent-min new ones in the repository of `g`.
fn parent_draft(folder: &Path, meta: &Value, g: &Value, new_ones: usize, shortened: &mut Vec<String>) -> Option<Draft> {
    let min = config::setting_num("github/parent-min");
    if min <= 0.0 || (new_ones as f64) < min {
        return None;
    }
    let md = std::fs::read_to_string(folder.join(meta["file"].as_str().unwrap_or(""))).unwrap_or_default();
    let title = recodoo_title(&md, meta);
    let num = meta["recodoo"].as_u64().unwrap_or(0);
    let repo = g["repo"].as_str().and_then(find);
    let path = g["path"].as_str().map(PathBuf::from);
    let label = config::setting("github/label");
    let body = format!(
        "{}\n\n---\n<sub>Filed by Mindoo from recodoo {num:05} (a recorded session written up by AI1); its tracked requests are this issue's sub-issues.</sub>\n\n{}\n",
        shared_context(&md),
        environment(path.as_deref(), None)
    );
    let (body, attach) = for_github(&body, Some(folder), screenshots_on(g), repo.as_ref(), shortened);
    let title = depersonalize(&title, repo.as_ref(), shortened);
    Some(Draft { title, kind: "Task".into(), body, attach, labels: if label.is_empty() { vec![] } else { vec![label] }, existing: None, parent: None })
}

/// The new issues among a recodoo's drafts (not filed, not comments).
fn new_count(drafts: &[(Value, Draft)]) -> usize {
    drafts.iter().filter(|(e, _)| e["existing"].is_null() && e["number"].is_null()).count()
}

/// Files a recodoo's drafts not filed yet, in each of its repositories: Ok(lines to print).
pub fn post_recodoo(folder: &Path) -> Result<Vec<String>, String> {
    let meta = files::recodoo(folder).ok_or("no _.recodoo")?;
    let gs = gh_repos(&meta["github"]);
    if !gs.iter().any(|g| g["repo"].is_string()) {
        return Err("this recodoo has no repository (_.recodoo github)".into());
    }
    let (mut lines, mut failed) = (Vec::new(), Vec::new());
    for (i, g) in gs.iter().enumerate() {
        // without requests to file: only asked for when it is the only one
        if g["repo"].is_string() && (gs.len() == 1 || !issue_entries(g).is_empty()) {
            match post_repo(folder, i) {
                Ok(l) => lines.extend(l),
                Err(e) => failed.push(if gs.len() == 1 { e } else { format!("{}: {e}", g["repo"].as_str().unwrap_or("")) }),
            }
        }
    }
    link_branches(folder);
    if failed.is_empty() { Ok(lines) } else { Err(failed.join("; ")) }
}

/// The same for one of its repositories, the `i`-th entry of _.recodoo "github" (its "issues" get their numbers).
fn post_repo(folder: &Path, i: usize) -> Result<Vec<String>, String> {
    let mut meta = files::recodoo(folder).ok_or("no _.recodoo")?;
    let mut all = gh_repos(&meta["github"]);
    let mut g = all.get(i).cloned().ok_or("no such repository entry")?;
    let slug = g["repo"].as_str().ok_or("this recodoo has no repository (_.recodoo github)")?.to_string();
    let mut shortened = Vec::new();
    let new_ones = new_count(&recodoo_drafts(folder, &meta, &g, false, &mut Vec::new()));
    let label = config::setting("github/label");
    ensure_label(&slug, &label);
    let mut lines = Vec::new();
    let only_filed = meta["file_only"].as_bool().unwrap_or(false);
    let mut sets: Vec<Set> = Vec::new();
    let mut parent = g["parent"]["number"].as_u64();
    if parent.is_none() {
        if let Some(d) = parent_draft(folder, &meta, &g, new_ones, &mut shortened) {
            let (n, url) = file(&slug, &d, Some(folder))?;
            let (p, s) = sorted_parent(&issue_entries(&g), &g, only_filed);
            sets.push(Set { number: n, priority: Some(p), status: Some(s) });
            g["parent"] = json!({"number": n, "url": url, "title": d.title, "priority": p});
            lines.push(format!("issue: #{n} {url} (the recodoo, parent of the ones below)"));
            parent = Some(n);
            pause();
        }
    }
    let drafts = recodoo_drafts(folder, &meta, &g, parent.is_none(), &mut shortened);
    let mut failed = Vec::new();
    let mut posted: Vec<Value> = Vec::new();
    for (e, mut d) in drafts {
        if e["number"].is_u64() || e["comment"].is_string() {
            posted.push(e);
            continue;
        }
        if d.existing.is_none() {
            d.parent = parent;
        }
        let r = e["request"].as_u64().unwrap_or(0);
        let mut e2 = e.clone();
        match file(&slug, &d, Some(folder)) {
            Ok((n, url)) => {
                if d.existing.is_some() {
                    // Only what was said about it now: it has been sorted before.
                    sets.push(Set { number: n, priority: e["priority"].as_str().and_then(triage::priority), status: None });
                    e2["comment"] = url.clone().into();
                    lines.push(format!("issue: #{n} commented {url} (request {r}, already open)"));
                } else {
                    e2["number"] = n.into();
                    e2["url"] = url.clone().into();
                    let (p, s) = sorted(&e, &g, only_filed);
                    sets.push(Set { number: n, priority: Some(p), status: Some(s) });
                    e2["priority"] = p.into();
                    let later = if e["later"].as_bool().unwrap_or(false) { ", for later" } else { "" };
                    lines.push(format!("issue: #{n} {url} (request {r}, {}{later})", p.to_lowercase()));
                }
            }
            Err(why) => {
                e2["error"] = util::cut(&why, 300).into();
                failed.push(format!("request {r}: {}", util::cut(&why, 160)));
            }
        }
        posted.push(e2);
        pause();
    }
    // All at once: they are filed, whatever comes of this.
    for w in triage::set(&slug, &sets) {
        util::log(&format!("github: {w}"));
        lines.push(format!("issue-note: {w}"));
    }
    // keep the ones drafts left out (a request with no text) as they were
    for e in issue_entries(&g) {
        if !posted.iter().any(|p| p["request"] == e["request"]) {
            posted.push(e);
        }
    }
    g["issues"] = posted.into();
    g["status"] = if failed.is_empty() { "filed" } else { "failed" }.into();
    if !shortened.is_empty() {
        g["shortened"] = shortened.into();
    }
    all[i] = g;
    set_gh_repos(&mut meta, all);
    let _ = files::set_recodoo(folder, &meta);
    write_section(folder, &meta);
    if failed.is_empty() { Ok(lines) } else { Err(format!("{} (filed: {})", failed.join("; "), lines.len())) }
}

/// issues.md: the drafts as they would be filed, for the user to read first. `gs`: the repositories' entries to show.
fn write_drafts_md(folder: &Path, meta: &Value, gs: &[Value]) -> PathBuf {
    let slugs: Vec<&str> = gs.iter().filter_map(|g| g["repo"].as_str()).collect();
    let mut t = format!("# Issues to file in {}\n\nDrafted by Mindoo from this recodoo; not filed yet. To file them as they are: `post-issues.cmd`, or `mindoo.exe gh post-recodoo \"{}\"`. Change them in _.recodoo (`github`, each repository's `issues`, with their `priority` and `status`) and the recodoo's requests first if needed.\n\n", slugs.join(" and "), folder.display());
    let mut sh = Vec::new();
    for g in gs {
        if gs.len() > 1 {
            t.push_str(&format!("# In {}\n\n", g["repo"].as_str().unwrap_or("?")));
        }
        let new_ones = new_count(&recodoo_drafts(folder, meta, g, false, &mut sh));
        let parent = parent_draft(folder, meta, g, new_ones, &mut sh);
        let has_parent = parent.is_some() || g["parent"]["number"].is_u64();
        let filed = meta["file_only"].as_bool().unwrap_or(false);
        if let Some(p) = &parent {
            let (pr, s) = sorted_parent(&issue_entries(g), g, filed);
            t.push_str(&format!("## Parent: {}\n\nPriority: {pr}. Status: {s}.\n\n{}\n\n", p.title, p.body));
        }
        for (e, d) in recodoo_drafts(folder, meta, g, !has_parent, &mut sh) {
            let what = match d.existing {
                Some(n) => format!("Comment on #{n}"),
                None => format!("{} · {}", d.title, if d.kind.is_empty() { "issue" } else { &d.kind }),
            };
            let (pr, s) = sorted(&e, g, filed);
            let how = if d.existing.is_none() { format!("Priority: {pr}. Status: {s}.\n\n") } else { String::new() };
            t.push_str(&format!("## Request {}: {what}\n\n{how}{}\n\n", e["request"], d.body));
        }
    }
    if !sh.is_empty() {
        t.push_str(&format!("---\n\nPaths from this PC shortened to their last part: {}\n", sh.iter().map(|p| format!("`{p}`")).collect::<Vec<_>>().join(", ")));
    }
    let p = folder.join("issues.md");
    let _ = std::fs::write(&p, t);
    let _ = std::fs::write(
        folder.join("post-issues.cmd"),
        format!("@echo off\r\nrem Files this recodoo's issues (see issues.md).\r\n\"{}\" gh post-recodoo \"%~dp0.\" | more\r\npause\r\n", mindoo_exe()),
    );
    p
}

/// Where Mindoo's GitHub section goes in a recodoo.md that has none yet: at the end of the Personal Setup part (GitHub
/// layout: just before "# GitHub Content"), else before the raw stream's line at the end.
fn section_at(md: &str) -> usize {
    let mut fence: Option<&str> = None;
    let mut pos = 0;
    if layout(md).is_some() {
        for l in md.split_inclusive('\n') {
            let t = l.trim_start();
            if let Some(f) = fence {
                if t.starts_with(f) {
                    fence = None;
                }
            } else if let Some(f) = ["```", "~~~"].into_iter().find(|f| t.starts_with(f)) {
                fence = Some(f);
            } else if l.starts_with("# ") && l[2..].trim().to_ascii_lowercase().starts_with("github content") {
                return pos;
            }
            pos += l.len();
        }
    }
    md.find("\n\n---\n\nRaw stream").or_else(|| md.find("\r\n\r\n---\r\n\r\nRaw stream")).unwrap_or(md.len())
}

/// The recodoo's "GitHub" section, made again from _.recodoo "github" (between its markers).
fn write_section(folder: &Path, meta: &Value) {
    let mdp = folder.join(meta["file"].as_str().unwrap_or(""));
    let Ok(md) = std::fs::read_to_string(&mdp) else { return };
    let text = section_text(folder, meta);
    let md = if let (Some(a), Some(b)) = (md.find(MARK_START), md.find(MARK_END)) {
        format!("{}{}{}", &md[..a], text, &md[b + MARK_END.len()..])
    } else {
        let at = section_at(&md);
        let before = md[..at].trim_end();
        let after = &md[at..];
        if after.starts_with('#') {
            format!("{before}\n\n{text}\n\n{after}")
        } else {
            format!("{before}\n\n{text}{after}")
        }
    };
    let _ = std::fs::write(&mdp, md);
}

fn section_text(folder: &Path, meta: &Value) -> String {
    let all = templates();
    let gs = gh_repos(&meta["github"]);
    let mut parts = Vec::new();
    if gs.len() > 1 {
        let slugs: HashSet<String> = gs.iter().map(|g| g["repo"].as_str().unwrap_or("").to_lowercase()).collect();
        parts.push(tpl(&all, "recodoo-several", &[]) + &if slugs.len() < gs.len() { format!(" {}", tpl(&all, "recodoo-same-repo", &[])) } else { String::new() });
    }
    for g in &gs {
        let text = repo_section(&all, folder, g);
        parts.push(if gs.len() > 1 {
            let head = format!("### {} (`{}`)", g["project"].as_str().unwrap_or("?"), g["work_branch"].as_str().unwrap_or("?"));
            text.replacen("## GitHub", &head, 1)
        } else {
            text
        });
    }
    format!("{MARK_START}\n{}\n{MARK_END}", parts.join("\n\n"))
}

/// The part of the "GitHub" section about one repository (`g`, its entry).
fn repo_section(all: &str, folder: &Path, g: &Value) -> String {
    let slug = g["repo"].as_str().unwrap_or("");
    let path = g["path"].as_str().unwrap_or("");
    let exe = mindoo_exe();
    let mut out = vec![tpl(
        all,
        "recodoo",
        &[
            ("REPO", slug),
            ("PATH", if path.is_empty() { "(no checkout on this PC)" } else { path }),
            ("CHECKED_OUT", g["checked_out"].as_str().unwrap_or("?")),
            ("DIRTY", &match g["dirty"].as_u64().unwrap_or(0) {
                0 => String::new(),
                1 => ", 1 file changed and not committed".into(),
                n => format!(", {n} files changed and not committed"),
            }),
            ("DEFAULT", g["default"].as_str().unwrap_or("main")),
            ("BRANCH", g["branch_text"].as_str().unwrap_or("")),
        ],
    )];
    let issues = g["issues"].as_array().cloned().unwrap_or_default();
    let done = ["issues-start", "issues-done"].map(|k| tpl(all, k, &[("MINDOO", &exe), ("REPO", slug), ("PATH", path)])).join("\n");
    match g["status"].as_str().unwrap_or("") {
        "filed" | "failed" => {
            let mut list = Vec::new();
            if let Some(p) = g["parent"]["number"].as_u64() {
                let how = g["parent"]["priority"].as_str().map(|p| format!(", {}", p.to_lowercase())).unwrap_or_default();
                list.push(format!("  - #{p} {} (the parent: this recodoo{how}) {}", g["parent"]["title"].as_str().unwrap_or(""), g["parent"]["url"].as_str().unwrap_or("")));
            }
            for e in &issues {
                let r = e["request"].as_u64().unwrap_or(0);
                if let Some(n) = e["number"].as_u64() {
                    let later = if e["later"].as_bool().unwrap_or(false) { ", filed for later: don't carry it out now" } else { "" };
                    let how = e["priority"].as_str().map(|p| format!(", {}", p.to_lowercase())).unwrap_or_default();
                    list.push(format!("  - #{n} {} (request {r}{how}{later}) {}", e["title"].as_str().unwrap_or(""), e["url"].as_str().unwrap_or("")));
                } else if let (Some(n), Some(c)) = (e["existing"].as_u64(), e["comment"].as_str()) {
                    list.push(format!("  - #{n} (request {r}: already open; the request was added to it as a comment) {c}"));
                } else if let Some(err) = e["error"].as_str() {
                    list.push(format!("  - request {r}: not filed ({})", util::cut(err, 120)));
                }
            }
            let with = if screenshots_on(g) { "with their screenshots" } else { "without screenshots: those stay in this file" };
            out.push(tpl(all, "issues-filed", &[("LIST", &list.join("\n")), ("WITH", with)]));
            if g["status"] == "failed" {
                out.push(tpl(all, "issues-failed", &[("MINDOO", &exe), ("FOLDER", &folder.display().to_string())]));
            }
            out.push(done);
        }
        "review" => {
            out.push(tpl(
                all,
                "issues-review",
                &[("WHY", g["review"].as_str().unwrap_or("")), ("DRAFTS", &folder.join("issues.md").display().to_string()), ("MINDOO", &exe), ("FOLDER", &folder.display().to_string())],
            ));
            out.push(done);
        }
        "none" => out.push(tpl(all, "issues-none", &[])),
        _ => {}
    }
    out.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n")
}

/// After the recodoo's folder is made (both stages): each pair's repository and branch go into its _.recodoo
/// ("github") and its GitHub section, and with Issues on the tracked requests are filed (or drafted for the user to
/// read first). `ai1_meta`: AI1's _.recodoo. Returns the lines `process --file` prints (issue: / issues-review:),
/// and a short summary for the notification ("" when nothing was done).
pub fn after_folder(info: &Value, raw: &Path, folder: &Path, ai1_meta: &Value, log: &dyn Fn(&str)) -> (Vec<String>, String) {
    let issues = info["issues"].as_bool().unwrap_or(false);
    if !issues && targets::of(info).iter().all(|t| t.pick() == Pick::Auto) {
        return (vec![], String::new());
    }
    let Some(mut meta) = files::recodoo(folder) else { return (vec![], String::new()) };
    let all = templates();
    let (mut gs, notes) = repo_entries(&all, info, raw, &meta, ai1_meta);
    for n in &notes {
        log(&format!("github: {n}"));
    }
    if gs.is_empty() {
        return (vec![], String::new());
    }
    // What happens to each one's issues: filed now, or drafted for the user to read first
    let mut file_now = Vec::new();
    for (i, g) in gs.iter_mut().enumerate() {
        let Some(repo) = g["repo"].as_str().and_then(find) else { continue };
        if !issues {
            continue;
        }
        if !repo.files_issues() || issue_entries(g).is_empty() {
            g["status"] = if repo.files_issues() { "none" } else { "off" }.into();
            continue;
        }
        if repo.issues == "ask" {
            g["status"] = "review".into();
            g["review"] = "the user's settings ask to see them first".into();
        } else if info["manual_review"].as_bool().unwrap_or(false) {
            g["status"] = "review".into();
            g["review"] = "Manual review is on: the user reads them first".into();
        } else {
            file_now.push(i);
        }
    }
    let review: Vec<usize> = (0..gs.len()).filter(|i| gs[*i]["status"] == "review").collect();
    // Screenshots off: "(omitted from GitHub)" under each picture of the parts that are filed
    if !(file_now.is_empty() && review.is_empty()) && !gs.iter().any(screenshots_on) {
        let mdp = folder.join(meta["file"].as_str().unwrap_or(""));
        if let Ok(md) = std::fs::read_to_string(&mdp) {
            if layout(&md).is_some() {
                let _ = std::fs::write(&mdp, mark_omitted(&md));
            }
        }
    }
    set_gh_repos(&mut meta, gs);
    let _ = files::set_recodoo(folder, &meta);
    let mut lines = Vec::new();
    let mut summary: Vec<String> = Vec::new();
    // Entries whose drafts go into issues.md: the ones to read first, and those that could not be filed
    let mut drafted = review.clone();
    let now = || files::recodoo(folder).unwrap_or_default();
    for i in file_now {
        let slug = gh_repos(&meta["github"])[i]["repo"].as_str().unwrap_or("").to_string();
        match post_repo(folder, i) {
            Ok(l) => {
                log(&format!("github: filed in {slug}: {}", l.join(" | ")));
                if let Some(sh) = gh_repos(&now()["github"]).get(i).and_then(|g| g["shortened"].as_array().cloned()) {
                    log(&format!("github: paths from this PC shortened in what was filed: {}", sh.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", ")));
                }
                summary.push(format!("{} issue(s) filed in {slug}", l.iter().filter(|x| x.starts_with("issue: ")).count()));
                lines.extend(l);
            }
            Err(why) => {
                log(&format!("github: filing failed in {slug}: {why}"));
                lines.push(format!("issues-failed: {} ({slug}: {})", folder.join("issues.md").display(), util::cut(&why, 200)));
                summary.push(format!("filing the issues in {slug} failed ({})", util::cut(&why, 80)));
                drafted.push(i);
            }
        }
    }
    if !drafted.is_empty() {
        let m = now();
        let gs = gh_repos(&m["github"]);
        drafted.sort();
        let p = write_drafts_md(folder, &m, &drafted.iter().filter_map(|i| gs.get(*i).cloned()).collect::<Vec<_>>());
        for i in review {
            let (g, slug) = (&gs[i], gs[i]["repo"].as_str().unwrap_or(""));
            let why = g["review"].as_str().unwrap_or("");
            lines.push(format!("issues-review: {} ({slug}: {why})", p.display()));
            summary.push(format!("{} issue(s) drafted for {slug} (not filed: {why})", issue_entries(g).len()));
            log(&format!("github: drafts for {slug}, not filed ({why})"));
        }
    }
    link_branches(folder);
    summary.extend(notes.into_iter().filter(|n| n.contains("not filed")));
    (lines, summary.join(" · "))
}

/// A new branch is linked to its repository's first issue: the recodoo's GitHub section says how, once there is one.
fn link_branches(folder: &Path) {
    let Some(mut m) = files::recodoo(folder) else { return };
    let all = templates();
    let mut gs = gh_repos(&m["github"]);
    for g in &mut gs {
        let first = issue_entries(g).iter().find_map(|e| e["number"].as_u64());
        let text = g["branch_text"].as_str().unwrap_or("").to_string();
        if let (Some(n), Some(first), false) = (g["new_branch"].as_str().map(String::from), first, text.contains("gh issue develop")) {
            let link = tpl(&all, "branch-link", &[("FIRST", &first.to_string()), ("REPO", g["repo"].as_str().unwrap_or("")), ("NAME", &n), ("DEFAULT", g["default"].as_str().unwrap_or("main"))]);
            g["branch_text"] = format!("{text} {}", oneline(link)).into();
        }
    }
    set_gh_repos(&mut m, gs);
    let _ = files::set_recodoo(folder, &m);
    write_section(folder, &m);
}

/// The repository entries of a recodoo just made (nothing filed yet): for each of its pairs (_.recodoo `targets`)
/// whose project has a repository, that repository, the state of its checkout, the branch to work on and AI1's issues
/// for it. Two pairs that come to the same branch are one entry. Also what there is to say for the log.
fn repo_entries(all: &str, info: &Value, raw: &Path, meta: &Value, ai1_meta: &Value) -> (Vec<Value>, Vec<String>) {
    let ts = targets::of(meta);
    let (matched, left) = match_entries(&ts, &gh_repos(&ai1_meta["github"]));
    let snap = snapshot_of(raw);
    let mut gs: Vec<Value> = Vec::new();
    let mut notes = Vec::new();
    for (t, ai1) in ts.iter().zip(&matched) {
        let pick = t.pick();
        let Some(repo) = which_repo(&t.project, &pick, ai1, meta["cwd"].as_str().unwrap_or("")) else {
            notes.push(format!("no repository for project {} (\"repositories\" in the settings)", t.project));
            continue;
        };
        if ai1.is_null() && pick == Pick::Auto && gs.iter().any(|g| g["repo"] == repo.slug.as_str()) {
            continue; // AI1 has no second branch of that repository for it
        }
        let s = snap_repo(&snap, &repo.slug);
        let co = Checkout {
            branch: s.and_then(|s| s["branch"].as_str()).map(String::from).or_else(|| repo.dir().and_then(checkout).map(|c| c.branch)).unwrap_or_default(),
            head: s.and_then(|s| s["head"].as_str()).unwrap_or("").into(),
            dirty: s.and_then(|s| s["dirty"].as_u64()).unwrap_or(0) as usize,
            default: s.and_then(|s| s["default"].as_str()).map(String::from).or_else(|| repo.dir().map(default_branch)).unwrap_or_else(|| "main".into()),
        };
        let (text, work, new) = branch_line(all, &pick, ai1["branch"].as_str().unwrap_or(""), &co, meta["name"].as_str().unwrap_or("recodoo"));
        if let Some(g) = gs.iter_mut().find(|g| g["repo"] == repo.slug.as_str() && g["work_branch"] == work.as_str()) {
            let mut issues = issue_entries(g);
            issues.extend(issue_entries(ai1));
            g["issues"] = issues.into();
            continue;
        }
        let mut g = json!({
            "project": t.project, "repo": repo.slug, "path": repo.path.as_ref().map(|p| p.display().to_string()), "checked_out": co.branch,
            "dirty": co.dirty, "default": co.default, "pick": t.branch, "ai1_branch": ai1["branch"], "work_branch": work, "branch_text": text,
            "issues_switch": info["issues"].as_bool().unwrap_or(false), "issues": issue_entries(ai1),
            "screenshots": info["screenshots"].as_bool().unwrap_or_else(crate::modes::screenshots_default),
            "priority": chosen_priority(&info["priority"]),
        });
        if let Some(n) = &new {
            g["new_branch"] = n.clone().into();
        }
        gs.push(g);
    }
    for e in left {
        let n = issue_entries(&e).len();
        notes.push(format!("AI1's entry for {} goes with none of the pairs{}", e["repo"].as_str().unwrap_or("?"), if n > 0 { format!("; {n} issue(s) not filed") } else { String::new() }));
    }
    (gs, notes)
}

// --- mindoo gh (the gh-i skill's commands) ------------------------------------------------------------------

fn say(t: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{t}");
    let _ = std::io::stdout().flush();
}

fn arg_val(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

/// The commits on the checkout's branch for `done`: the ones whose message names #n (after `since`, the commit the
/// drafts were filed at, when known); none of those after `since` but a few commits there: those.
fn commits(path: &Path, since: Option<&str>, n: u64) -> Vec<(String, String)> {
    let log = |range: Option<String>| -> Vec<(String, String, String)> {
        let mut a = vec!["log".to_string(), "-n".into(), "200".into(), "--format=%H%x09%s%x09%b%x1e".into()];
        a.extend(range);
        let args: Vec<&str> = a.iter().map(|s| s.as_str()).collect();
        git(path, &args, 20)
            .unwrap_or_default()
            .split('\u{1e}')
            .filter_map(|rec| {
                let mut p = rec.trim().splitn(3, '\t');
                let h = p.next()?.trim().to_string();
                (!h.is_empty()).then(|| (h, p.next().unwrap_or("").to_string(), p.next().unwrap_or("").to_string()))
            })
            .collect()
    };
    let tag = format!("#{n}");
    let names = |m: &str| m.match_indices(&tag).any(|(i, _)| !m[i + tag.len()..].starts_with(|c: char| c.is_ascii_digit()));
    let pick = |v: Vec<(String, String, String)>| -> Vec<(String, String)> { v.into_iter().filter(|(_, s, b)| names(s) || names(b)).map(|(h, s, _)| (h, s)).collect() };
    if let Some(s) = since.filter(|s| !s.is_empty()) {
        let range = log(Some(format!("{s}..HEAD")));
        let named = pick(range.clone());
        if !named.is_empty() {
            return named;
        }
        if !range.is_empty() && range.len() <= 10 {
            return range.into_iter().map(|(h, s, _)| (h, s)).collect();
        }
    }
    pick(log(None))
}

/// The comment `done` leaves: the branch and its commits (linked when they are on GitHub), and the note.
fn done_comment(path: Option<&Path>, slug: &str, since: Option<&str>, n: u64, note: &str) -> String {
    let branch = path.and_then(|p| git(p, &["rev-parse", "--abbrev-ref", "HEAD"], 10)).unwrap_or_default();
    let list = path.map(|p| commits(p, since, n)).unwrap_or_default();
    let mut t = if list.is_empty() {
        format!("Done on branch `{branch}`.")
    } else {
        let mut t = format!("Done on branch `{branch}`:\n");
        for (h, s) in &list {
            let pushed = path.and_then(|p| git(p, &["branch", "-r", "--contains", h], 10)).is_some_and(|o| !o.trim().is_empty());
            let short: String = h.chars().take(7).collect();
            if pushed {
                t.push_str(&format!("- [`{short}`](https://github.com/{slug}/commit/{h}) {s}\n"));
            } else {
                t.push_str(&format!("- `{short}` {s} (not pushed yet)\n"));
            }
        }
        t.trim_end().to_string()
    };
    if !note.trim().is_empty() {
        let repo = Some(Repo { slug: slug.to_string(), project: String::new(), path: path.map(Path::to_path_buf).or_else(|| find(slug).and_then(|r| r.path)), issues: "on".into() });
        t.push_str(&format!("\n\n{}", depersonalize(note.trim(), repo.as_ref(), &mut Vec::new())));
    }
    t
}

/// mindoo gh <command>: see `usage`.
pub fn main(args: &[String]) -> i32 {
    let usage = "mindoo gh repos [--json]                      the user's repositories (of their settings) and their checkouts\n\
                 mindoo gh branches <PROJECT>                   the menu's Branch list for a project\n\
                 mindoo gh issues --repo <owner/name>           its open issues, with their priority and status\n\
                 mindoo gh next [--repo <owner/name>] ...       the issues that can be taken, the next one first (all repositories, or these): open, with a priority, not waiting for another one, and nobody on them\n\
                 mindoo gh start --repo <owner/name> <n> ... [--mine]  an AI starts on them: In progress; exit 6 = somebody else is on one (taken:), or it has no priority\n\
                 mindoo gh set --repo <owner/name> <n> ... [--priority Urgent|High|Medium|Low] [--status Backlog|Todo|\"In progress\"|\"In review\"] [--approved]\n\
                 mindoo gh env [--path <checkout>] [--app <x>]  the environment line put in issues\n\
                 mindoo gh post <drafts.json> [--yes] [--checked]  files the issues of a drafts file (gh-i), numbers written back; exit 5 = a text names this PC's paths or 'the user' (nothing filed)\n\
                 mindoo gh done <drafts.json> [n ...] [--note <text>] [--open | --review [--build <number>] | --worked [--build <number>]]\n\
                 mindoo gh done --repo <owner/name> [--path <checkout>] [--since <sha>] <n> ... [--note <text>] [--open | --review [--build <number>] | --worked [--build <number>]]\n\
                 \x20                                              comments (branch, commits, note) and closes (--review: In review, for somebody to try first; --worked: closes what was In review; --open: only comments)\n\
                 mindoo gh post-recodoo <recodoo folder>         files a recodoo's drafted issues (after the user read issues.md)\n\
                 mindoo gh drafts <recodoo folder>              writes issues.md: what a recodoo's issues look like on GitHub (nothing filed)";
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("");
    let rest = &args[args.len().min(1)..];
    match cmd {
        "repos" => {
            let rs = repos();
            if rest.iter().any(|a| a == "--json") {
                let v: Vec<Value> = rs
                    .iter()
                    .map(|r| {
                        let c = r.dir().and_then(checkout);
                        json!({"repo": r.slug, "project": r.project, "path": r.path.as_ref().map(|p| p.display().to_string()), "issues": r.issues,
                               "branch": c.as_ref().map(|c| c.branch.clone()), "dirty": c.as_ref().map(|c| c.dirty), "default": c.as_ref().map(|c| c.default.clone())})
                    })
                    .collect();
                say(&serde_json::to_string_pretty(&v).unwrap_or_default());
                return 0;
            }
            if rs.is_empty() {
                say(&format!(
                    "no repositories: add them to {}, under \"set\": \"repositories\": [{{\"repository\": \"<owner>/<name>\", \"project\": \"<PROJECT>\", \"folder\": \"<checkout>\", \"issues\": true, \"ask\" or false}}]",
                    config::settings_file().display()
                ));
                return 1;
            }
            for r in rs {
                let state = match r.dir().and_then(checkout) {
                    Some(c) => format!("on `{}`{}, default `{}`", c.branch, if c.dirty > 0 { format!(" ({} uncommitted)", c.dirty) } else { String::new() }, c.default),
                    None => "no checkout on this PC".into(),
                };
                say(&format!("{}\t{}\t{}\t{state}\tissues {}", r.project, r.slug, r.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "-".into()), r.issues));
            }
            0
        }
        "branches" => {
            for i in build_items(rest.first().map(|s| s.as_str()).unwrap_or("AUTO")) {
                say(&format!("{}\t{}\t{}", i.label, i.note, i.value));
            }
            0
        }
        "issues" => {
            let Some(slug) = arg_val(rest, "--repo") else {
                say(usage);
                return 2;
            };
            if let Ok(mut l) = triage::open(&slug) {
                l.sort_by_key(|i| std::cmp::Reverse(i.number));
                for i in l {
                    say(&format!("#{}\t{}\t[{}]", i.number, i.title, [i.priority.unwrap_or("no priority"), i.status.as_str()].join(", ")));
                }
                return 0;
            }
            // A GitHub without priorities and statuses.
            match open_issues(&slug) {
                Ok(list) => {
                    for (n, t, l) in list {
                        say(&format!("#{n}\t{t}{}", if l.is_empty() { String::new() } else { format!("\t[{}]", l.join(", ")) }));
                    }
                    0
                }
                Err(e) => {
                    say(&format!("error: {e}"));
                    1
                }
            }
        }
        "env" => {
            let path = arg_val(rest, "--path").map(PathBuf::from).or_else(|| arg_val(rest, "--repo").and_then(|s| find(&s)).and_then(|r| r.path));
            say(&environment(path.as_deref(), arg_val(rest, "--app").as_deref()));
            0
        }
        "next" => triage::next(rest, &say),
        "start" => triage::start(rest, &say),
        "set" => triage::set_command(rest, &say),
        "post" => post_drafts(rest),
        "done" => done(rest),
        "drafts" => {
            let Some(f) = rest.first() else {
                say(usage);
                return 2;
            };
            let folder = std::path::absolute(f).unwrap_or_else(|_| PathBuf::from(f));
            let meta = files::recodoo(&folder).unwrap_or_default();
            let gs: Vec<Value> = gh_repos(&meta["github"]).into_iter().filter(|g| g["repo"].is_string()).collect();
            if gs.is_empty() {
                say("error: no _.recodoo with a GitHub repository in that folder");
                return 1;
            }
            say(&write_drafts_md(&folder, &meta, &gs).display().to_string());
            0
        }
        "post-recodoo" => {
            let Some(f) = rest.first() else {
                say(usage);
                return 2;
            };
            let folder = std::path::absolute(f).unwrap_or_else(|_| PathBuf::from(f));
            match post_recodoo(&folder) {
                Ok(lines) => {
                    for l in lines {
                        say(&l);
                    }
                    0
                }
                Err(e) => {
                    say(&format!("error: {e}"));
                    1
                }
            }
        }
        _ => {
            say(usage);
            2
        }
    }
}

/// mindoo gh post <drafts.json> [--yes]: the gh-i skill's issues. The file:
/// `{"repo": "owner/name", "path": "<checkout>" (optional: the settings'), "by": "Claude Opus 5.5 (xhigh)", "app": "<name
/// version>" (optional), "labels": [...] (optional, every issue), "issues": [{"title", "type", "body", "images":
/// [paths], "labels": [...], "existing": n (a comment on #n instead), "later": bool, "priority": "Urgent" | "High" | "Medium" | "Low",
/// "status": "Todo" | "Backlog"}]}`. Without a priority it is the usual one (`github/priority`). What isn't for later is In progress
/// from the start: who files it goes on to do it.
/// Each issue gets "number" and "url" (or "comment"), the file "head" and "branch" (for `done`). A public repository,
/// or one set to issues=ask, needs --yes (the user has read the drafts); issues=off refuses. The texts go to GitHub
/// depersonalized (2026-12-04): paths in the checkout made relative, the user's profile as %USERPROFILE% & co.; an
/// absolute path left or "the user" stops it before anything is filed (exit 5) unless --checked.
fn post_drafts(args: &[String]) -> i32 {
    let Some(file_arg) = args.iter().find(|a| !a.starts_with("--")) else {
        say("usage: mindoo gh post <drafts.json> [--yes]");
        return 2;
    };
    let fpath = PathBuf::from(file_arg);
    let Some(mut j) = util::read_json(&fpath) else {
        say(&format!("error: {} is not JSON", fpath.display()));
        return 1;
    };
    let slug = j["repo"].as_str().unwrap_or("").trim().to_string();
    if !slug.contains('/') {
        say("error: no \"repo\": \"owner/name\" in the drafts");
        return 1;
    }
    let known = find(&slug);
    if known.as_ref().is_some_and(|r| !r.files_issues()) {
        say(&format!("refused: issues are off for {slug} (in the settings)"));
        return 4;
    }
    for (i, e) in j["issues"].as_array().into_iter().flatten().enumerate() {
        let bad = |k: &str, ok: fn(&str) -> Option<&'static str>| e[k].as_str().filter(|s| ok(s).is_none()).map(|s| format!("error: issue {} has the {k} \"{s}\", nothing filed", i + 1));
        if let Some(why) = bad("priority", triage::priority).or_else(|| bad("status", triage::status)) {
            say(&why);
            return 1;
        }
    }
    let path = j["path"].as_str().map(PathBuf::from).or_else(|| known.as_ref().and_then(|r| r.path.clone()));
    // the texts go to GitHub depersonalized: paths relative to the repository, nothing about the person who asked
    let repo = Some(Repo { slug: slug.clone(), project: known.as_ref().map(|r| r.project.clone()).unwrap_or_default(), path: path.clone(), issues: "on".into() });
    if !args.iter().any(|a| a == "--checked") {
        let mut hits = Vec::new();
        for (i, e) in j["issues"].as_array().cloned().unwrap_or_default().iter().enumerate() {
            if e["number"].is_u64() || e["comment"].is_string() {
                continue;
            }
            for (what, t) in [("title", e["title"].as_str().unwrap_or("")), ("body", e["body"].as_str().unwrap_or(""))] {
                for h in personal_hits(t, repo.as_ref()) {
                    hits.push(format!("personal: issue {} {what}: {h}", i + 1));
                }
            }
        }
        if !hits.is_empty() {
            for h in &hits {
                say(h);
            }
            say("nothing filed: write the drafts for any reader of the repository (paths relative to it, %LOCALAPPDATA%-style for standard places, no \"the user\" for the person who asked, no routines), then run this again; --checked files them as they are when these hits are fine (\"the user\" meaning any user of the program; absolute paths are then shortened to their last part)");
            return 5;
        }
    }
    if !args.iter().any(|a| a == "--yes") {
        let vis = visibility(&slug).unwrap_or_else(|_| "UNKNOWN".into());
        let ask = known.as_ref().is_some_and(|r| r.issues == "ask");
        if vis != "PRIVATE" || ask {
            say(&format!(
                "review: {slug} is {}{}: show the user the drafts (titles, bodies, images) and run this again with --yes once they agree",
                vis.to_lowercase(),
                if ask { " and set to issues=ask" } else { "" }
            ));
            return 3;
        }
    }
    let env = environment(path.as_deref(), j["app"].as_str());
    let by = j["by"].as_str().unwrap_or("an AI").to_string();
    let labels: Vec<String> = j["labels"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    for l in &labels {
        ensure_label(&slug, l);
    }
    if let Some(c) = path.as_deref().and_then(checkout) {
        if j["head"].as_str().unwrap_or("").is_empty() {
            j["head"] = git(path.as_deref().unwrap(), &["rev-parse", "HEAD"], 10).unwrap_or(c.head.clone()).into();
            j["branch"] = c.branch.into();
        }
    }
    let n_issues = j["issues"].as_array().map(|a| a.len()).unwrap_or(0);
    let mut code = 0;
    for i in 0..n_issues {
        let e = j["issues"][i].clone();
        if e["number"].is_u64() || e["comment"].is_string() {
            say(&format!("#{} already filed: {}", e["number"].as_u64().or(e["existing"].as_u64()).unwrap_or(0), e["url"].as_str().or(e["comment"].as_str()).unwrap_or("")));
            continue;
        }
        let mut lab = labels.clone();
        lab.extend(e["labels"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>()).unwrap_or_default());
        lab.dedup();
        let attach: Vec<(String, String)> = e["images"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str())
                    .filter(|p| Path::new(p).is_file())
                    .map(|p| (p.to_string(), Path::new(p).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()))
                    .collect()
            })
            .unwrap_or_default();
        let existing = e["existing"].as_u64();
        let user_text = e["body"].as_str().unwrap_or("").trim().to_string();
        let later = if e["later"].as_bool().unwrap_or(false) { "Filed for later.\n\n" } else { "" };
        let body = match existing {
            Some(_) => format!("{user_text}\n\n---\n<sub>Added with gh-i by {by}.</sub>\n\n{env}\n"),
            None => format!("{user_text}\n\n---\n{later}<sub>Filed with gh-i by {by}.</sub>\n\n{env}\n"),
        };
        let mut sh = Vec::new();
        let body = depersonalize(&body, repo.as_ref(), &mut sh);
        let title = depersonalize(e["title"].as_str().unwrap_or("").trim(), repo.as_ref(), &mut sh);
        let d = Draft { title, kind: kind_of(&e), body, attach, labels: lab, existing, parent: None };
        if d.title.is_empty() && existing.is_none() {
            say(&format!("error: issue {} has no title", i + 1));
            code = 1;
            continue;
        }
        match file(&slug, &d, None) {
            Ok((n, url)) => {
                let said = e["priority"].as_str().and_then(triage::priority);
                let s = e["status"].as_str().and_then(triage::status);
                let set = if existing.is_some() {
                    j["issues"][i]["comment"] = url.clone().into();
                    say(&format!("#{n} commented: {url}"));
                    // Somebody may be on it already: `start` tells.
                    Set { number: n, priority: said, status: s }
                } else {
                    j["issues"][i]["number"] = n.into();
                    j["issues"][i]["url"] = url.clone().into();
                    let (p, s) = (said.unwrap_or_else(triage::usual), s.unwrap_or(if later.is_empty() { triage::DOING } else { triage::BACKLOG }));
                    j["issues"][i]["priority"] = p.into();
                    say(&format!("#{n} {url} {} ({p}, {s})", d.title));
                    Set { number: n, priority: Some(p), status: Some(s) }
                };
                for w in triage::set(&slug, &[set]) {
                    say(&format!("note: {w}"));
                }
            }
            Err(why) => {
                j["issues"][i]["error"] = util::cut(&why, 300).into();
                say(&format!("error: issue {} ({}): {}", i + 1, d.title, util::cut(&why, 200)));
                code = 1;
            }
        }
        let _ = util::write_json(&fpath, &j);
        if i + 1 < n_issues {
            pause();
        }
    }
    let _ = util::write_json(&fpath, &j);
    code
}

/// mindoo gh done: comments on finished issues (the branch, its commits that name them or that came after the
/// drafts were filed, a note) and closes them. `--review`: somebody tries it first (`--build`: in which version), so it stays open and
/// is In review; `done --worked` closes it once it works. `--open`: only comments.
fn done(args: &[String]) -> i32 {
    let note = arg_val(args, "--note").unwrap_or_default();
    let review = args.iter().any(|a| a == "--review");
    let keep_open = review || args.iter().any(|a| a == "--open");
    let worked = !keep_open && args.iter().any(|a| a == "--worked");
    let build = arg_val(args, "--build").unwrap_or_default();
    // the values of options are not issue numbers or files
    let mut free: Vec<&String> = Vec::new();
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
            continue;
        }
        if matches!(a.as_str(), "--note" | "--repo" | "--path" | "--since" | "--build") {
            skip = true;
            continue;
        }
        if !a.starts_with("--") {
            free.push(a);
        }
    }
    let file_arg = free.iter().find(|a| a.ends_with(".json")).map(|s| PathBuf::from(s.as_str()));
    let nums: Vec<u64> = free.iter().filter_map(|a| a.trim_start_matches('#').parse().ok()).collect();
    let mut j = file_arg.as_ref().and_then(|f| util::read_json(f));
    let slug = arg_val(args, "--repo").or_else(|| j.as_ref().and_then(|j| j["repo"].as_str().map(String::from))).unwrap_or_default();
    if !slug.contains('/') {
        say("usage: mindoo gh done <drafts.json> [n ...] | --repo <owner/name> <n> ... [--path <checkout>] [--note <text>] [--open | --review [--build <number>] | --worked [--build <number>]]");
        return 2;
    }
    let path = arg_val(args, "--path")
        .map(PathBuf::from)
        .or_else(|| j.as_ref().and_then(|j| j["path"].as_str().map(PathBuf::from)))
        .or_else(|| find(&slug).and_then(|r| r.path));
    let since = arg_val(args, "--since").or_else(|| j.as_ref().and_then(|j| j["head"].as_str().map(String::from)));
    // which issues: the numbers given, else the drafts file's filed ones not left for later and not closed yet
    let targets: Vec<u64> = if !nums.is_empty() {
        nums
    } else {
        j.as_ref()
            .and_then(|j| j["issues"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter(|e| !e["later"].as_bool().unwrap_or(false) && !e["closed"].as_bool().unwrap_or(false))
            .filter_map(|e| e["number"].as_u64())
            .collect()
    };
    if targets.is_empty() {
        say("nothing to close (no issue numbers)");
        return 1;
    }
    let mut code = 0;
    for (k, n) in targets.iter().enumerate() {
        // The commits are in the comment of when it came into review.
        let mut body = if worked {
            format!("Tried{}: it works.\n\n{}", if build.is_empty() { String::new() } else { format!(" in `{build}`") }, note.trim()).trim().to_string()
        } else {
            done_comment(path.as_deref(), &slug, since.as_deref(), *n, &note)
        };
        if review {
            let build = if build.is_empty() { String::new() } else { format!(", in `{build}`") };
            body = format!("{}\n\nReady to be tried{build}.", body);
        }
        let r = if keep_open {
            gh(&strs(&["issue", "comment", &n.to_string(), "--repo", &slug, "--body-file", "-"]), Some(&body), None)
        } else {
            gh(&strs(&["issue", "close", &n.to_string(), "--repo", &slug, "--reason", "completed", "--comment", &body]), None, None)
        };
        match r {
            Ok(_) => {
                let wrong = if review { triage::set(&slug, &[Set { number: *n, priority: None, status: Some(triage::REVIEW) }]) } else { vec![] };
                say(&format!("#{n} {}", if !keep_open { "closed" } else if review && wrong.is_empty() { "in review" } else { "commented" }));
                for w in wrong {
                    say(&format!("note: {w}"));
                    code = 1;
                }
                if !keep_open {
                    if let Some(j) = j.as_mut() {
                        if let Some(a) = j["issues"].as_array_mut() {
                            for e in a.iter_mut().filter(|e| e["number"].as_u64() == Some(*n)) {
                                e["closed"] = true.into();
                            }
                        }
                    }
                }
            }
            Err(e) => {
                say(&format!("error: #{n}: {}", util::cut(&e, 200)));
                code = 1;
            }
        }
        if k + 1 < targets.len() {
            pause();
        }
    }
    if let (Some(f), Some(j)) = (file_arg, j) {
        let _ = util::write_json(&f, &j);
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branches_in_order() {
        let out = "\trefs/heads/feature-a\n*\trefs/heads/work\n\trefs/remotes/origin/HEAD\n\trefs/remotes/origin/remote-x\n\trefs/heads/main\n\trefs/remotes/origin/main\n\trefs/remotes/origin/work";
        let b = parse_branches(out, "main");
        let names: Vec<&str> = b.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["work", "main", "feature-a", "remote-x"]);
        assert!(b[0].current && b[1].default && b[3].remote_only && !b[2].remote_only);
    }

    #[test]
    fn picks() {
        assert_eq!(parse_pick(""), Pick::Auto);
        assert_eq!(parse_pick("+new"), Pick::New);
        assert_eq!(parse_pick("BigHead-Himself/Umodo:feature/x-y"), Pick::Branch { repo: "BigHead-Himself/Umodo".into(), name: "feature/x-y".into() });
        assert_eq!(parse_pick("nonsense"), Pick::Auto);
    }

    #[test]
    fn repo_settings() {
        let r = repo_from(&json!({"repository": " Me/App ", "project": "umod", "folder": "C:/X", "issues": "Ask"}));
        assert_eq!((r.slug.as_str(), r.project.as_str(), r.issues.as_str(), r.short()), ("Me/App", "UMOD", "ask", "App"));
        assert_eq!(repo_from(&json!({"repository": "a/b"})).issues, "on");
        assert!(!repo_from(&json!({"repository": "a/b", "issues": false})).files_issues() && repo_from(&json!({"repository": "a/b", "issues": true})).files_issues());
    }

    const MD: &str = "# Fix the popup\n\nThe user wants the popup to behave.\n\n## Context\n- Umodo in `C:\\WORKSPACE\\UMOD`\n  ![the popup](screenshots/f0001.jpg)\n\n## Requests\n1. Close the popup on Esc.\n   Now Esc does nothing.\n   ![the popup open](screenshots/f0002-crop.jpg)\n2. Remember its size.\n10. A tenth one.\n\n## Notes\n- sure.\n\n<!-- mindoo:github -->\n## GitHub\n- x\n<!-- /mindoo:github -->\n\n---\n\nRaw stream (...): `O:\\x`\n";

    #[test]
    fn recodoo_parts() {
        let r = requests(MD);
        assert_eq!(r.len(), 3);
        assert_eq!(r[&1], "Close the popup on Esc.\nNow Esc does nothing.\n![the popup open](screenshots/f0002-crop.jpg)");
        assert_eq!(r[&2], "Remember its size.");
        assert_eq!(r[&10], "A tenth one.");
        let (title, intro_text) = intro(MD);
        assert_eq!((title.as_str(), intro_text.as_str()), ("Fix the popup", "The user wants the popup to behave."));
        assert!(section(MD, "Notes").starts_with("- sure.") && !section(MD, "Notes").contains("GitHub"));
        assert_eq!(images(&r[&1]), vec![("the popup open".to_string(), "screenshots/f0002-crop.jpg".to_string())]);
        assert_eq!(without_pictures(&section(MD, "Context"), None), "- Umodo in `C:\\WORKSPACE\\UMOD`");
        assert!(layout(MD).is_none());
    }

    /// A recodoo.md in the GitHub layout, as AI1 writes it with Issues on (Mindoo's section already in it).
    const GH_MD: &str = "# Summary\n\nPictures crash Drawdoo.\n\n# Personal Setup\n\n## Local\n- Checkout `C:\\Fake\\Checkout`; the user backs up the AHK files first.\n\n## Other requests\n\n- A. Put the snip mode in Planning.md.\n\n### Request 3: Remember it\n\nIn the memory.\n\n<!-- mindoo:github -->\n## GitHub\n- x\n<!-- /mindoo:github -->\n\n# GitHub Content\n\n## Parent issue: Fix pictures and add a snip mode\n\nThe crash:\n\n```\n# not a heading\npanic at vertices.rs:70\n```\n\n### Request 1: Any picture crashes Drawdoo\n\nNow: it panics.\n![the dialog](screenshots/f0142.jpg)\n\n#### Open questions\n- none\n\n### Request 2: Snip mode\n\nDrag a rectangle.\n\n---\n\nRaw stream (...): `O:\\x`\n";

    #[test]
    fn github_layout() {
        let l = layout(GH_MD).expect("the GitHub layout");
        assert_eq!(l.summary, "Pictures crash Drawdoo.");
        assert_eq!(l.parent_title, "Fix pictures and add a snip mode");
        assert!(l.parent.starts_with("The crash:") && l.parent.contains("# not a heading") && !l.parent.contains("Request"), "{}", l.parent);
        assert_eq!(l.requests.len(), 2);
        assert_eq!(l.requests[&1].0, "Any picture crashes Drawdoo");
        assert!(l.requests[&1].1.contains("#### Open questions\n- none") && l.requests[&1].1.contains("![the dialog]"), "{}", l.requests[&1].1);
        assert_eq!(l.requests[&2].1, "Drag a rectangle.");
        // Personal Setup (its "Other requests" too, even with a heading as in GitHub Content) and Mindoo's section are in
        // no part that is filed
        let all = format!("{} {} {:?}", l.summary, l.parent, l.requests);
        assert!(!all.contains("AHK") && !all.contains("C:\\Fake") && !all.contains("mindoo:github"));
        assert!(!all.contains("Planning") && !all.contains("memory") && !l.requests.contains_key(&3), "{all}");
        assert_eq!(requests(GH_MD)[&2], "Drag a rectangle.");
        assert_eq!(shared_context(GH_MD), format!("Pictures crash Drawdoo.\n\n{}", l.parent));
        // request headings in other spellings
        assert_eq!(request_heading("Sub-issue 3 - Title"), Some((3, "Title".into())));
        assert_eq!(request_heading("4. Title"), Some((4, "Title".into())));
        assert_eq!(request_heading("Request #5: T"), Some((5, "T".into())));
        assert_eq!(request_heading("3 things to know"), None);
        assert_eq!(request_heading("Open questions"), None);
    }

    #[test]
    fn omitted_screenshots() {
        let md = "# Summary\n\nS\n\n# Personal Setup\n\n![mine](screenshots/a.jpg)\n\n# GitHub Content\n\n### Request 1: X\n\nText.\n   ![shot](screenshots/b.jpg)\n";
        let m = mark_omitted(md);
        assert!(m.contains("   ![shot](screenshots/b.jpg)\n   (omitted from GitHub)"), "{m}");
        assert!(m.contains("![mine](screenshots/a.jpg)\n\n# GitHub"), "the personal part is not filed: {m}");
        assert_eq!(mark_omitted(&m), m, "marked once");
        assert_eq!(mark_omitted(&md.replace('\n', "\r\n")), m.replace('\n', "\r\n"));
        // filed without them: the picture and its line go
        let (body, attach) = for_github("Text.\n   ![shot](screenshots/b.jpg)\n   (omitted from GitHub)\nMore.", None, false, None, &mut Vec::new());
        assert_eq!((body.as_str(), attach.len()), ("Text.\nMore.", 0));
    }

    #[test]
    fn depersonalized() {
        let repo = Repo { slug: "Me/Fake-App".into(), project: "X".into(), path: Some(PathBuf::from(r"C:\Fake\Checkout")), issues: "on".into() };
        let mut sh = Vec::new();
        let t = depersonalize(
            "See `C:\\Fake\\Checkout\\crates\\a.rs` and C:/fake/checkout/README.md, the checkout `C:\\Fake\\Checkout`; not C:\\Fake\\Checkout2\\x.\n![pic](C:\\Fake\\Checkout\\shot.png) `O:\\Data\\My Files\\idex-13\\screen 1.png` and C:\\Windows\\System32\\cmd.exe.",
            Some(&repo),
            &mut sh,
        );
        assert!(t.contains("`crates\\a.rs`") && t.contains(" README.md,") && t.contains("`Fake-App`;"), "{t}");
        assert!(t.contains("![pic](C:\\Fake\\Checkout\\shot.png)"), "pictures' paths stay (gh uploads them): {t}");
        assert!(t.contains("`…\\screen 1.png`") && t.contains("C:\\Windows\\System32\\cmd.exe."), "{t}");
        assert!(t.contains("not …\\x."), "{t}");
        assert_eq!(sh, vec!["C:\\Fake\\Checkout2\\x".to_string(), "O:\\Data\\My Files\\idex-13\\screen 1.png".to_string()]);
        if let Ok(home) = std::env::var("USERPROFILE") {
            let t = depersonalize(&format!("{home}\\.cargo\\x.rs, {home}\\AppData\\Local\\Umodo\\Drawdoo\\drawdoo.log"), None, &mut Vec::new());
            assert_eq!(t, "%USERPROFILE%\\.cargo\\x.rs, %LOCALAPPDATA%\\Umodo\\Drawdoo\\drawdoo.log");
        }
        let hits = personal_hits("The user wants it; when the users click, the user's routine.", None);
        assert_eq!(hits, vec!["\"the user\"".to_string()]);
        assert!(personal_hits("Ctrl+V pastes the picture.", Some(&repo)).is_empty());
        assert_eq!(personal_hits("Logs in `D:\\Logs\\a.txt`.", None), vec!["a path from this PC: D:\\Logs\\a.txt".to_string()]);
    }

    #[test]
    fn section_goes_into_the_personal_part() {
        let md = GH_MD.replace("<!-- mindoo:github -->
## GitHub
- x
<!-- /mindoo:github -->

", "");
        assert_eq!(section_at(&md), md.find("# GitHub Content").unwrap());
        assert_eq!(section_at(MD), MD.find("\n\n---\n\nRaw stream").unwrap());
    }

    #[test]
    fn issue_urls() {
        assert_eq!(issue_number("https://github.com/a/b/issues/42\n"), Some((42, "https://github.com/a/b/issues/42".into())));
        assert_eq!(issue_number("upload failed\nhttps://github.com/a/b/issues/7"), Some((7, "https://github.com/a/b/issues/7".into())));
        assert_eq!(issue_number("nothing"), None);
    }

    #[test]
    fn templates_fill() {
        let all = "\nintro\n=== a\nHello {{NAME}}, {{NAME}}.\n=== b\nx";
        assert_eq!(tpl(all, "a", &[("NAME", "you")]), "Hello you, you.");
        assert_eq!(tpl(all, "b", &[]), "x");
        assert_eq!(tpl(all, "c", &[]), "");
        // every section the code asks for is in prompts\recodoo-github.md
        let real = templates();
        for k in [
            "ai1", "ai1-branch-auto", "ai1-branch-new", "ai1-branch-pick", "ai1-issues", "recodoo", "branch-pick", "branch-pick-default", "branch-new",
            "branch-auto-current", "branch-auto-new", "branch-auto-pick", "branch-switch", "branch-link", "issues-filed", "issues-failed", "issues-review",
            "issues-none", "issues-start", "issues-done", "ai1-branch-several", "ai1-branch-auto-rule", "ai1-branch-new-rule", "ai1-issues-several",
            "ai1-entries-one", "ai1-entries-several", "ai1-entries-suggested", "ai1-branch-others", "ai1-issues-file-only", "recodoo-several", "recodoo-same-repo",
        ] {
            assert!(!tpl(&real, k, &[]).is_empty(), "recodoo-github.md has no {k}");
        }
    }

    #[test]
    fn branch_choices() {
        let all = templates();
        let co = Checkout { branch: "work".into(), head: "abc".into(), dirty: 2, default: "main".into() };
        let (t, work, new) = branch_line(&all, &Pick::Auto, "current", &co, "fix-popup");
        assert!(t.contains("`work`") && work == "work" && new.is_none() && !t.contains("Switch"), "{t}");
        let (t, _, new) = branch_line(&all, &Pick::Auto, "main", &co, "fix-popup");
        assert_eq!(new.as_deref(), Some("fix-popup"), "{t}");
        let (t, _, new) = branch_line(&all, &Pick::Branch { repo: "a/b".into(), name: "main".into() }, "", &co, "x");
        assert!(t.contains("allowed") && new.is_none() && t.contains("`work`"), "{t}");
        let (t, _, new) = branch_line(&all, &Pick::New, "new:Popup closes on Esc", &co, "x");
        assert_eq!(new.as_deref(), Some("popup-closes-on-esc"), "{t}");
        let main_co = Checkout { branch: "main".into(), ..co.clone() };
        let (_, _, new) = branch_line(&all, &Pick::Auto, "current", &main_co, "fix-popup");
        assert_eq!(new.as_deref(), Some("fix-popup"));
    }

    #[test]
    fn entries_of_recodoos_old_and_new() {
        assert!(gh_repos(&Value::Null).is_empty() && gh_repos(&json!({})).is_empty());
        assert_eq!(gh_repos(&json!({"repo": "a/b", "issues": []})).len(), 1);
        assert_eq!(gh_repos(&json!({"repos": [{"repo": "a/b"}, {"repo": "a/c"}]})).len(), 2);
        assert!(gh_repos(&json!({"repos": []})).is_empty());
    }

    /// AI1's entries and the pairs with a chosen branch (the ones of AUTO branches need the settings' repositories:
    /// `several_repositories`).
    #[test]
    fn entries_go_with_their_pairs() {
        let t = |b: &str| Target::new("X", b);
        let ts = vec![t("a/b:one"), t("a/b:two"), t("a/c:main")];
        // AI1's order doesn't matter when it names the branches; without names, in order; what is left over is told
        let (m, left) = match_entries(&ts, &[json!({"repo": "a/c"}), json!({"repo": "A/B", "branch": "two"}), json!({"repo": "a/b", "issues": [1]}), json!({"repo": "z/z"})]);
        assert_eq!(m[0]["issues"], json!([1]));
        assert_eq!((m[1]["branch"].as_str(), m[2]["repo"].as_str()), (Some("two"), Some("a/c")));
        assert_eq!(left, vec![json!({"repo": "z/z"})]);
        let (m, left) = match_entries(&ts, &[json!({"repo": "a/b"})]);
        assert!(!m[0].is_null() && m[1].is_null() && m[2].is_null() && left.is_empty());
        // one pair, one entry: together whatever AI1 called the repository
        assert_eq!(match_entries(&[t("")], &[json!({"branch": "current"})]).0[0]["branch"], "current");
    }

    /// Two projects with a repository each, from the menu's pairs to the recodoo's GitHub section and drafts, with no
    /// GitHub: both repositories ask first. With settings of the test's own, in a process of its own.
    #[test]
    fn sorted_as_said() {
        let g = json!({"priority": "Medium"});
        let e = |v: Value| sorted(&v, &g, false);
        assert_eq!((e(json!({})), e(json!({"later": true}))), (("Medium", "Todo"), ("Medium", "Backlog")));
        assert_eq!((e(json!({"priority": "URGENT", "status": "backlog"})), e(json!({"later": true, "status": "Todo"}))), (("Urgent", "Backlog"), ("Medium", "Todo")));
        // What makes no sense, or isn't AI1's to say, is as if it wasn't there.
        assert_eq!(e(json!({"priority": "very", "status": "In review"})), ("Medium", "Todo"));
        assert_eq!((sorted(&json!({}), &g, true), sorted(&json!({"status": "Todo"}), &g, true)), (("Medium", "Backlog"), ("Medium", "Todo")));
        // One from before there were priorities.
        assert_eq!(sorted(&json!({}), &json!({}), false).0, triage::usual());
        let all = [json!({"priority": "Low"}), json!({"priority": "High", "later": true}), json!({"priority": "Urgent", "existing": 3})];
        assert_eq!(sorted_parent(&all, &g, false), ("High", "Todo"));
        assert_eq!((sorted_parent(&all[1..], &g, false), sorted_parent(&[], &g, true)), (("High", "Backlog"), ("Medium", "Backlog")));
    }

    #[test]
    fn several_repositories() {
        const KEY: &str = "MINDOO_TEST_SEVERAL";
        let Ok(dir) = std::env::var(KEY) else {
            let dir = std::env::temp_dir().join(format!("mindoo-several-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("raw")).unwrap();
            let settings = dir.join("settings.json");
            let set = json!({
                "projects": [{"project": "CORE"}, {"project": "DRAW"}, {"project": "META"}], "github/parent-min": 2,
                "repositories": [{"repository": "me/Core", "project": "CORE", "folder": "C:/Fake/Core", "issues": "ask"}, {"repository": "me/Draw", "project": "draw", "folder": "C:/Fake/Draw", "issues": "ask"}],
            });
            files::set_settings(&settings, "mindoo", &set).unwrap();
            let me = std::env::current_exe().unwrap();
            let out = std::process::Command::new(me)
                .args(["several_repositories", "--nocapture"])
                .env(KEY, &dir)
                .env("MINDOO_SETTINGS", &settings)
                .output()
                .unwrap();
            let _ = std::fs::remove_dir_all(&dir);
            assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            return;
        };
        let (dir, raw) = (PathBuf::from(&dir), PathBuf::from(&dir).join("raw"));
        let _ = files::write_track(
            &raw,
            "git",
            &[json!({"t": 1000, "repos": [{"repo": "me/Core", "branch": "work", "default": "main", "dirty": 1}, {"repo": "me/Draw", "branch": "main", "default": "main", "dirty": 0}]})],
            0,
        );
        let ts = vec![Target::new("CORE", "me/Core:work"), Target::new("", ""), Target::new("META", "")];
        let info = json!({"targets": targets::to_json(&ts), "issues": true, "screenshots": true, "priority": "Medium"});
        assert!(files_issues(&info));
        // AI1's projects fill the AUTO pair
        let ai1 = json!({"projects": ["CORE", "DRAW", "META"], "github": {"repos": [
            {"repo": "me/Draw", "branch": "new:draw-side", "issues": [{"request": 2, "title": "Draw it", "type": "Feature"}]},
            {"repo": "me/Core", "issues": [{"request": 1, "title": "Serve it", "type": "Bug"}, {"request": 3, "title": "Third", "type": "Task", "later": true, "priority": "high"}]},
        ]}});
        let resolved = targets::resolve(&ts, &targets::ai1_projects(&ai1), &crate::process::projects());
        std::fs::write(
            dir.join("recodoo-00001.md"),
            "# Summary\n\nBoth.\n\n# Personal Setup\n\n## Notes\n- n\n\n# GitHub Content\n\n## Parent issue: Core and Draw\n\nShared.\n\n### Request 1: Serve\n\nIn C:\\Fake\\Core\\a.rs.\n\n### Request 2: Draw\n\nDraws.\n\n### Request 3: Third\n\nLater.\n",
        )
        .unwrap();
        let meta = json!({"recodoo": 1, "file": "recodoo-00001.md", "name": "both", "title": "Core and Draw", "cwd": "", "targets": targets::to_json(&resolved)});
        let _ = files::set_recodoo(&dir, &meta);
        let said = std::cell::RefCell::new(Vec::new());
        let (lines, summary) = after_folder(&info, &raw, &dir, &ai1, &|w| said.borrow_mut().push(w.to_string()));
        assert_eq!(lines.iter().filter(|l| l.starts_with("issues-review:")).count(), 2, "{lines:?}");
        assert!(summary.contains("2 issue(s) drafted for me/Core") && summary.contains("1 issue(s) drafted for me/Draw"), "{summary}");
        assert!(said.borrow().iter().any(|l| l.contains("no repository for project META")));
        let m = files::recodoo(&dir).unwrap();
        let gs = gh_repos(&m["github"]);
        assert_eq!(gs.len(), 2);
        assert_eq!((gs[0]["work_branch"].as_str(), gs[1]["new_branch"].as_str()), (Some("work"), Some("draw-side")));
        let md = std::fs::read_to_string(dir.join("recodoo-00001.md")).unwrap();
        let sec = &md[md.find(MARK_START).unwrap()..md.find(MARK_END).unwrap()];
        let back = gh_repos(&m["github"])[0]["priority"].clone();
        assert_eq!(back, "Medium");
        assert!(sec.contains("### CORE (`work`)") && sec.contains("### DRAW (`draw-side`)") && sec.matches("## GitHub").count() == 1, "{sec}");
        assert!(md.find(MARK_END).unwrap() < md.find("# GitHub Content").unwrap());
        // two issues in Core: a parent there; one in Draw: none, it carries the context itself
        let d = std::fs::read_to_string(dir.join("issues.md")).unwrap();
        assert!(d.contains("# In me/Core") && d.contains("# In me/Draw") && d.matches("## Parent: Core and Draw").count() == 1, "{d}");
        assert!(d.contains("In a.rs.") && !d.contains("Fake"), "{d}");
        // Each with a priority of its own: the menu's, unless AI1 gave it another one. The parent has the highest.
        let how = |title: &str| d[d.find(title).unwrap()..].lines().nth(2).unwrap().to_string();
        assert_eq!(
            [how("## Parent: "), how("Serve it"), how("Third"), how("Draw it")],
            ["Priority: High. Status: Todo.", "Priority: Medium. Status: Todo.", "Priority: High. Status: Backlog.", "Priority: Medium. Status: Todo."]
        );
        assert_eq!(d.matches("<details><summary>Context</summary>").count(), 1);
        // two pairs of one repository: said how to do both
        let two = json!({"github": {"repos": [gs[0].clone(), {"repo": "me/Core", "project": "CORE", "work_branch": "other"}]}});
        assert!(section_text(&dir, &two).contains("worktree"));
        // Only Core was selected, and AI1 wrote an entry for the other repository: nothing of it is filed in Core.
        let core = [Target::new("CORE", "")];
        let (m, left) = match_entries(&core, &[json!({"repo": "me/Draw", "issues": [{"request": 1}]})]);
        assert!(m[0].is_null() && left.len() == 1, "{m:?}");
        assert!(!match_entries(&core, &[json!({"repo": "me/core"})]).0[0].is_null() && !match_entries(&core, &[json!({"repo": "nobody/knows"})]).0[0].is_null());
        // With the selected projects as suggestions, the other one is offered too.
        let only = |suggestions: bool| ai1_text(&json!({"targets": targets::to_json(&[Target::new("CORE", "+new")]), "suggestions": suggestions}), &raw);
        assert!(!only(false).contains("me/Draw") && only(false).contains("exactly one entry"));
        let t = only(true);
        assert!(t.contains("- `me/Core`") && t.contains("- `me/Draw`") && t.contains("1. `CORE`: a new branch") && t.contains("every other project that you add") && !t.contains("exactly one entry") && !t.contains("{{"), "{t}");
        // AI1's part of the prompt
        let _ = std::fs::write(raw.join("x"), "");
        let t = ai1_text(&json!({"targets": targets::to_json(&[ts[0].clone(), Target::new("", "+new")])}), &raw);
        assert!(t.contains("1. `CORE`: `work` of `me/Core`") && t.contains("2. the project you choose: a new branch") && t.contains("me/Draw") && !t.contains("{{"), "{t}");
    }
}

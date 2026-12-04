//! GitHub, for recodoos (the menu's Issues switch and Branch list) and for `mindoo gh`, which the user's own gh-i
//! skill uses too (2026-12-02).
//!
//! The repositories are the user's: `[repo <owner>/<name>]` sections of their user.ini (config::user_ini, outside
//! Mindoo's folder): `project` (one of [recodoo] projects), `path` (the local checkout), `issues` (on: filed straight
//! away when the repository is private, shown to the user first when it is public; ask: always shown first; off:
//! never). GitHub is reached through the GitHub CLI (`gh`) logged in as the user: Mindoo keeps no token.
//!
//! A recodoo with Issues on: AI1 sorts its requests into the ones done in the session (commits only) and the ones
//! worth tracking, and lists those in recodoo.json `"github": {"issues": [...]}` by their number in recodoo.md's
//! Requests; Mindoo files them (`after_folder`) with the request's own text, its screenshots, the recodoo's context
//! and an environment line, about a second apart (GitHub's limit on content-creating requests), and adds a "GitHub"
//! section to the recodoo (repository, branch to work on, the issues, how to close them). The wording Mindoo adds is
//! in prompts\recodoo-github.md.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::{config, util, win};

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

fn repo_from(slug: &str, kv: &[(String, String)]) -> Repo {
    let get = |k: &str| kv.iter().rev().find(|(x, _)| x == k).map(|(_, v)| v.trim().to_string()).unwrap_or_default();
    let issues = match get("issues").to_ascii_lowercase().as_str() {
        "off" | "no" | "false" | "0" => "off",
        "ask" | "review" => "ask",
        _ => "on",
    };
    Repo {
        slug: slug.trim().to_string(),
        project: crate::process::canonical_project(&get("project")),
        path: Some(PathBuf::from(get("path"))).filter(|p| !p.as_os_str().is_empty()),
        issues: issues.into(),
    }
}

/// The user's repositories (user.ini `[repo <owner>/<name>]`), in their order (read again after 2 s: the menu asks
/// at each frame).
pub fn repos() -> Vec<Repo> {
    static LAST: Mutex<Option<(Instant, Vec<Repo>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((t, v)) = last.as_ref() {
        if t.elapsed() < Duration::from_secs(2) {
            return v.clone();
        }
    }
    let v: Vec<Repo> = config::sections("repo ").into_iter().filter(|(slug, _)| slug.contains('/')).map(|(slug, kv)| repo_from(&slug, &kv)).collect();
    *last = Some((Instant::now(), v.clone()));
    v
}

/// The repositories of a project ("" or AUTO: all of them).
pub fn repos_of(project: &str) -> Vec<Repo> {
    let p = project.trim().to_uppercase();
    repos().into_iter().filter(|r| p.is_empty() || p == "AUTO" || r.project.eq_ignore_ascii_case(&p)).collect()
}

pub fn find(slug: &str) -> Option<Repo> {
    repos().into_iter().find(|r| r.slug.eq_ignore_ascii_case(slug.trim()))
}

/// The Issues switch can be on: a repository of the project (any, for AUTO) files issues.
pub fn issues_available(project: &str) -> bool {
    repos_of(project).iter().any(|r| r.files_issues())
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
/// "<owner/name>:<branch>" (what the menu passes on, session.json `branch`).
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

/// `git fetch` (so branches made on GitHub show), at most every [github] fetch_minutes per repository.
fn maybe_fetch(r: &Repo, path: &Path) {
    let every = config::setting_num("github", "fetch_minutes");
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
    json!({"at": util::local().stamp(), "repos": list})
}

/// git.json in a session folder (recodoo's start: the branch each checkout was on when the session began).
pub fn write_snapshot(dir: &Path) {
    if repos().is_empty() || !dir.is_dir() {
        return;
    }
    let v = snapshot();
    if dir.is_dir() {
        let _ = util::write_json(&dir.join("git.json"), &v);
    }
}

fn snapshot_of(raw: &Path) -> Value {
    util::read_json(&raw.join("git.json")).unwrap_or_else(|| {
        let v = snapshot();
        let _ = util::write_json(&raw.join("git.json"), &v);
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
fn gh(args: &[String], input: Option<&str>, cwd: Option<&Path>) -> Result<String, String> {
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
    let s = config::setting_num("github", "pause_s");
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

fn strip_front(md: &str) -> &str {
    if let Some(rest) = md.strip_prefix("---\n").or_else(|| md.strip_prefix("---\r\n")) {
        if let Some(i) = rest.find("\n---") {
            return rest[i + 4..].trim_start_matches(['\r', '\n']);
        }
    }
    md
}

/// Where the text written by AI1 ends: Mindoo's GitHub section, or the raw stream's line at the end.
fn body_end(md: &str) -> usize {
    [md.find(MARK_START), md.find("\n---\n\nRaw stream"), md.find("\r\n---\r\n\r\nRaw stream")].into_iter().flatten().min().unwrap_or(md.len())
}

/// The H1 title, and the paragraphs between it and the first "## " heading.
fn intro(md: &str) -> (String, String) {
    let md = strip_front(md);
    let md = &md[..body_end(md)];
    let mut title = String::new();
    let mut out = Vec::new();
    for l in md.lines() {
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

/// The text of a "## <name>" section (to the next "## " heading).
fn section(md: &str, name: &str) -> String {
    let md = strip_front(md);
    let md = &md[..body_end(md)];
    let mut out = Vec::new();
    let mut on = false;
    for l in md.lines() {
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

/// recodoo.md's requests ("## Requests", "1. ..." items): number -> the item's text, its first line's "1. " and
/// the indent of the lines after it taken off.
pub fn requests(md: &str) -> BTreeMap<u32, String> {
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

/// The pictures of a text replaced by their alt text (for the context, whose pictures are not uploaded).
fn without_images(text: &str) -> String {
    let mut t = text.to_string();
    for (alt, path) in images(text) {
        t = t.replace(&format!("![{alt}]({path})"), &format!("*(screenshot: {})*", if alt.is_empty() { "-" } else { &alt }));
    }
    t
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
fn tpl(all: &str, key: &str, vals: &[(&str, &str)]) -> String {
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
/// chosen in the menu, and the project (any, for AUTO) has a repository. Writes the open issues to open-issues.md in
/// the session folder (Issues on).
pub fn ai1_text(info: &Value, raw: &Path) -> String {
    let issues = info["issues"].as_bool().unwrap_or(false);
    let pick = parse_pick(info["branch"].as_str().unwrap_or(""));
    if !issues && pick == Pick::Auto {
        return String::new();
    }
    let project = info["project"].as_str().unwrap_or("");
    let rs = repos_of(project);
    if rs.is_empty() {
        return String::new();
    }
    let all = templates();
    let snap = snapshot_of(raw);
    let mut lines = Vec::new();
    let mut open = String::new();
    for r in &rs {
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
        if issues && r.files_issues() {
            if let Ok(v) = visibility(&r.slug) {
                l.push_str(&format!("; {}", v.to_lowercase()));
            }
            match open_issues(&r.slug) {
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
    let branch = match &pick {
        Pick::Auto => tpl(&all, "ai1-branch-auto", &[]),
        Pick::New => tpl(&all, "ai1-branch-new", &[]),
        Pick::Branch { repo, name } => tpl(&all, "ai1-branch-pick", &[("REPO", repo), ("NAME", name)]),
    };
    let issues_text = if issues {
        let f = raw.join("open-issues.md");
        let _ = std::fs::write(&f, format!("# Open issues (read {})\n\n{open}", util::local().stamp()));
        tpl(&all, "ai1-issues", &[("OPEN_ISSUES", &f.display().to_string())])
    } else {
        String::new()
    };
    tpl(&all, "ai1", &[("REPOS", &lines.join("\n")), ("BRANCH", &branch), ("ISSUES", &issues_text)])
}

// --- after the recodoo's folder is made ---------------------------------------------------------------------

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

/// The text after "Branch to work on:".
fn branch_line(all: &str, pick: &Pick, ai1_branch: &str, co: &Checkout, recodoo_name: &str) -> (String, Option<String>) {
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
    (text, new)
}

/// What the recodoo filed (recodoo.json "github").
fn issue_entries(ai1: &Value) -> Vec<Value> {
    ai1["issues"].as_array().cloned().unwrap_or_default()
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

/// The drafts of a recodoo's issues (and the parent's, first, when there are enough new ones).
fn recodoo_drafts(folder: &Path, meta: &Value) -> Vec<(Value, Draft)> {
    let md = std::fs::read_to_string(folder.join(meta["file"].as_str().unwrap_or(""))).unwrap_or_default();
    let reqs = requests(&md);
    let (title, intro_text) = intro(&md);
    let context = without_images(&section(&md, "Context"));
    let gh_meta = &meta["github"];
    let entries = issue_entries(gh_meta);
    let num = meta["recodoo"].as_u64().unwrap_or(0);
    let ai1 = &meta["ai1"];
    let path = gh_meta["path"].as_str().map(PathBuf::from);
    let env = environment(path.as_deref(), None);
    let label = config::setting("github", "label");
    let labels: Vec<String> = if label.is_empty() { vec![] } else { vec![label] };
    let total = reqs.len();
    let made_by = format!(
        "Filed by Mindoo from recodoo {num:05}, \"{title}\": a recorded session (the user's voice, screen and actions) written up by AI1 ({}, {})",
        ai1["model"].as_str().unwrap_or("?"),
        ai1["effort"].as_str().unwrap_or("?")
    );
    let context_block = if intro_text.is_empty() && context.is_empty() {
        String::new()
    } else {
        format!("<details><summary>The recodoo's context</summary>\n\n{}\n\n{}\n\n</details>\n\n", without_images(&intro_text), context)
    };
    let mut out = Vec::new();
    for e in entries {
        let Some(r) = e["request"].as_u64() else { continue };
        let text = reqs.get(&(r as u32)).cloned().unwrap_or_default();
        if text.is_empty() {
            continue;
        }
        let attach: Vec<(String, String)> = images(&text).into_iter().filter(|(_, p)| folder.join(p.replace('/', "\\")).is_file()).map(|(a, p)| (p, a)).collect();
        let existing = e["existing"].as_u64();
        let body = if existing.is_some() {
            format!("Mentioned again in recodoo {num:05}, \"{title}\" (request {r}):\n\n{text}\n\n---\n<sub>{made_by}.</sub>\n\n{env}\n")
        } else {
            let later = if e["later"].as_bool().unwrap_or(false) { "Filed for later: not part of the session's own work.\n\n" } else { "" };
            format!("{text}\n\n---\n{later}<sub>{made_by}. Request {r} of {total}.</sub>\n\n{context_block}{env}\n")
        };
        let title_i = e["title"].as_str().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| util::cut(text.lines().next().unwrap_or(""), 70));
        out.push((e.clone(), Draft { title: title_i, kind: kind_of(&e), body, attach, labels: labels.clone(), existing, parent: None }));
    }
    out
}

/// The parent issue's draft (the recodoo's intro and context), when it files at least [github] parent_min new ones.
fn parent_draft(folder: &Path, meta: &Value, new_ones: usize) -> Option<Draft> {
    let min = config::setting_num("github", "parent_min");
    if min <= 0.0 || (new_ones as f64) < min {
        return None;
    }
    let md = std::fs::read_to_string(folder.join(meta["file"].as_str().unwrap_or(""))).unwrap_or_default();
    let (title, intro_text) = intro(&md);
    let context = without_images(&section(&md, "Context"));
    let num = meta["recodoo"].as_u64().unwrap_or(0);
    let path = meta["github"]["path"].as_str().map(PathBuf::from);
    let label = config::setting("github", "label");
    let body = format!(
        "{}\n\n## Context\n\n{context}\n\n---\n<sub>Filed by Mindoo from recodoo {num:05} (a recorded session written up by AI1); its tracked requests are this issue's sub-issues.</sub>\n\n{}\n",
        without_images(&intro_text),
        environment(path.as_deref(), None)
    );
    Some(Draft { title: if title.is_empty() { format!("Recodoo {num:05}") } else { title }, kind: "Task".into(), body, attach: vec![], labels: if label.is_empty() { vec![] } else { vec![label] }, existing: None, parent: None })
}

/// Files a recodoo's drafts not filed yet (recodoo.json "github" "issues" get their numbers): Ok(lines to print).
pub fn post_recodoo(folder: &Path) -> Result<Vec<String>, String> {
    let mpath = folder.join("recodoo.json");
    let mut meta = util::read_json(&mpath).ok_or("no recodoo.json")?;
    let slug = meta["github"]["repo"].as_str().ok_or("this recodoo has no repository (recodoo.json github.repo)")?.to_string();
    let drafts = recodoo_drafts(folder, &meta);
    let label = config::setting("github", "label");
    ensure_label(&slug, &label);
    let new_ones = drafts.iter().filter(|(e, _)| e["existing"].is_null() && e["number"].is_null()).count();
    let mut lines = Vec::new();
    let mut parent = meta["github"]["parent"]["number"].as_u64();
    if parent.is_none() {
        if let Some(d) = parent_draft(folder, &meta, new_ones) {
            let (n, url) = file(&slug, &d, Some(folder))?;
            meta["github"]["parent"] = json!({"number": n, "url": url, "title": d.title});
            lines.push(format!("issue: #{n} {url} (the recodoo, parent of the ones below)"));
            parent = Some(n);
            pause();
        }
    }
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
                    e2["comment"] = url.clone().into();
                    lines.push(format!("issue: #{n} commented {url} (request {r}, already open)"));
                } else {
                    e2["number"] = n.into();
                    e2["url"] = url.clone().into();
                    let later = if e["later"].as_bool().unwrap_or(false) { ", for later" } else { "" };
                    lines.push(format!("issue: #{n} {url} (request {r}{later})"));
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
    meta["github"]["issues"] = posted.into();
    meta["github"]["status"] = if failed.is_empty() { "filed" } else { "failed" }.into();
    let _ = util::write_json(&mpath, &meta);
    write_section(folder, &meta);
    if failed.is_empty() { Ok(lines) } else { Err(format!("{} (filed: {})", failed.join("; "), lines.len())) }
}

/// issues.md: the drafts as they would be filed, for the user to read first.
fn write_drafts_md(folder: &Path, meta: &Value) -> PathBuf {
    let slug = meta["github"]["repo"].as_str().unwrap_or("");
    let mut t = format!("# Issues to file in {slug}\n\nDrafted by Mindoo from this recodoo; not filed yet. To file them as they are: `post-issues.cmd`, or `mindoo.exe gh post-recodoo \"{}\"`. Change them in recodoo.json (`github.issues`) and the recodoo's Requests first if needed.\n\n", folder.display());
    let drafts = recodoo_drafts(folder, meta);
    if let Some(p) = parent_draft(folder, meta, drafts.iter().filter(|(e, _)| e["existing"].is_null()).count()) {
        t.push_str(&format!("## Parent: {}\n\n{}\n\n", p.title, p.body));
    }
    for (e, d) in drafts {
        let what = match d.existing {
            Some(n) => format!("Comment on #{n}"),
            None => format!("{} · {}", d.title, if d.kind.is_empty() { "issue" } else { &d.kind }),
        };
        t.push_str(&format!("## Request {}: {what}\n\n{}\n\n", e["request"], d.body));
    }
    let p = folder.join("issues.md");
    let _ = std::fs::write(&p, t);
    let _ = std::fs::write(
        folder.join("post-issues.cmd"),
        format!("@echo off\r\nrem Files this recodoo's issues (see issues.md).\r\n\"{}\" gh post-recodoo \"%~dp0.\" | more\r\npause\r\n", mindoo_exe()),
    );
    p
}

/// The recodoo's "GitHub" section, made again from recodoo.json "github" (between its markers).
fn write_section(folder: &Path, meta: &Value) {
    let mdp = folder.join(meta["file"].as_str().unwrap_or(""));
    let Ok(md) = std::fs::read_to_string(&mdp) else { return };
    let text = section_text(folder, meta);
    let md = if let (Some(a), Some(b)) = (md.find(MARK_START), md.find(MARK_END)) {
        format!("{}{}{}", &md[..a], text, &md[b + MARK_END.len()..])
    } else {
        let at = md.find("\n\n---\n\nRaw stream").unwrap_or(md.len());
        format!("{}\n\n{}{}", md[..at].trim_end(), text, &md[at..])
    };
    let _ = std::fs::write(&mdp, md);
}

fn section_text(folder: &Path, meta: &Value) -> String {
    let all = templates();
    let g = &meta["github"];
    let slug = g["repo"].as_str().unwrap_or("");
    let path = g["path"].as_str().unwrap_or("");
    let exe = mindoo_exe();
    let mut out = vec![tpl(
        &all,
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
    let done = tpl(&all, "issues-done", &[("MINDOO", &exe), ("REPO", slug), ("PATH", path)]);
    match g["status"].as_str().unwrap_or("") {
        "filed" | "failed" => {
            let mut list = Vec::new();
            if let Some(p) = g["parent"]["number"].as_u64() {
                list.push(format!("  - #{p} {} (the parent: this recodoo) {}", g["parent"]["title"].as_str().unwrap_or(""), g["parent"]["url"].as_str().unwrap_or("")));
            }
            for e in &issues {
                let r = e["request"].as_u64().unwrap_or(0);
                if let Some(n) = e["number"].as_u64() {
                    let later = if e["later"].as_bool().unwrap_or(false) { ", filed for later: don't carry it out now" } else { "" };
                    list.push(format!("  - #{n} {} (request {r}{later}) {}", e["title"].as_str().unwrap_or(""), e["url"].as_str().unwrap_or("")));
                } else if let (Some(n), Some(c)) = (e["existing"].as_u64(), e["comment"].as_str()) {
                    list.push(format!("  - #{n} (request {r}: already open; the request was added to it as a comment) {c}"));
                } else if let Some(err) = e["error"].as_str() {
                    list.push(format!("  - request {r}: not filed ({})", util::cut(err, 120)));
                }
            }
            out.push(tpl(&all, "issues-filed", &[("LIST", &list.join("\n"))]));
            if g["status"] == "failed" {
                out.push(tpl(&all, "issues-failed", &[("MINDOO", &exe), ("FOLDER", &folder.display().to_string())]));
            }
            out.push(done);
        }
        "review" => {
            out.push(tpl(
                &all,
                "issues-review",
                &[("WHY", g["review"].as_str().unwrap_or("")), ("DRAFTS", &folder.join("issues.md").display().to_string()), ("MINDOO", &exe), ("FOLDER", &folder.display().to_string())],
            ));
            out.push(done);
        }
        "none" => out.push(tpl(&all, "issues-none", &[])),
        _ => {}
    }
    format!("{MARK_START}\n{}\n{MARK_END}", out.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n"))
}

/// After the recodoo's folder is made (both stages): the repository and branch go into its recodoo.json ("github")
/// and its GitHub section, and with Issues on the tracked requests are filed (or drafted for the user to read first).
/// `ai1_meta`: AI1's recodoo.json. Returns the lines `process --file` prints (issue: / issues-review:), and a short
/// summary for the notification ("" when nothing was done).
pub fn after_folder(info: &Value, raw: &Path, folder: &Path, ai1_meta: &Value, log: &dyn Fn(&str)) -> (Vec<String>, String) {
    let issues = info["issues"].as_bool().unwrap_or(false);
    let pick = parse_pick(info["branch"].as_str().unwrap_or(""));
    if !issues && pick == Pick::Auto {
        return (vec![], String::new());
    }
    let mpath = folder.join("recodoo.json");
    let Some(mut meta) = util::read_json(&mpath) else { return (vec![], String::new()) };
    let project = meta["project"].as_str().unwrap_or("").to_string();
    let ai1 = &ai1_meta["github"];
    let Some(repo) = which_repo(&project, &pick, ai1, meta["cwd"].as_str().unwrap_or("")) else {
        log(&format!("github: no repository for project {project} (user.ini [repo ...]); nothing filed"));
        return (vec![], String::new());
    };
    let snap = snapshot_of(raw);
    let s = snap_repo(&snap, &repo.slug);
    let co = Checkout {
        branch: s.and_then(|s| s["branch"].as_str()).map(String::from).or_else(|| repo.dir().and_then(checkout).map(|c| c.branch)).unwrap_or_default(),
        head: s.and_then(|s| s["head"].as_str()).unwrap_or("").into(),
        dirty: s.and_then(|s| s["dirty"].as_u64()).unwrap_or(0) as usize,
        default: s.and_then(|s| s["default"].as_str()).map(String::from).or_else(|| repo.dir().map(default_branch)).unwrap_or_else(|| "main".into()),
    };
    let all = templates();
    let (mut text, new) = branch_line(&all, &pick, ai1["branch"].as_str().unwrap_or(""), &co, meta["name"].as_str().unwrap_or("recodoo"));
    let mut g = json!({
        "repo": repo.slug, "path": repo.path.as_ref().map(|p| p.display().to_string()), "checked_out": co.branch, "dirty": co.dirty,
        "default": co.default, "pick": info["branch"], "ai1_branch": ai1["branch"], "issues_switch": issues, "issues": issue_entries(ai1),
    });
    if let Some(n) = &new {
        g["new_branch"] = n.clone().into();
    }
    let mut lines = Vec::new();
    let mut summary = String::new();
    if issues && repo.files_issues() && !issue_entries(ai1).is_empty() {
        let vis = visibility(&repo.slug).unwrap_or_else(|e| format!("unknown ({})", util::cut(&e, 80)));
        g["visibility"] = vis.clone().into();
        let review = if repo.issues == "ask" {
            Some("the user's settings ask to see them first".to_string())
        } else if vis != "PRIVATE" {
            Some(format!("the repository is {}: the user reads them first", vis.to_lowercase()))
        } else {
            None
        };
        g["branch_text"] = text.clone().into();
        meta["github"] = g;
        let _ = util::write_json(&mpath, &meta);
        match review {
            Some(why) => {
                meta["github"]["status"] = "review".into();
                meta["github"]["review"] = why.clone().into();
                let _ = util::write_json(&mpath, &meta);
                let p = write_drafts_md(folder, &meta);
                write_section(folder, &meta);
                lines.push(format!("issues-review: {} ({why})", p.display()));
                summary = format!("{} issue(s) drafted for {} (not filed: {why})", issue_entries(ai1).len(), repo.slug);
                log(&format!("github: drafts for {}, not filed ({why})", repo.slug));
            }
            None => match post_recodoo(folder) {
                Ok(l) => {
                    log(&format!("github: filed in {}: {}", repo.slug, l.join(" | ")));
                    summary = format!("{} issue(s) filed in {}", l.len(), repo.slug);
                    lines.extend(l);
                }
                Err(why) => {
                    log(&format!("github: filing failed: {why}"));
                    let p = write_drafts_md(folder, &util::read_json(&mpath).unwrap_or(meta.clone()));
                    lines.push(format!("issues-failed: {} ({})", p.display(), util::cut(&why, 200)));
                    summary = format!("filing the issues failed ({})", util::cut(&why, 80));
                }
            },
        }
        // a new branch linked to the first issue
        if let (Some(n), Some(first)) = (&new, util::read_json(&mpath).and_then(|m| m["github"]["issues"].as_array().and_then(|a| a.iter().find_map(|e| e["number"].as_u64())))) {
            text.push(' ');
            text.push_str(&oneline(tpl(&all, "branch-link", &[("FIRST", &first.to_string()), ("REPO", &repo.slug), ("NAME", n), ("DEFAULT", &co.default)])));
            if let Some(mut m) = util::read_json(&mpath) {
                m["github"]["branch_text"] = text.into();
                let _ = util::write_json(&mpath, &m);
                write_section(folder, &m);
            }
        }
    } else {
        if issues {
            g["status"] = if repo.files_issues() { "none" } else { "off" }.into();
        }
        g["branch_text"] = text.into();
        meta["github"] = g;
        let _ = util::write_json(&mpath, &meta);
        write_section(folder, &meta);
    }
    (lines, summary)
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
        t.push_str(&format!("\n\n{}", note.trim()));
    }
    t
}

/// mindoo gh <command>: see `usage`.
pub fn main(args: &[String]) -> i32 {
    let usage = "mindoo gh repos [--json]                      the user's repositories (user.ini [repo ...]) and their checkouts\n\
                 mindoo gh branches <PROJECT>                   the menu's Branch list for a project\n\
                 mindoo gh issues --repo <owner/name>           its open issues\n\
                 mindoo gh env [--path <checkout>] [--app <x>]  the environment line put in issues\n\
                 mindoo gh post <drafts.json> [--yes]           files the issues of a drafts file (gh-i); numbers written back\n\
                 mindoo gh done <drafts.json> [n ...] [--note <text>] [--open]\n\
                 mindoo gh done --repo <owner/name> [--path <checkout>] [--since <sha>] <n> ... [--note <text>] [--open]\n\
                 \x20                                              comments (branch, commits, note) and closes (--open: only comments)\n\
                 mindoo gh post-recodoo <recodoo folder>         files a recodoo's drafted issues (after the user read issues.md)";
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
                say(&format!("no repositories: add [repo <owner>/<name>] sections (project, path, issues) to {}", config::user_ini().display()));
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
        "post" => post_drafts(rest),
        "done" => done(rest),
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
/// `{"repo": "owner/name", "path": "<checkout>" (optional: user.ini's), "by": "Claude Opus 5.5 (xhigh)", "app": "<name
/// version>" (optional), "labels": [...] (optional, every issue), "issues": [{"title", "type", "body", "images":
/// [paths], "labels": [...], "existing": n (a comment on #n instead), "later": bool}]}`.
/// Each issue gets "number" and "url" (or "comment"), the file "head" and "branch" (for `done`). A public repository,
/// or one set to issues=ask, needs --yes (the user has read the drafts); issues=off refuses.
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
        say(&format!("refused: issues are off for {slug} (user.ini)"));
        return 4;
    }
    let path = j["path"].as_str().map(PathBuf::from).or_else(|| known.as_ref().and_then(|r| r.path.clone()));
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
            Some(_) => format!("{user_text}\n\n---\n<sub>Added with gh-i by {by}: the user's request, lightly edited.</sub>\n\n{env}\n"),
            None => format!("{user_text}\n\n---\n{later}<sub>Filed with gh-i by {by}: the user's request, lightly edited.</sub>\n\n{env}\n"),
        };
        let d = Draft { title: e["title"].as_str().unwrap_or("").trim().to_string(), kind: kind_of(&e), body, attach, labels: lab, existing, parent: None };
        if d.title.is_empty() && existing.is_none() {
            say(&format!("error: issue {} has no title", i + 1));
            code = 1;
            continue;
        }
        match file(&slug, &d, None) {
            Ok((n, url)) => {
                if existing.is_some() {
                    j["issues"][i]["comment"] = url.clone().into();
                    say(&format!("#{n} commented: {url}"));
                } else {
                    j["issues"][i]["number"] = n.into();
                    j["issues"][i]["url"] = url.clone().into();
                    say(&format!("#{n} {url} {}", d.title));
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
/// drafts were filed, a note) and closes them (`--open`: only comments).
fn done(args: &[String]) -> i32 {
    let note = arg_val(args, "--note").unwrap_or_default();
    let keep_open = args.iter().any(|a| a == "--open");
    // the values of options are not issue numbers or files
    let mut free: Vec<&String> = Vec::new();
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
            continue;
        }
        if matches!(a.as_str(), "--note" | "--repo" | "--path" | "--since") {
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
        say("usage: mindoo gh done <drafts.json> [n ...] | --repo <owner/name> <n> ... [--path <checkout>] [--note <text>] [--open]");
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
        let body = done_comment(path.as_deref(), &slug, since.as_deref(), *n, &note);
        let r = if keep_open {
            gh(&strs(&["issue", "comment", &n.to_string(), "--repo", &slug, "--body-file", "-"]), Some(&body), None)
        } else {
            gh(&strs(&["issue", "close", &n.to_string(), "--repo", &slug, "--reason", "completed", "--comment", &body]), None, None)
        };
        match r {
            Ok(_) => {
                say(&format!("#{n} {}", if keep_open { "commented" } else { "closed" }));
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
        let r = repo_from(" Me/App ", &[("project".into(), "umod".into()), ("path".into(), r"C:\X".into()), ("issues".into(), "Ask".into())]);
        assert_eq!((r.slug.as_str(), r.project.as_str(), r.issues.as_str(), r.short()), ("Me/App", "UMOD", "ask", "App"));
        assert_eq!(repo_from("a/b", &[]).issues, "on");
        assert!(!repo_from("a/b", &[("issues".into(), "off".into())]).files_issues());
    }

    const MD: &str = "---\nrecodoo: 00012\n---\n\n# Fix the popup\n\nThe user wants the popup to behave.\n\n## Context\n- Umodo in `C:\\WORKSPACE\\UMOD`\n  ![the popup](screenshots/f0001.jpg)\n\n## Requests\n1. Close the popup on Esc.\n   Now Esc does nothing.\n   ![the popup open](screenshots/f0002-crop.jpg)\n2. Remember its size.\n10. A tenth one.\n\n## Notes\n- sure.\n\n<!-- mindoo:github -->\n## GitHub\n- x\n<!-- /mindoo:github -->\n\n---\n\nRaw stream (...): `O:\\x`\n";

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
        assert_eq!(without_images(&section(MD, "Context")), "- Umodo in `C:\\WORKSPACE\\UMOD`\n  *(screenshot: the popup)*");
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
            "issues-none", "issues-done",
        ] {
            assert!(!tpl(&real, k, &[]).is_empty(), "recodoo-github.md has no {k}");
        }
    }

    #[test]
    fn branch_choices() {
        let all = templates();
        let co = Checkout { branch: "work".into(), head: "abc".into(), dirty: 2, default: "main".into() };
        let (t, new) = branch_line(&all, &Pick::Auto, "current", &co, "fix-popup");
        assert!(t.contains("`work`") && new.is_none() && !t.contains("Switch"), "{t}");
        let (t, new) = branch_line(&all, &Pick::Auto, "main", &co, "fix-popup");
        assert_eq!(new.as_deref(), Some("fix-popup"), "{t}");
        let (t, new) = branch_line(&all, &Pick::Branch { repo: "a/b".into(), name: "main".into() }, "", &co, "x");
        assert!(t.contains("allowed") && new.is_none() && t.contains("`work`"), "{t}");
        let (t, new) = branch_line(&all, &Pick::New, "new:Popup closes on Esc", &co, "x");
        assert_eq!(new.as_deref(), Some("popup-closes-on-esc"), "{t}");
        let main_co = Checkout { branch: "main".into(), ..co.clone() };
        let (_, new) = branch_line(&all, &Pick::Auto, "current", &main_co, "fix-popup");
        assert_eq!(new.as_deref(), Some("fix-popup"));
    }
}

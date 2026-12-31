//! "Check for updates": looks at the newest release on GitHub, downloads its .deb
//! and installs it with your password (through pkexec, which shows the password box).
//!
//! Network work is done by the `curl` program, so Ward's TXT needs no web code of its own.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The GitHub repository releases come from.
pub const REPO: &str = "Triqstr/my-txt";

/// This program's version, from Cargo.toml.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// One release on GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// The tag, such as "v0.4.0" or "v0.4.1-beta.1".
    pub tag: String,
    pub version: Version,
    /// Download address of the .deb file.
    pub deb_url: String,
    /// The .deb file's name.
    pub deb_name: String,
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckResult {
    UpToDate { latest: String },
    NewVersion(Release),
}

/// A version number such as 0.4.1, or a test version such as 0.4.1-beta.2.
/// A test version comes before the finished version with the same numbers:
/// 0.4.1-beta.1 < 0.4.1-beta.2 < 0.4.1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// The part after '-', such as ["beta", 2]. Empty for a finished version.
    pub pre: Vec<PreId>,
}

/// One dot-separated piece of a test-version label. Numbers sort before words.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum PreId {
    Num(u64),
    Text(String),
}

impl Version {
    /// True for a test version (one with a "-something" part).
    pub fn is_test(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater, // finished beats test version
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Reads "v1.2.3", "1.2.3", "1.2" or "v1.2.3-beta.1". Anything after '+' is ignored.
pub fn parse_version(s: &str) -> Option<Version> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let s = s.split('+').next()?;
    let (core, pre) = match s.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (s, None),
    };
    let mut parts = core.split('.').map(|p| p.parse::<u64>());
    let major = parts.next()?.ok()?;
    let minor = parts.next().unwrap_or(Ok(0)).ok()?;
    let patch = parts.next().unwrap_or(Ok(0)).ok()?;
    if parts.next().is_some() {
        return None;
    }
    let mut ids = Vec::new();
    if let Some(pre) = pre {
        for id in pre.split('.') {
            if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                return None;
            }
            ids.push(match id.parse::<u64>() {
                Ok(n) if id.chars().all(|c| c.is_ascii_digit()) => PreId::Num(n),
                _ => PreId::Text(id.to_ascii_lowercase()),
            });
        }
    }
    Some(Version { major, minor, patch, pre: ids })
}

/// The CPU type in Debian's words, used to pick the right .deb.
pub fn debian_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "i386",
        "arm" => "armhf",
        other => other,
    }
}

/// Reads one release from GitHub's answer.
fn release_from(v: &serde_json::Value, arch: &str) -> Result<Release, String> {
    let tag = v["tag_name"].as_str().ok_or("A release has no version tag")?.to_string();
    let version = parse_version(&tag).ok_or_else(|| format!("Can't read the version in tag \"{tag}\""))?;
    let assets = v["assets"].as_array().cloned().unwrap_or_default();
    let debs: Vec<(String, String)> = assets
        .iter()
        .filter_map(|a| Some((a["name"].as_str()?.to_string(), a["browser_download_url"].as_str()?.to_string())))
        .filter(|(name, _)| name.ends_with(".deb"))
        .collect();
    // Prefer a .deb built for this computer; otherwise one marked "all".
    let pick = debs
        .iter()
        .find(|(name, _)| name.ends_with(&format!("_{arch}.deb")))
        .or_else(|| debs.iter().find(|(name, _)| name.ends_with("_all.deb")))
        .ok_or_else(|| format!("Release {tag} has no .deb file for this computer ({arch})"))?;
    if !pick.1.starts_with("https://") {
        return Err("The download address is not secure (https)".into());
    }
    Ok(Release { tag, version, deb_url: pick.1.clone(), deb_name: pick.0.clone() })
}

/// Picks the newest usable release from GitHub's list of releases.
///
/// Test versions (marked "pre-release" on GitHub, or with a "-beta"-style tag)
/// are only considered when `include_tests` is true.
pub fn pick_release(json: &str, arch: &str, include_tests: bool) -> Result<Release, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("GitHub sent something unexpected: {e}"))?;
    let list = v.as_array().ok_or("GitHub sent something unexpected (not a list of releases)")?;
    let mut best: Option<Release> = None;
    let mut last_error = None;
    for item in list {
        if item["draft"].as_bool() == Some(true) {
            continue;
        }
        let marked_test = item["prerelease"].as_bool() == Some(true);
        match release_from(item, arch) {
            Ok(r) => {
                if !include_tests && (marked_test || r.version.is_test()) {
                    continue;
                }
                if best.as_ref().is_none_or(|b| r.version > b.version) {
                    best = Some(r);
                }
            }
            Err(e) => last_error = Some(e),
        }
    }
    best.ok_or_else(|| match (list.is_empty(), last_error) {
        (false, Some(e)) => e,
        _ if include_tests => "No releases found on GitHub yet".to_string(),
        _ => "No finished releases found on GitHub yet".to_string(),
    })
}

/// Compares a release with the running version.
pub fn compare(release: Release, current: &str) -> CheckResult {
    match parse_version(current) {
        Some(cur) if release.version > cur => CheckResult::NewVersion(release),
        _ => CheckResult::UpToDate { latest: release.tag },
    }
}

/// A .deb name is only allowed to be a plain file name.
fn safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "._+-~".contains(c))
}

fn curl(args: &[&str]) -> io::Result<Vec<u8>> {
    let out = Command::new("curl")
        .args(["--fail", "--silent", "--show-error", "--location", "--max-time", "120"])
        .args(["--user-agent", "my-txt-updater"])
        .args(args)
        .output()
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                io::Error::other("The curl program is missing. Install it with: sudo apt install curl")
            } else {
                e
            }
        })?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if err.contains("404") {
            Err(io::Error::other("Couldn't find Ward's TXT on GitHub (is the repository public?)"))
        } else {
            Err(io::Error::other(format!("Could not reach GitHub: {err}")))
        }
    }
}

/// Asks GitHub for the newest release. With `include_tests`, test versions count too.
/// Runs `curl`, so call it off the main thread.
pub fn check(include_tests: bool) -> Result<CheckResult, String> {
    // MYTXT_UPDATE_URL lets a test point the check at a pretend server.
    let url = std::env::var("MYTXT_UPDATE_URL")
        .unwrap_or_else(|_| format!("https://api.github.com/repos/{REPO}/releases?per_page=30"));
    let body = curl(&["--header", "Accept: application/vnd.github+json", &url]).map_err(|e| e.to_string())?;
    let release = pick_release(&String::from_utf8_lossy(&body), debian_arch(), include_tests)?;
    Ok(compare(release, CURRENT_VERSION))
}

/// Downloads the release's .deb into a fresh temporary folder and returns its path.
pub fn download(release: &Release) -> Result<PathBuf, String> {
    if !safe_file_name(&release.deb_name) {
        return Err(format!("Unexpected file name \"{}\"", release.deb_name));
    }
    let dir = std::env::temp_dir().join(format!("my-txt-update-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(&release.deb_name);
    let path_str = path.to_string_lossy().to_string();
    curl(&["--output", &path_str, &release.deb_url]).map_err(|e| e.to_string())?;
    Ok(path)
}

/// The command that installs a downloaded .deb as administrator.
pub fn install_command(deb: &Path) -> Command {
    let mut cmd = Command::new("pkexec");
    cmd.args(["apt-get", "install", "-y"]).arg(deb);
    cmd
}

/// Installs the .deb. pkexec shows the password box. Blocks until done.
pub fn install(deb: &Path) -> Result<(), String> {
    let out = install_command(deb).output().map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            "The pkexec program is missing. Install it with: sudo apt install pkexec".to_string()
        } else {
            e.to_string()
        }
    })?;
    install_outcome(out.status.code(), &String::from_utf8_lossy(&out.stderr))
}

/// Turns pkexec's exit code into a message.
fn install_outcome(code: Option<i32>, stderr: &str) -> Result<(), String> {
    let stderr = stderr.trim();
    match code {
        Some(0) => Ok(()),
        // pkexec: 126 = the password box was closed.
        Some(126) => Err("The update was cancelled (no password given)".into()),
        // pkexec: 127 = not allowed, or the password service isn't running.
        Some(127) if stderr.is_empty() => Err("The update was not allowed".into()),
        Some(127) => Err(format!("Could not ask for your password: {stderr}")),
        _ => Err(format!("Installing failed: {stderr}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        parse_version(s).unwrap()
    }

    fn asset(tag: &str, file_version: &str, arch: &str) -> String {
        format!(
            r#"{{"name": "my-txt_{file_version}-1_{arch}.deb", "browser_download_url": "https://github.com/Triqstr/my-txt/releases/download/{tag}/my-txt_{file_version}-1_{arch}.deb"}}"#
        )
    }

    /// A pretend GitHub answer: newest first, like GitHub sends it.
    fn releases_json() -> String {
        format!(
            r#"[
            {{"tag_name": "v0.5.1-beta.2", "prerelease": true, "draft": false, "assets": [{}]}},
            {{"tag_name": "v0.6.0", "prerelease": false, "draft": true, "assets": [{}]}},
            {{"tag_name": "v0.5.0", "prerelease": false, "draft": false, "assets": [{}, {}, {{"name": "notes.txt", "browser_download_url": "https://example.com/notes.txt"}}]}},
            {{"tag_name": "v0.5.1-beta.1", "prerelease": true, "draft": false, "assets": [{}]}},
            {{"tag_name": "v0.4.0", "prerelease": false, "draft": false, "assets": [{}]}}
        ]"#,
            asset("v0.5.1-beta.2", "0.5.1.beta.2", "amd64"),
            asset("v0.6.0", "0.6.0", "amd64"),
            asset("v0.5.0", "0.5.0", "arm64"),
            asset("v0.5.0", "0.5.0", "amd64"),
            asset("v0.5.1-beta.1", "0.5.1.beta.1", "amd64"),
            asset("v0.4.0", "0.4.0", "amd64"),
        )
    }

    #[test]
    fn versions_are_read_from_tags() {
        assert_eq!(v("v0.4.0"), Version { major: 0, minor: 4, patch: 0, pre: vec![] });
        assert_eq!(v("1.2.3"), Version { major: 1, minor: 2, patch: 3, pre: vec![] });
        assert_eq!(v("V2.0"), Version { major: 2, minor: 0, patch: 0, pre: vec![] });
        assert_eq!(v("v1.0.0-beta.2").pre, vec![PreId::Text("beta".into()), PreId::Num(2)]);
        assert_eq!(v("1.0.0+build5"), v("1.0.0"));
        assert_eq!(parse_version("latest"), None);
        assert_eq!(parse_version("1.2.3.4"), None);
        assert_eq!(parse_version("1.0.0-"), None);
        assert_eq!(parse_version("1.0.0-beta..1"), None);
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn version_numbers_compare_as_numbers_not_text() {
        // 0.10.0 is newer than 0.9.0 even though "1" < "9" as text.
        assert!(v("0.10.0") > v("0.9.0"));
        assert!(v("0.4.1-beta.10") > v("0.4.1-beta.9"));
    }

    #[test]
    fn test_versions_come_before_the_finished_version() {
        assert!(v("0.4.1-beta.1") < v("0.4.1-beta.2"));
        assert!(v("0.4.1-beta.2") < v("0.4.1"));
        assert!(v("0.4.1-beta.1") > v("0.4.0"));
        assert!(v("0.4.1-alpha") < v("0.4.1-beta"));
        assert!(v("0.4.1-beta") < v("0.4.1-beta.1"));
        assert!(v("0.4.1-beta.1").is_test());
        assert!(!v("0.4.1").is_test());
    }

    #[test]
    fn normal_users_get_the_newest_finished_release() {
        let r = pick_release(&releases_json(), "amd64", false).unwrap();
        assert_eq!(r.tag, "v0.5.0"); // not the beta, and not the unpublished draft
        assert_eq!(r.deb_name, "my-txt_0.5.0-1_amd64.deb");
    }

    #[test]
    fn testers_get_the_newest_test_version() {
        let r = pick_release(&releases_json(), "amd64", true).unwrap();
        assert_eq!(r.tag, "v0.5.1-beta.2");
        assert_eq!(r.deb_name, "my-txt_0.5.1.beta.2-1_amd64.deb");
    }

    #[test]
    fn a_tester_is_moved_on_to_the_finished_version() {
        let json = format!(
            r#"[{{"tag_name": "v0.5.1", "prerelease": false, "assets": [{}]}},
                {{"tag_name": "v0.5.1-beta.2", "prerelease": true, "assets": [{}]}}]"#,
            asset("v0.5.1", "0.5.1", "amd64"),
            asset("v0.5.1-beta.2", "0.5.1.beta.2", "amd64")
        );
        let r = pick_release(&json, "amd64", true).unwrap();
        assert!(matches!(compare(r, "0.5.1-beta.2"), CheckResult::NewVersion(n) if n.tag == "v0.5.1"));
    }

    #[test]
    fn a_tag_with_a_test_label_counts_as_a_test_even_if_not_marked() {
        let json = format!(
            r#"[{{"tag_name": "v0.9.0-rc.1", "prerelease": false, "assets": [{}]}}]"#,
            asset("v0.9.0-rc.1", "0.9.0.rc.1", "amd64")
        );
        assert!(pick_release(&json, "amd64", false).is_err());
        assert_eq!(pick_release(&json, "amd64", true).unwrap().tag, "v0.9.0-rc.1");
    }

    #[test]
    fn the_deb_for_this_computer_is_picked() {
        let r = pick_release(&releases_json(), "arm64", false).unwrap();
        assert_eq!(r.deb_name, "my-txt_0.5.0-1_arm64.deb");
    }

    #[test]
    fn no_release_or_no_matching_deb_is_an_error() {
        let err = pick_release(&releases_json(), "riscv64", false).unwrap_err();
        assert!(err.contains("no .deb"), "{err}");
        assert!(pick_release("[]", "amd64", false).unwrap_err().contains("No finished releases"));
        assert!(pick_release("[]", "amd64", true).unwrap_err().contains("No releases"));
    }

    #[test]
    fn bad_answers_from_github_are_errors_not_crashes() {
        assert!(pick_release("not json", "amd64", false).is_err());
        assert!(pick_release(r#"{"message": "Not Found"}"#, "amd64", false).is_err());
        assert!(pick_release(r#"[{"tag_name": "nightly", "assets": []}]"#, "amd64", true).is_err());
    }

    #[test]
    fn insecure_download_address_is_refused() {
        let json = r#"[{"tag_name": "v9.0.0", "assets": [
            {"name": "my-txt_9.0.0-1_amd64.deb", "browser_download_url": "http://evil.example/x.deb"}]}]"#;
        assert!(pick_release(json, "amd64", false).unwrap_err().contains("https"));
    }

    #[test]
    fn newer_release_is_offered_and_same_or_older_is_not() {
        let r = pick_release(&releases_json(), "amd64", false).unwrap();
        assert!(matches!(compare(r.clone(), "0.4.9"), CheckResult::NewVersion(_)));
        assert_eq!(compare(r.clone(), "0.5.0"), CheckResult::UpToDate { latest: "v0.5.0".into() });
        assert_eq!(compare(r, "0.6.0"), CheckResult::UpToDate { latest: "v0.5.0".into() });
    }

    #[test]
    fn current_version_is_readable() {
        assert!(parse_version(CURRENT_VERSION).is_some());
    }

    #[test]
    fn only_plain_file_names_are_downloaded() {
        assert!(safe_file_name("my-txt_0.5.0-1_amd64.deb"));
        assert!(!safe_file_name("../../etc/passwd"));
        assert!(!safe_file_name("a b.deb"));
        assert!(!safe_file_name(".hidden.deb"));
        assert!(!safe_file_name(""));
    }

    #[test]
    fn install_messages_are_clear() {
        assert_eq!(install_outcome(Some(0), ""), Ok(()));
        assert!(install_outcome(Some(126), "").unwrap_err().contains("cancelled"));
        assert!(install_outcome(Some(127), "").unwrap_err().contains("not allowed"));
        let e = install_outcome(Some(127), "Error getting authority").unwrap_err();
        assert!(e.contains("password") && e.contains("authority"), "{e}");
        assert!(install_outcome(Some(100), "E: broken").unwrap_err().contains("E: broken"));
    }

    #[test]
    fn install_uses_pkexec_and_apt() {
        let cmd = install_command(Path::new("/tmp/x/my-txt_1.0.0-1_amd64.deb"));
        assert_eq!(cmd.get_program(), "pkexec");
        let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy().to_string()).collect();
        assert_eq!(args, ["apt-get", "install", "-y", "/tmp/x/my-txt_1.0.0-1_amd64.deb"]);
    }
}

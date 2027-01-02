//! Native admission for a local, disposable install. No network resolution,
//! runtime provisioning, or program selection from a URL or catalog record.
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use url::Url;

const HUB: &str = "https://api.matrixhub.io";
const HELLO: &str = "mcp_server:hello-mcp";
const DIGEST: &str = "sha256:504ce3489a042e17f1dc1b662b72c88a9dc18a1c7f5d63e170f59658eb355210";
const INVALID: &str = "Invalid or conflicting Matrix install link.";
const MISSING: &str = "No unique matching release in the local review catalog.";
const UNSUPPORTED: &str = "Only the pinned disposable hello-mcp installation is enabled.";
const FAILED: &str = "Disposable installation could not be confirmed. Check the managed runtime.";

#[derive(Clone, Debug, Serialize)]
pub struct InstallRequest {
    pub entity: String,
    pub alias: Option<String>,
    pub hub: Option<String>,
}

fn assign(slot: &mut Option<String>, value: &str) -> Result<(), &'static str> {
    if slot.as_deref().is_some_and(|s| s != value) {
        return Err(INVALID);
    }
    *slot = Some(value.to_owned());
    Ok(())
}

fn token(s: &str, extra: &str, limit: usize) -> bool {
    s.len() <= limit
        && s.starts_with(|c: char| c.is_ascii_alphanumeric())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
        && !s.contains("..")
}

pub fn parse_and_sanitize_link(link: &str) -> Result<InstallRequest, &'static str> {
    if link.len() > 2048 || link.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(INVALID);
    }
    let url = Url::parse(link).map_err(|_| INVALID)?;
    if !matches!(link.split_once('?'), Some(("matrix://install" | "matrix://install/", _)))
        || url.fragment().is_some()
    {
        return Err(INVALID);
    }
    let (mut entity, mut alias, mut hub) = (None, None, None);
    for (key, val) in url.query_pairs() {
        match key.as_ref() {
            "id" | "entity" => {
                let (name, version) = val.split_once('@').unwrap_or((&val, "0"));
                if val.len() > 256 || !token(name, "._-:", 256) || !token(version, ".-+_", 64) {
                    return Err(INVALID);
                }
                assign(&mut entity, &val)?;
            }
            "alias" if val.is_empty() || token(&val, "-_", 64) => assign(&mut alias, &val)?,
            "hub" if val == HUB || val == format!("{HUB}/") => assign(&mut hub, HUB)?,
            _ => return Err(INVALID),
        }
    }
    Ok(InstallRequest {
        entity: entity.ok_or(INVALID)?,
        alias: alias.filter(|a| !a.is_empty()),
        hub,
    })
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
struct Release {
    publisher: String,
    product_id: String,
    version: String,
    transport: String,
    artifact_digest: String,
}

#[derive(Deserialize)]
struct Evidence { status: String, release: Release }

#[derive(Deserialize)]
struct Item { id: String, version: String, evidence: Evidence }

#[derive(Deserialize)]
struct Catalog { items: Vec<Item> }

#[derive(Clone, Debug, Eq, PartialEq)]
struct Preview {
    release: Release,
    checkout: PathBuf,
    program: PathBuf,
}

impl Preview {
    fn message(&self) -> String {
        let r = &self.release;
        format!(
            "{HELLO}@{} · {} / {} · {}\n{}\nCatalog  {HUB} (local fixture, untested)\nOrigin  {}\nInstaller  {}\nRuntime  Linux, Python 3.11–3.12, mcp 1.12.4, pydantic 2.13.5\nDestination  temporary-home/lm-hello (alias lm-hello)\nPermission  copy pinned files into a temporary home, then remove them. No tool call or persistent profile change.\n\nInstall and remove this fixture?",
            r.version, r.publisher, r.product_id, r.transport, r.artifact_digest,
            self.checkout.display(), self.program.display()
        )
    }

    fn install(self, command: impl FnOnce(&Path) -> Command) -> Result<(), &'static str> {
        let r = &self.release;
        if r.version != "0.1.0" || r.artifact_digest != DIGEST {
            return Err(UNSUPPORTED);
        }
        let output = command(&self.program)
            .args(["first-call", "--checkout"]).arg(self.checkout)
            .args(["--yes", "--json"]).stdin(Stdio::null()).stderr(Stdio::null())
            .output().map_err(|_| FAILED)?;
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|_| FAILED)?;
        if !output.status.success() || report["install"] != "installed"
            || report["uninstall"] != "removed" || report["probe"] != "not_run"
            || report["alias"] != "lm-hello" || report["target"] != "temporary-home/lm-hello"
            || report["release"] != serde_json::to_value(r).map_err(|_| FAILED)?
        {
            return Err(FAILED);
        }
        Ok(())
    }
}

fn resolve(req: &InstallRequest, dir: &Path, program: Option<PathBuf>) -> Result<Preview, &'static str> {
    let (name, version) = req.entity.split_once('@')
        .map_or((req.entity.as_str(), None), |(n,v)| (n,Some(v)));
    if !matches!(name, HELLO | "hello-mcp") || req.alias.as_deref().is_some_and(|x| x != "lm-hello") {
        return Err(UNSUPPORTED);
    }
    let mut bytes = Vec::new();
    File::open(dir.join("catalog.json")).map_err(|_| MISSING)?
        .take(65537).read_to_end(&mut bytes).map_err(|_| MISSING)?;
    if bytes.len() > 65536 { return Err(MISSING); }
    let data: Catalog = serde_json::from_slice(&bytes).map_err(|_| MISSING)?;
    let mut rows = data.items.into_iter().filter(|row|
        row.id == format!("{HELLO}@{}", row.version) && version.is_none_or(|v| row.version == v));
    let row = rows.next().ok_or(MISSING)?;
    let r = row.evidence.release;
    if rows.next().is_some() || row.evidence.status != "untested" || row.version != r.version
        || !token(&r.version, ".-+_", 64) || r.transport != "stdio"
        || r.publisher != "io.github.ruslanmv" || r.product_id != "hello-mcp"
        || !r.artifact_digest.strip_prefix("sha256:").is_some_and(|h|
            h.len() == 64 && h.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return Err(MISSING);
    }
    let checkout = dir.join("hello-mcp").canonicalize().map_err(|_| MISSING)?;
    let program = program.ok_or(FAILED)?.canonicalize().map_err(|_| FAILED)?;
    if !checkout.is_dir() || !program.is_file()
        || [&checkout,&program].iter().any(|p| p.to_str().is_none_or(|s| s.chars().any(char::is_control)))
    { return Err(MISSING); }
    Ok(Preview { release: r, checkout, program })
}

#[derive(Debug, Eq, PartialEq)]
pub enum Outcome { Busy, Cancelled, Installed }

#[derive(Default)]
pub struct Gate(Mutex<()>);

impl Gate {
    fn review(&self, mut read: impl FnMut() -> Result<Preview, &'static str>,
        mut confirm: impl FnMut(&Preview) -> bool,
        install: impl FnOnce(Preview) -> Result<(), &'static str>,
    ) -> Result<Outcome, &'static str> {
        let Ok(_guard) = self.0.try_lock() else { return Ok(Outcome::Busy); };
        let mut shown = read()?;
        for _ in 0..3 {
            if !confirm(&shown) { return Ok(Outcome::Cancelled); }
            let current = read()?;
            if shown == current {
                install(shown)?;
                return Ok(Outcome::Installed);
            }
            shown = current;
        }
        Err("The release kept changing. Reopen the link to start over.")
    }

    pub fn run(&self, req: InstallRequest, dir: &Path, program: impl Fn() -> Option<PathBuf>,
        confirm: impl Fn(&str) -> bool, command: impl FnOnce(&Path) -> Command,
    ) -> Result<Outcome, &'static str> {
        // The operator supplies a stable lock file, separate from the replaceable snapshot.
        if !dir.is_absolute() { return Err(MISSING); }
        let lock = File::options().read(true).write(true).open(dir.join("review.lock")).map_err(|_| MISSING)?;
        match lock.try_lock() {
            Ok(()) => (),
            Err(std::fs::TryLockError::WouldBlock) => return Ok(Outcome::Busy),
            Err(_) => return Err("Cannot lock the local review directory."),
        }
        let outcome =
            self.review(|| resolve(&req, dir, program()), |p| confirm(&p.message()), |p| p.install(command));
        // Closing the file is not enough: a process started at this moment can briefly hold a copy of it.
        let _ = lock.unlock();
        outcome
    }
}

#[cfg(test)]
#[path = "review_checks.rs"]
mod tests;

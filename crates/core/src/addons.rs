//! Pinned optional desktop payloads. No discovery, download or child process at startup.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, String>;
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub file: String,
    pub sha256: String,
    pub bytes: u64,
    pub unpacked: u64,
    pub mounts: Vec<String>,
    pub markers: Vec<String>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Module {
    pub packages: Vec<String>,
    pub root: String,
    pub server: String,
    pub entry_marker: String,
    pub archive: String,
    pub archive_sha256: String,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub schema: u32,
    pub version: String,
    pub base_url: String,
    pub packages: BTreeMap<String, Package>,
    pub modules: BTreeMap<String, Module>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Waiting,
    Downloading,
    Verifying,
    Extracting,
    Installing,
}
#[derive(Clone, Debug)]
pub struct Progress {
    pub phase: Phase,
    pub done: u64,
    pub total: u64,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Member {
    bytes: u64,
    sha256: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u32,
    version: String,
    package: String,
    files: BTreeMap<String, Member>,
}

fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-._".contains(&b))
        && !s.starts_with('.')
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn hash_valid(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn safe(s: &str) -> bool {
    !s.is_empty()
        && s.len() < 420
        && s.split('/').all(|p| {
            let stem = p.split('.').next().unwrap_or("").to_ascii_uppercase();
            !p.is_empty()
                && ![".", ".."].contains(&p)
                && !p.ends_with(['.', ' '])
                && !p.chars().any(|c| c.is_control() || "\\:<>\"|?*".contains(c))
                && ![
                    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
                    "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
                ]
                .contains(&stem.as_str())
        })
}
fn under(path: &str, prefix: &str) -> bool {
    path == prefix || path.starts_with(&(prefix.to_owned() + "/"))
}
fn io<T>(r: std::io::Result<T>) -> Result<T> {
    r.map_err(|_| "Module storage is unavailable".into())
}
fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err("Cancelled".into())
    } else {
        Ok(())
    }
}
fn digest(path: &Path, cancel: &AtomicBool) -> Result<String> {
    let mut source = io(File::open(path))?;
    let mut h = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        check(cancel)?;
        let n = io(source.read(&mut buf))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}
// Every mutable target is below a managed cache, never a workspace or app install.
fn directory(root: &Path, rel: &str) -> Result<PathBuf> {
    if !rel.is_empty() && !safe(rel) {
        return Err("Invalid module path".into());
    }
    io(fs::create_dir_all(root))?;
    if io(fs::symlink_metadata(root))?.file_type().is_symlink() {
        return Err("Invalid module path".into());
    }
    let mut p = root.to_path_buf();
    for part in rel.split('/').filter(|p| !p.is_empty()) {
        p.push(part);
        if p.exists() {
            let m = io(fs::symlink_metadata(&p))?;
            if !m.is_dir() || m.file_type().is_symlink() {
                return Err("Invalid module path".into());
            }
        } else {
            io(fs::create_dir(&p))?;
        }
    }
    Ok(p)
}
fn plain_file(root: &Path, path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !m.file_type().is_symlink())
        && path
            .canonicalize()
            .ok()
            .zip(root.canonicalize().ok())
            .is_some_and(|(p, r)| p.starts_with(r))
}
impl Catalog {
    pub fn newer_than(&self, other: &Catalog) -> bool {
        fn rank(s: &str) -> Option<Vec<u32>> {
            let p = s
                .strip_prefix("desktop-modules-")?
                .split('.')
                .map(str::parse)
                .collect::<std::result::Result<Vec<u32>, _>>()
                .ok()?;
            (p.len() == 4).then_some(p)
        }
        rank(&self.version)
            .zip(rank(&other.version))
            .is_some_and(|(a, b)| a > b)
    }
    pub fn validate(&self) -> Result<()> {
        if self.schema != 1
            || !valid_id(&self.version)
            || self.packages.is_empty()
            || self.packages.len() > 16
            || self.modules.len() > 4
            || self.base_url
                != format!(
                    "https://github.com/wtsgold/wantotrading/releases/download/{}",
                    self.version
                )
        {
            return Err("Invalid module catalog".into());
        }
        let mut mounts: Vec<String> = Vec::new();
        for (id, p) in &self.packages {
            if !valid_id(id)
                || p.file != format!("{id}-windows-x64.zip")
                || !hash_valid(&p.sha256)
                || p.bytes == 0
                || p.bytes > 2_000_000_000
                || p.unpacked > 8_000_000_000
                || p.mounts.is_empty()
                || p.markers.is_empty()
                || p.mounts.iter().any(|s| {
                    !safe(s)
                        || !matches!(
                            s.split('/').next(),
                            Some("runtime" | "integrations" | "modules" | "sources" | "licenses")
                        )
                })
                || p.markers
                    .iter()
                    .any(|s| !safe(s) || !p.mounts.iter().any(|m| under(s, m)))
            {
                return Err("Invalid module catalog".into());
            }
            for m in &p.mounts {
                let lower = m.to_lowercase();
                if mounts.iter().any(|x| under(&lower, x) || under(x, &lower)) {
                    return Err("Overlapping module payloads".into());
                }
                mounts.push(lower);
            }
        }
        for (id, m) in &self.modules {
            if !["world-monitor", "osiris", "tick-stock-panel", "openstock"].contains(&id.as_str())
                || m.packages.is_empty()
                || m.packages.len() > 8
                || m.packages.iter().collect::<BTreeSet<_>>().len() != m.packages.len()
                || m.packages.iter().any(|p| !self.packages.contains_key(p))
                || [&m.root, &m.server, &m.entry_marker, &m.archive]
                    .iter()
                    .any(|s| !safe(s))
                || !hash_valid(&m.archive_sha256)
            {
                return Err("Invalid module catalog".into());
            }
        }
        Ok(())
    }
    pub fn root(&self, cache: &Path) -> PathBuf {
        cache.join(&self.version)
    }
    pub fn installed(&self, cache: &Path, id: &str) -> bool {
        let Some(p) = self.packages.get(id) else {
            return false;
        };
        let root = self.root(cache);
        let stamp = root.join(".installed").join(format!("{id}.json"));
        plain_file(&root, &stamp)
            && fs::read_to_string(stamp).ok().as_deref() == Some(&p.sha256)
            && p.markers.iter().all(|m| plain_file(&root, &root.join(m)))
    }
    pub fn remaining(&self, cache: &Path, module: &str) -> u64 {
        self.modules.get(module).map_or(0, |m| {
            m.packages
                .iter()
                .filter(|p| !self.installed(cache, p))
                .map(|p| self.packages[p].bytes)
                .sum()
        })
    }
    pub fn ready(&self, cache: &Path, module: &str) -> bool {
        self.modules
            .get(module)
            .is_some_and(|m| m.packages.iter().all(|p| self.installed(cache, p)))
    }
    pub fn bundle_index(&self) -> serde_json::Value {
        let modules: BTreeMap<_,_>=self.modules.iter().map(|(id,m)|(id,serde_json::json!({"root":m.root,"server":m.server,"entry_marker":m.entry_marker,"archive":m.archive,"archive_sha256":m.archive_sha256}))).collect();
        serde_json::json!({"schema":1,"node":"runtime/node/node.exe","python":"runtime/python/python.exe","mongo":"runtime/mongo/mongod.exe","modules":modules})
    }
}

/// Only published release catalogs from the product's own repository are trusted.
/// This reads small metadata; it never downloads or installs an application pack.
pub fn check_latest(current: &Catalog) -> Result<Option<Catalog>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent("wantotrading-module-updater")
        .build()
        .into();
    let mut response = agent
        .get("https://api.github.com/repos/wtsgold/wantotrading/releases?per_page=30")
        .call()
        .map_err(|_| "Could not check module updates")?;
    let mut data = String::new();
    io(response
        .body_mut()
        .as_reader()
        .take(2 * 1024 * 1024)
        .read_to_string(&mut data))?;
    let releases: serde_json::Value = serde_json::from_str(&data).map_err(|_| "Invalid module release list")?;
    let mut candidates = Vec::new();
    for release in releases.as_array().ok_or("Invalid module release list")? {
        let Some(tag) = release["tag_name"]
            .as_str()
            .filter(|s| valid_id(s) && s.starts_with("desktop-modules-"))
        else {
            continue;
        };
        if release["draft"] != false
            || !release["assets"]
                .as_array()
                .is_some_and(|assets| assets.iter().any(|asset| asset["name"] == "module-catalog.json"))
        {
            continue;
        }
        let mut candidate = current.clone();
        candidate.version = tag.to_owned();
        if candidate.newer_than(current) {
            candidates.push(candidate);
        }
    }
    candidates.sort_by(|a, b| {
        if a.newer_than(b) {
            std::cmp::Ordering::Greater
        } else if b.newer_than(a) {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Equal
        }
    });
    let Some(candidate) = candidates.last() else {
        return Ok(None);
    };
    let url = format!(
        "https://github.com/wtsgold/wantotrading/releases/download/{}/module-catalog.json",
        candidate.version
    );
    let mut response = agent.get(&url).call().map_err(|_| "Could not check module updates")?;
    let mut bytes = Vec::new();
    io(response
        .body_mut()
        .as_reader()
        .take(1024 * 1024)
        .read_to_end(&mut bytes))?;
    let catalog: Catalog = serde_json::from_slice(&bytes).map_err(|_| "Invalid module update catalog")?;
    catalog.validate()?;
    if catalog.version != candidate.version || !catalog.newer_than(current) {
        return Err("Invalid module update version".into());
    }
    Ok(Some(catalog))
}

fn fetch(url: &str, target: &Path, package: &Package, cancel: &AtomicBool, progress: &dyn Fn(u64)) -> Result<()> {
    if target.exists() && !plain_file(target.parent().unwrap(), target) {
        return Err("Invalid module path".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .build()
        .into();
    let mut failures = 0;
    loop {
        check(cancel)?;
        let done = fs::metadata(target).map_or(0, |m| m.len());
        if done == package.bytes {
            return Ok(());
        }
        if done > package.bytes {
            io(fs::remove_file(target))?;
            continue;
        }
        let end = (done + 4 * 1024 * 1024).min(package.bytes) - 1;
        let response = agent
            .get(url)
            .header("Range", format!("bytes={done}-{end}"))
            .config()
            .timeout_global(Some(Duration::from_secs(90)))
            .build()
            .call();
        let mut response = match response {
            Ok(r) => r,
            Err(ureq::Error::StatusCode(404)) => return Err("Module download has not been published".into()),
            Err(_) => {
                failures += 1;
                if failures >= 4 {
                    return Err("Module download failed".into());
                }
                continue;
            }
        };
        let whole = response.status() == 200;
        if !whole
            && (response.status() != 206
                || response.headers().get("content-range").and_then(|v| v.to_str().ok())
                    != Some(format!("bytes {done}-{end}/{}", package.bytes).as_str()))
        {
            return Err("Invalid module download range".into());
        }
        let mut file = io(OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(whole)
            .append(!whole)
            .open(target))?;
        let mut count = if whole { 0 } else { done };
        let start = count;
        let limit = if whole { package.bytes } else { end + 1 };
        let mut buf = [0; 65536];
        let mut reader = response.body_mut().as_reader();
        loop {
            check(cancel)?;
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if count + n as u64 > limit {
                        return Err("Module download is too large".into());
                    }
                    io(file.write_all(&buf[..n]))?;
                    count += n as u64;
                    progress(count);
                }
                Err(_) => break,
            }
        }
        io(file.sync_all())?;
        if count == start {
            failures += 1;
        } else {
            failures = 0;
        }
        if failures >= 4 {
            return Err("Module download failed".into());
        }
    }
}

struct Staging {
    path: PathBuf,
    parent: PathBuf,
}
impl Drop for Staging {
    fn drop(&mut self) {
        // Recursive deletion is confined to the exact fresh, canonical staging child.
        if let (Ok(p), Ok(root)) = (self.path.canonicalize(), self.parent.canonicalize())
            && p.parent() == Some(root.as_path())
            && p.file_name()
                .is_some_and(|s| s.to_string_lossy().starts_with("install-"))
        {
            let _ = fs::remove_dir_all(p);
        }
    }
}
fn unpack(
    catalog: &Catalog,
    id: &str,
    source: &Path,
    root: &Path,
    cancel: &AtomicBool,
    progress: &dyn Fn(Phase),
) -> Result<()> {
    let p = &catalog.packages[id];
    progress(Phase::Verifying);
    if digest(source, cancel)? != p.sha256 {
        io(fs::remove_file(source))?;
        return Err("Module checksum mismatch".into());
    }
    let mut zip = zip::ZipArchive::new(io(File::open(source))?).map_err(|_| "Invalid module archive")?;
    let manifest: Manifest = {
        let entry = zip
            .by_name("pack-manifest.json")
            .map_err(|_| "Missing module manifest")?;
        if entry.size() > 24 * 1024 * 1024 {
            return Err("Module manifest is too large".into());
        }
        serde_json::from_reader(entry.take(24 * 1024 * 1024)).map_err(|_| "Invalid module manifest")?
    };
    if manifest.schema != 1
        || manifest.package != id
        || manifest.version != catalog.version
        || manifest.files.len() > 120000
        || zip.len() != manifest.files.len() + 1
        || manifest
            .files
            .values()
            .try_fold(0u64, |sum, f| sum.checked_add(f.bytes))
            != Some(p.unpacked)
        || manifest.files.iter().any(|(name, m)| {
            !safe(name) || !hash_valid(&m.sha256) || !p.mounts.iter().any(|prefix| under(name, prefix))
        })
    {
        return Err("Invalid module manifest".into());
    }
    let parent = directory(root, ".staging")?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "Invalid clock")?
        .as_nanos();
    let stage = Staging {
        path: parent.join(format!("install-{}-{nonce}", std::process::id())),
        parent,
    };
    io(fs::create_dir(&stage.path))?;
    let mut names = BTreeSet::new();
    progress(Phase::Extracting);
    for i in 0..zip.len() {
        check(cancel)?;
        let mut entry = zip.by_index(i).map_err(|_| "Invalid module archive")?;
        let name = entry.name().map_err(|_| "Invalid module filename")?.into_owned();
        if !names.insert(name.to_lowercase())
            || entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000)
            || entry.is_dir()
        {
            return Err("Unsafe module archive".into());
        }
        if name == "pack-manifest.json" {
            continue;
        }
        let member = manifest.files.get(&name).ok_or("Unexpected module file")?;
        if entry.size() != member.bytes {
            return Err("Invalid module file size".into());
        }
        let path = stage.path.join(&name);
        let rel = Path::new(&name).parent().unwrap().to_string_lossy().replace('\\', "/");
        directory(&stage.path, &rel)?;
        let mut file = io(OpenOptions::new().write(true).create_new(true).open(&path))?;
        let mut h = Sha256::new();
        let mut count = 0;
        let mut buf = [0; 65536];
        loop {
            check(cancel)?;
            let n = io(entry.read(&mut buf))?;
            if n == 0 {
                break;
            }
            count += n as u64;
            if count > member.bytes {
                return Err("Module file is too large".into());
            }
            h.update(&buf[..n]);
            io(file.write_all(&buf[..n]))?;
        }
        if count != member.bytes || hex(&h.finalize()) != member.sha256 {
            return Err("Module file checksum mismatch".into());
        }
    }
    if p.markers.iter().any(|m| !plain_file(&stage.path, &stage.path.join(m))) {
        return Err("Missing module entry point".into());
    }
    progress(Phase::Installing);
    check(cancel)?;
    for (i, mount) in p.mounts.iter().enumerate() {
        let relative = Path::new(mount).parent().unwrap().to_string_lossy().replace('\\', "/");
        directory(root, &relative)?;
        let target = root.join(mount);
        if fs::symlink_metadata(&target).is_ok() {
            if target.is_symlink()
                || !target
                    .canonicalize()
                    .map_err(|_| "Invalid module path")?
                    .starts_with(root.canonicalize().map_err(|_| "Invalid module path")?)
            {
                return Err("Invalid module path".into());
            }
            // Keep an interrupted/old owned cache as a recovery copy. Never remove user data.
            let backup = directory(root, ".recovery")?.join(format!("{id}-{nonce}-{i}"));
            io(fs::rename(&target, backup))?;
        }
        io(fs::rename(stage.path.join(mount), target))?;
    }
    let stamps = directory(root, ".installed")?;
    let stamp = stamps.join(format!("{id}.json"));
    if stamp.exists() && !plain_file(root, &stamp) {
        return Err("Invalid module path".into());
    }
    io(fs::write(stamp, p.sha256.as_bytes()))?;
    Ok(())
}

/// Explicit user action only. `test_base` is a loopback QA endpoint, never saved.
pub fn install(
    catalog: &Catalog,
    cache: &Path,
    module: &str,
    test_base: Option<&str>,
    cancel: &AtomicBool,
    progress: &dyn Fn(Progress),
) -> Result<PathBuf> {
    catalog.validate()?;
    let m = catalog.modules.get(module).ok_or("Unknown module")?;
    let base = test_base.unwrap_or(&catalog.base_url);
    if test_base.is_some()
        && !base
            .strip_prefix("http://127.0.0.1:")
            .is_some_and(|s| s.parse::<u16>().is_ok_and(|p| p > 0))
    {
        return Err("Invalid test download source".into());
    }
    let root = catalog.root(cache);
    directory(&root, "")?;
    let lockpath = root.join("install.lock");
    if lockpath.exists() && !plain_file(&root, &lockpath) {
        return Err("Invalid module path".into());
    }
    let lock = io(OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lockpath))?;
    loop {
        check(cancel)?;
        match lock.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) => {}
            Err(_) => return Err("Module storage is unavailable".into()),
        }
        progress(Progress {
            phase: Phase::Waiting,
            done: 0,
            total: 0,
        });
        std::thread::sleep(Duration::from_millis(200));
    }
    // Only one installer owns this version now; reclaim its interrupted extraction
    // directories. Download parts are retained for resumption.
    let staging = directory(&root, ".staging")?;
    for entry in io(fs::read_dir(&staging))? {
        let entry = io(entry)?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.strip_prefix("install-").is_some_and(|s| {
            s.split('-').count() == 2
                && s.split('-')
                    .all(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
        }) {
            drop(Staging {
                path: entry.path(),
                parent: staging.clone(),
            });
        }
    }
    let total = catalog.remaining(cache, module);
    let mut done = 0;
    for id in &m.packages {
        if catalog.installed(cache, id) {
            continue;
        }
        check(cancel)?;
        let p = &catalog.packages[id];
        let downloads = directory(&root, ".downloads")?;
        let file = downloads.join(format!("{}.part", p.sha256));
        fetch(&format!("{base}/{}", p.file), &file, p, cancel, &|n| {
            progress(Progress {
                phase: Phase::Downloading,
                done: done + n,
                total,
            })
        })?;
        unpack(catalog, id, &file, &root, cancel, &|phase| {
            progress(Progress { phase, done, total })
        })?;
        done += p.bytes;
        io(fs::remove_file(&file))?;
    }
    let next = root.join("bundle-index.next.json");
    if next.exists() && !plain_file(&root, &next) {
        return Err("Invalid module path".into());
    }
    io(fs::write(
        &next,
        serde_json::to_vec_pretty(&catalog.bundle_index()).map_err(|_| "Invalid module catalog")?,
    ))?;
    let index = root.join("bundle-index.json");
    if index.exists() && !plain_file(&root, &index) {
        return Err("Invalid module path".into());
    }
    io(fs::rename(next, index))?;
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn fixture() -> (Catalog, Vec<u8>) {
        let path = "modules/world-monitor/dist/dashboard.html";
        let body = b"synthetic public module";
        let manifest = Manifest {
            schema: 1,
            version: "desktop-modules-2026.12.11.1".into(),
            package: "fixture".into(),
            files: BTreeMap::from([(
                path.into(),
                Member {
                    bytes: body.len() as u64,
                    sha256: hex(&Sha256::digest(body)),
                },
            )]),
        };
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("pack-manifest.json", options).unwrap();
        zip.write_all(&serde_json::to_vec(&manifest).unwrap()).unwrap();
        zip.start_file(path, options).unwrap();
        zip.write_all(body).unwrap();
        let data = zip.finish().unwrap().into_inner();
        let catalog = Catalog {
            schema: 1,
            version: manifest.version,
            base_url: "https://github.com/wtsgold/wantotrading/releases/download/desktop-modules-2026.12.11.1".into(),
            packages: BTreeMap::from([(
                "fixture".into(),
                Package {
                    file: "fixture-windows-x64.zip".into(),
                    sha256: hex(&Sha256::digest(&data)),
                    bytes: data.len() as u64,
                    unpacked: body.len() as u64,
                    mounts: vec!["modules/world-monitor".into()],
                    markers: vec![path.into()],
                },
            )]),
            modules: BTreeMap::from([(
                "world-monitor".into(),
                Module {
                    packages: vec!["fixture".into()],
                    root: "modules/world-monitor".into(),
                    server: "integrations/host.mjs".into(),
                    entry_marker: "dist/dashboard.html".into(),
                    archive: "sources/world.zip".into(),
                    archive_sha256: "0".repeat(64),
                },
            )]),
        };
        (catalog, data)
    }
    #[test]
    fn verified_payload_is_installed_atomically_without_user_state() {
        let (c, data) = fixture();
        c.validate().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let root = c.root(tmp.path());
        fs::create_dir_all(&root).unwrap();
        let zip = tmp.path().join("input.zip");
        fs::write(&zip, data).unwrap();
        let state = tmp.path().join("private-workspace");
        fs::create_dir(&state).unwrap();
        fs::write(state.join("keep"), "private").unwrap();
        let cancel = AtomicBool::new(false);
        assert!(!c.ready(tmp.path(), "world-monitor"));
        unpack(&c, "fixture", &zip, &root, &cancel, &|_| {}).unwrap();
        assert!(c.ready(tmp.path(), "world-monitor"));
        assert_eq!(c.remaining(tmp.path(), "world-monitor"), 0);
        assert_eq!(fs::read_to_string(state.join("keep")).unwrap(), "private");
        assert_eq!(fs::read_dir(root.join(".staging")).unwrap().count(), 0);
        fs::remove_file(root.join("modules/world-monitor/dist/dashboard.html")).unwrap();
        assert!(!c.ready(tmp.path(), "world-monitor"));
    }
    #[test]
    fn tampering_cancel_and_wrong_catalog_never_create_completion_marks() {
        let (c, mut data) = fixture();
        let tmp = tempfile::tempdir().unwrap();
        let root = c.root(tmp.path());
        fs::create_dir_all(&root).unwrap();
        let zip = tmp.path().join("input.zip");
        data[0] ^= 1;
        fs::write(&zip, data).unwrap();
        assert!(unpack(&c, "fixture", &zip, &root, &AtomicBool::new(false), &|_| {}).is_err());
        assert!(!zip.exists());
        assert!(!c.ready(tmp.path(), "world-monitor"));
        let (_, data) = fixture();
        fs::write(&zip, data).unwrap();
        assert!(unpack(&c, "fixture", &zip, &root, &AtomicBool::new(true), &|_| {}).is_err());
        assert!(!root.join(".installed").exists());
        let mut wrong = c.clone();
        wrong
            .packages
            .get_mut("fixture")
            .unwrap()
            .mounts
            .push(".installed".into());
        assert!(wrong.validate().is_err());
        wrong = c;
        wrong.packages.get_mut("fixture").unwrap().mounts.push("modules".into());
        assert!(wrong.validate().is_err());
        for path in [
            "../outside",
            "/root",
            "x\\y",
            "x:y",
            "x/NUL.txt",
            "x/trailing.",
            "x/has\0null",
            "x//y",
        ] {
            assert!(!safe(path), "{path}");
        }
    }
    #[test]
    fn zip_slip_and_undeclared_files_are_rejected_even_with_a_pinned_zip_hash() {
        for name in [
            "../outside",
            "modules/world-monitor/unlisted",
            "modules/world-monitor/dist/DASHBOARD.html",
        ] {
            let (mut c, _) = fixture();
            let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
            let options = zip::write::SimpleFileOptions::default();
            let manifest = Manifest {
                schema: 1,
                version: c.version.clone(),
                package: "fixture".into(),
                files: BTreeMap::from([(
                    "modules/world-monitor/dist/dashboard.html".into(),
                    Member {
                        bytes: 1,
                        sha256: hex(&Sha256::digest(b"a")),
                    },
                )]),
            };
            zip.start_file("pack-manifest.json", options).unwrap();
            zip.write_all(&serde_json::to_vec(&manifest).unwrap()).unwrap();
            zip.start_file(name, options).unwrap();
            zip.write_all(b"a").unwrap();
            let bytes = zip.finish().unwrap().into_inner();
            let p = c.packages.get_mut("fixture").unwrap();
            p.sha256 = hex(&Sha256::digest(&bytes));
            p.unpacked = 1;
            let tmp = tempfile::tempdir().unwrap();
            let root = c.root(tmp.path());
            fs::create_dir_all(&root).unwrap();
            let source = tmp.path().join("input.zip");
            fs::write(&source, bytes).unwrap();
            assert!(unpack(&c, "fixture", &source, &root, &AtomicBool::new(false), &|_| {}).is_err());
            assert!(!c.ready(tmp.path(), "world-monitor"));
            assert!(!tmp.path().join("outside").exists());
        }
    }
    #[test]
    fn partial_download_resumes_and_an_installed_module_never_contacts_the_network() {
        use std::net::TcpListener;
        let (c, bytes) = fixture();
        let tmp = tempfile::tempdir().unwrap();
        let root = c.root(tmp.path());
        let downloads = directory(&root, ".downloads").unwrap();
        let part = downloads.join(format!("{}.part", c.packages["fixture"].sha256));
        fs::write(&part, &bytes[..17]).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let size = bytes.len();
        let serve = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let mut header = Vec::new();
            loop {
                let mut b = [0; 1];
                stream.read_exact(&mut b).unwrap();
                header.push(b[0]);
                if header.ends_with(b"\r\n\r\n") {
                    break;
                }
                assert!(header.len() < 8192);
            }
            assert!(
                String::from_utf8(header)
                    .unwrap()
                    .to_lowercase()
                    .contains(&format!("range: bytes=17-{}", size - 1))
            );
            write!(stream,"HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes 17-{}/{}\r\nConnection: close\r\n\r\n",size-17,size-1,size).unwrap();
            stream.write_all(&bytes[17..]).unwrap();
        });
        let cancel = AtomicBool::new(false);
        install(&c, tmp.path(), "world-monitor", Some(&base), &cancel, &|_| {}).unwrap();
        serve.join().unwrap();
        assert!(c.ready(tmp.path(), "world-monitor"));
        assert!(!part.exists());
        // No listener exists here. This still succeeds from the immutable cache.
        install(&c, tmp.path(), "world-monitor", Some(&base), &cancel, &|_| {}).unwrap();
        assert!(
            install(
                &c,
                tmp.path(),
                "world-monitor",
                Some("http://foreign.example"),
                &cancel,
                &|_| {}
            )
            .is_err()
        );
        assert!(
            install(
                &c,
                tmp.path(),
                "world-monitor",
                Some(&base),
                &AtomicBool::new(true),
                &|_| {}
            )
            .is_err()
        );
    }
    #[test]
    fn updates_are_versioned_and_a_failed_upgrade_preserves_the_previous_module() {
        let (c, bytes) = fixture();
        let mut next = c.clone();
        next.version = "desktop-modules-2026.12.11.2".into();
        next.base_url = format!(
            "https://github.com/wtsgold/wantotrading/releases/download/{}",
            next.version
        );
        next.validate().unwrap();
        assert!(next.newer_than(&c));
        assert!(!c.newer_than(&next));
        let mut later = next.clone();
        later.version = "desktop-modules-2026.12.11.10".into();
        assert!(later.newer_than(&next));
        later.base_url = "https://foreign.example/download".into();
        assert!(later.validate().is_err());
        let tmp = tempfile::tempdir().unwrap();
        let oldroot = c.root(tmp.path());
        fs::create_dir_all(&oldroot).unwrap();
        let file = tmp.path().join("input.zip");
        fs::write(&file, &bytes).unwrap();
        let cancel = AtomicBool::new(false);
        unpack(&c, "fixture", &file, &oldroot, &cancel, &|_| {}).unwrap();
        let newroot = next.root(tmp.path());
        fs::create_dir_all(&newroot).unwrap();
        assert!(unpack(&next, "fixture", &file, &newroot, &cancel, &|_| {}).is_err());
        assert!(c.ready(tmp.path(), "world-monitor"));
        assert!(!next.ready(tmp.path(), "world-monitor"));
    }
}

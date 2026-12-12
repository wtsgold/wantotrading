//! Relocatable public module payloads. Mutable data and secrets belong to the
//! current workspace, never to the distributable application directory.
use serde_json::{Value, json};
use std::path::{Component, Path, PathBuf};

fn member(root: &Path, value: &Value) -> Option<PathBuf> {
    let path = Path::new(value.as_str()?);
    if path.as_os_str().is_empty() || path.components().any(|p| !matches!(p, Component::Normal(_))) {
        return None;
    }
    let path = root.join(path).canonicalize().ok()?;
    if !path.starts_with(root.canonicalize().ok()?) {
        return None;
    }
    // Rust canonicalize adds a Win32 namespace prefix. Node's file-URL loader
    // and embedded browser paths need the ordinary absolute spelling instead.
    #[cfg(windows)]
    let path = {
        let value = path.to_str()?;
        if let Some(unc) = value.strip_prefix(r"\\?\UNC\") {
            PathBuf::from(format!(r"\\{unc}"))
        } else {
            PathBuf::from(value.strip_prefix(r"\\?\").unwrap_or(value))
        }
    };
    Some(path)
}

pub(crate) fn dashboard(dir: &Path, folder: &str, identity: Option<Value>) -> Option<PathBuf> {
    if let Some(root) = crate::module_install::payload_root(folder)
        && let Some(result) = prepare_inner(&root, dir, folder, identity.clone(), false)
    {
        return Some(result);
    }
    let exe = std::env::current_exe().ok()?;
    prepare(exe.parent()?, dir, folder, identity)
}

#[cfg(windows)]
pub(crate) fn python() -> Option<PathBuf> {
    runtime("python")
}

#[cfg(windows)]
pub(crate) fn webview() -> Option<PathBuf> {
    let folder = runtime("webview")?;
    folder.join("msedgewebview2.exe").is_file().then_some(folder)
}

#[cfg(windows)]
fn runtime(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let root = exe.parent()?;
    let index: Value = serde_json::from_slice(&std::fs::read(root.join("bundle-index.json")).ok()?).ok()?;
    member(root, &index[name])
}

fn prepare(root: &Path, dir: &Path, folder: &str, identity: Option<Value>) -> Option<PathBuf> {
    prepare_inner(root, dir, folder, identity, true)
}
fn prepare_inner(
    root: &Path,
    dir: &Path,
    folder: &str,
    identity: Option<Value>,
    allow_external: bool,
) -> Option<PathBuf> {
    let index: Value = serde_json::from_slice(&std::fs::read(root.join("bundle-index.json")).ok()?).ok()?;
    if index["schema"] != 1 {
        return None;
    }
    let spec = index["modules"].get(folder)?;
    let target = dir.join("integrations").join(folder);
    let manifest = target.join("runtime.json");
    if allow_external
        && let Ok(bytes) = std::fs::read(&manifest)
        && let Ok(old) = serde_json::from_slice::<Value>(&bytes)
        && old["bundled"] != true
        && ["node", "server"]
            .iter()
            .all(|key| old[*key].as_str().is_some_and(|p| Path::new(p).is_file()))
        && old["root"].as_str().is_some_and(|r| {
            Path::new(r)
                .join(old["entry_marker"].as_str().unwrap_or("dist/dashboard.html"))
                .is_file()
        })
    {
        return Some(target);
    }
    let module = member(root, &spec["root"])?;
    let marker = spec["entry_marker"].as_str()?;
    if !module.join(marker).is_file() {
        return None;
    }
    let mut runtime = json!({"schema":1,"bundled":true,"node":member(root,&index["node"] )?,"root":module,
        "server":member(root,&spec["server"] )?,"entry_marker":marker,"state":target,"port":0,"application":folder});
    for key in ["python", "mongo"] {
        if !index[key].is_null() {
            if let Some(path) = member(root, &index[key]) {
                runtime[key] = json!(path);
            } else if (key == "python" && folder == "tick-stock-panel") || (key == "mongo" && folder == "openstock") {
                return None;
            }
        }
    }
    if let Some(identity) = identity {
        runtime["identity"] = identity;
    }
    std::fs::create_dir_all(&target).ok()?;
    let text = serde_json::to_vec_pretty(&runtime).ok()?;
    if std::fs::read(&manifest).ok().as_ref() != Some(&text) {
        let pending = target.join("runtime.next.json");
        std::fs::write(&pending, text).ok()?;
        std::fs::rename(pending, manifest).ok()?;
    }
    let name = if folder == "world-monitor" {
        "worldmonitor-source.zip"
    } else {
        "source.zip"
    };
    if !spec["archive"].is_null() {
        let source = member(root, &spec["archive"])?;
        let stamp = target.join(".bundle-source.sha256");
        let hash = spec["archive_sha256"].as_str().unwrap_or("");
        if !target.join(name).is_file() || std::fs::read_to_string(&stamp).ok().as_deref() != Some(hash) {
            std::fs::copy(source, target.join(name)).ok()?;
            std::fs::write(stamp, hash).ok()?;
        }
    }
    Some(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_payload_relocates_without_copying_private_state() {
        let temp = std::env::temp_dir().join(format!(
            "wantotrading-bundle-test-{}-{}",
            std::process::id(),
            jiff::Timestamp::now().as_nanosecond()
        ));
        let root = temp.join("relocated app");
        std::fs::create_dir_all(root.join("public/dist")).unwrap();
        for name in ["node.exe", "host.mjs", "public/dist/dashboard.html", "source.zip"] {
            std::fs::write(root.join(name), "synthetic-public").unwrap();
        }
        let index = json!({"schema":1,"node":"node.exe","modules":{"world-monitor":{"root":"public","server":"host.mjs","entry_marker":"dist/dashboard.html","archive":"source.zip"}}});
        std::fs::write(root.join("bundle-index.json"), index.to_string()).unwrap();
        let data = temp.join("private workspace");
        let folder = prepare(&root, &data, "world-monitor", None).unwrap();
        let runtime: Value = serde_json::from_slice(&std::fs::read(folder.join("runtime.json")).unwrap()).unwrap();
        assert_eq!(
            Path::new(runtime["root"].as_str().unwrap()).canonicalize().unwrap(),
            root.join("public").canonicalize().unwrap()
        );
        std::fs::write(folder.join("private-settings"), "keep").unwrap();
        prepare(&root, &data, "world-monitor", None).unwrap();
        assert_eq!(
            std::fs::read_to_string(folder.join("private-settings")).unwrap(),
            "keep"
        );
        assert!(member(&root, &json!("../escape")).is_none());
        assert!(member(&root, &json!("C:/private")).is_none());
        std::fs::remove_dir_all(temp).unwrap();
    }
}

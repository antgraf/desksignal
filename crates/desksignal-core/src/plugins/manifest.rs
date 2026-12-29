use super::contract::*;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
#[derive(Clone, PartialEq)]
pub(super) struct Package {
    pub dir: PathBuf,
    pub exe: PathBuf,
    pub manifest: Value,
    pub hello: Value,
}

fn safe(p: &Path, dir: bool) -> Result<()> {
    let m = p.symlink_metadata().map_err(|_| INVALID)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(INVALID);
        }
    }
    if m.is_symlink() || if dir { !m.is_dir() } else { !m.is_file() } {
        return Err(INVALID);
    }
    Ok(())
}
fn reserved(s: &str) -> bool {
    let name = s.split('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(name.as_str(), "con" | "prn" | "aux" | "nul")
        || (["com", "lpt"].iter().any(|p| name.starts_with(p))
            && name.len() == 4
            && name.as_bytes()[3].is_ascii_digit())
}
fn load(dir: PathBuf, id: &str) -> Result<Package> {
    safe(&dir, true)?;
    let file = dir.join("plugin.json");
    safe(&file, false)?;
    let mut buf = vec![];
    fs::File::open(file)
        .map_err(|_| INVALID)?
        .take(65537)
        .read_to_end(&mut buf)
        .map_err(|_| INVALID)?;
    if buf.len() > 65536 {
        return Err(INVALID);
    }
    let manifest = parse(&buf, 16)?;
    let hello = select(&manifest)?;
    let entry = string(&manifest, "entry")?;
    if manifest["id"] != id || reserved(&entry) || reserved(id) {
        return Err(INVALID);
    }
    let exe = dir.join(entry);
    safe(&exe, false)?;
    if exe.canonicalize().map_err(|_| INVALID)?.parent()
        != Some(dir.canonicalize().map_err(|_| INVALID)?.as_path())
    {
        return Err(INVALID);
    }
    Ok(Package {
        dir,
        exe,
        manifest,
        hello,
    })
}
pub(super) fn discover(root: &Path) -> Result<BTreeMap<String, Result<Package>>> {
    let mut out = BTreeMap::new();
    if root
        .symlink_metadata()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    {
        return Ok(out);
    }
    if !root.is_absolute() {
        return Err(INVALID);
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(root.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))
        {
            return Err(INVALID);
        }
    }
    safe(root, true)?;
    #[cfg(windows)]
    if !matches!(root.canonicalize().map_err(|_|INVALID)?.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::VerbatimDisk(_)))
    {
        return Err(INVALID);
    }
    let mut ids = BTreeMap::new();
    for item in fs::read_dir(root).map_err(|_| INVALID)? {
        let item = item.map_err(|_| INVALID)?;
        if item.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let id = item.file_name().to_string_lossy().to_string();
        let key = id.trim_end_matches([' ', '.']).to_lowercase();
        if let Some(prev) = ids.insert(key, id.clone()) {
            out.insert(prev, Err(INVALID));
            out.insert(id, Err(INVALID));
            continue;
        }
        out.insert(id.clone(), load(item.path(), &id));
    }
    Ok(out)
}
impl Package {
    pub fn command(&self) -> Result<Command> {
        let id = string(&self.manifest, "id")?;
        if discover(self.dir.parent().ok_or(INVALID)?)?.get(&id) != Some(&Ok(self.clone())) {
            return Err(INVALID);
        }
        let mut cmd = Command::new(&self.exe);
        cmd.arg("--desksignal-plugin")
            .current_dir(&self.dir)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for key in [
            "SystemRoot",
            "WINDIR",
            "TEMP",
            "TMP",
            "LOCALAPPDATA",
            "APPDATA",
            "USERPROFILE",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramData",
            "SystemDrive",
        ] {
            if let Some(v) = std::env::var_os(key) {
                cmd.env(key, v);
            }
        }
        Ok(cmd)
    }
}

//! Seed ordinary drop-ins once, and migrate settings from the in-process collectors.
use crate::model::{Config, Source};
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{ErrorKind, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
};

const SCRIPTS: [(&str, &[u8]); 2] = [
    ("openrazer", include_bytes!("../collectors/openrazer")),
    ("blackshark", include_bytes!("../collectors/blackshark")),
];

const OLD_OPENRAZER: &[&str] = &[
    "e56d7295fe2eb04b59c70e2ac43b0501f6edef464964bd8f9ab98aa94277ec4d",
    "c6da885ebb647614244570d54d855ecd1943195e22533537ea55dd5657363ffe",
];

fn install(path: &Path, content: &[u8], previous: &[&str]) -> Result<()> {
    // Replace only known bundled releases. Leave user edits, symlinks
    // and intentionally removed collectors alone.
    if !previous.is_empty() {
        let Ok(meta) = path.symlink_metadata() else {
            return Ok(());
        };
        if !meta.is_file()
            || meta.permissions().mode() & 0o111 == 0
            || !previous.contains(&format!("{:x}", Sha256::digest(fs::read(path)?)).as_str())
        {
            return Ok(());
        }
    }
    let pending = path.with_file_name(format!(".install-{}", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&pending)?;
    let result = (|| -> Result<()> {
        file.write_all(content)?;
        file.set_permissions(fs::Permissions::from_mode(0o755))?;
        if !previous.is_empty() {
            return Ok(fs::rename(&pending, path)?);
        }
        match fs::hard_link(&pending, path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
            Err(e) => Err(e.into()),
        }
    })();
    if previous.is_empty() || result.is_err() {
        fs::remove_file(pending)?;
    }
    result
}

pub fn seed(dir: &Path, cfg: &mut Config, config_path: &Path) -> Result<()> {
    let mut changed = false;
    for (name, content) in SCRIPTS {
        let key = format!("external/{name}");
        if cfg.collectors.contains_key(&key) {
            if name == "openrazer" {
                install(&dir.join(name), content, OLD_OPENRAZER)?;
            }
            continue;
        }
        install(&dir.join(name), content, &[])?;
        let mut source = cfg.collectors.remove(name).unwrap_or(Source {
            interval: 5,
            ..Source::default()
        });
        // Existing opt-ins apply only to the exact packaged bytes.
        source.digest = source
            .enabled
            .then(|| format!("{:x}", Sha256::digest(content)));
        cfg.collectors.insert(key, source);
        let prefix = format!("{name}/");
        let old_keys: Vec<_> = cfg
            .devices
            .keys()
            .filter(|id| id.starts_with(&prefix))
            .cloned()
            .collect();
        for id in old_keys {
            if let Some(settings) = cfg.devices.remove(&id) {
                cfg.devices
                    .entry(format!("external/{id}"))
                    .or_insert(settings);
            }
        }
        changed = true;
    }
    if changed {
        cfg.save(config_path)?
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn upgrade_only_matching_stock_collector() {
    let dir = std::env::temp_dir().join(format!("razer-upgrade-{}", zbus::Guid::generate()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("openrazer");
    let previous = format!("{:x}", Sha256::digest(b"original"));
    let known = &["other", previous.as_str()];
    install(&file, b"original", &[]).unwrap();
    install(&file, b"updated", known).unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"updated");
    assert_ne!(fs::metadata(&file).unwrap().permissions().mode() & 0o111, 0);
    fs::write(&file, b"custom").unwrap();
    install(&file, b"updated", known).unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"custom");
    fs::remove_file(&file).unwrap();
    install(&file, b"updated", known).unwrap();
    assert!(!file.exists());
    fs::remove_dir(dir).unwrap();
}

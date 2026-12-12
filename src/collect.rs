use crate::model::*;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    os::unix::{fs::PermissionsExt, io::AsRawFd},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{io::AsyncReadExt, process::Command, time::timeout};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    pub path: PathBuf,
    pub hash: String,
}
fn digest(mut file: &File) -> Result<String> {
    let mut h = Sha256::new();
    std::io::copy(&mut file, &mut h)?;
    Ok(format!("{:x}", h.finalize()))
}
pub fn discover(dir: &Path) -> Result<BTreeMap<String, Plugin>> {
    let mut found = BTreeMap::new();
    for file in fs::read_dir(dir)?.flatten() {
        let Ok(name) = file.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.')
            || !file.file_type()?.is_file()
            || file.metadata()?.permissions().mode() & 0o111 == 0
        {
            continue;
        }
        let path = file.path();
        if let Ok(hash) = File::open(&path)
            .map_err(anyhow::Error::from)
            .and_then(|f| digest(&f))
        {
            found.insert(format!("external/{name}"), Plugin { path, hash });
        }
    }
    Ok(found)
}
#[derive(Deserialize)]
struct Report {
    version: u32,
    devices: Vec<Device>,
}
fn parse(bytes: &[u8]) -> Result<Vec<Device>> {
    let report: Report = serde_json::from_slice(bytes)?;
    ensure!(report.version == 1, "unsupported collector version");
    let mut ids = HashSet::new();
    for d in &report.devices {
        ensure!(
            !d.id.is_empty()
                && ids.insert(&d.id)
                && !d.name.is_empty()
                && d.battery.is_none_or(|b| b <= 100),
            "invalid device or duplicate identifier"
        );
        ensure!(
            [&d.id, &d.name, &d.kind]
                .iter()
                .all(|s| s.len() <= 256 && !s.contains(char::is_control)),
            "invalid device text"
        );
    }
    Ok(report.devices)
}
pub async fn run(plugin: &Plugin) -> Result<Vec<Device>> {
    let file = File::open(&plugin.path)?;
    ensure!(
        digest(&file)? == plugin.hash,
        "collector changed, enable again"
    );
    // Run the verified inode even when the path is atomically replaced.
    let fd = file.as_raw_fd();
    let mut cmd = Command::new(format!("/proc/self/fd/{fd}"));
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .process_group(0);
    // Interpreter scripts need the descriptor to survive exec.
    unsafe {
        cmd.pre_exec(move || {
            if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd.spawn().context("launch collector")?;
    let pid = child.id().unwrap() as i32;
    let result = timeout(Duration::from_secs(5), async {
        let mut bytes = Vec::new();
        child
            .stdout
            .take()
            .unwrap()
            .take(1048577)
            .read_to_end(&mut bytes)
            .await?;
        ensure!(bytes.len() <= 1048576, "output exceeds 1 MiB");
        let status = child.wait().await?;
        ensure!(status.success(), "collector exited with {status}");
        parse(&bytes)
    })
    .await;
    if child.id().is_some() {
        // Include any children still holding the output pipe.
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
        }
        let _ = child.wait().await;
    }
    result.context("collector timed out")?
}

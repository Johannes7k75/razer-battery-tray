use crate::{Action, Sender, icon, model::*};
use std::{
    ffi::{CStr, CString, c_char, c_int},
    path::PathBuf,
    sync::mpsc::Receiver,
    time::SystemTime,
};
use tokio::sync::watch;
pub struct SourceRow {
    pub key: String,
    pub interval: u64,
    pub enabled: bool,
    pub status: String,
    pub last: Option<SystemTime>,
}
pub struct Snapshot {
    pub cfg: Config,
    pub devices: Vec<(View, String, String)>,
    pub sources: Vec<SourceRow>,
    pub startup: bool,
    pub error: String,
}
struct Bridge {
    tx: Sender,
    updates: watch::Receiver<Option<Snapshot>>,
    commands: Receiver<Action>,
}
// These GTK functions run synchronously on the main thread. The C side copies
// text and pixel buffers before returning and never owns the Rust state.
unsafe extern "C" {
    fn settings_run(state: *mut std::ffi::c_void, dir: *const c_char, show: c_int) -> c_int;
    fn begin_rows();
    fn set_palette(colors: *const u32, limits: *const u8);
    fn device_row(
        key: *const c_char,
        title: *const c_char,
        subtitle: *const c_char,
        alias: *const c_char,
        pixels: *const u8,
        visible: c_int,
        digits: c_int,
        offline: c_int,
    );
    fn source_row(key: *const c_char, subtitle: *const c_char, enabled: c_int, interval: c_int);
    fn finish_rows(
        notify: c_int,
        threshold: c_int,
        hide: c_int,
        startup: c_int,
        error: *const c_char,
    );
}
fn string(s: &str) -> CString {
    CString::new(s.replace('\0', "�")).unwrap()
}
impl Snapshot {
    fn render(&self) {
        unsafe {
            begin_rows();
            set_palette(
                self.cfg.palette.colors.as_ptr(),
                self.cfg.palette.limits.as_ptr(),
            );
        }
        for (v, title, src) in &self.devices {
            let a = self.cfg.devices.get(&v.key).cloned().unwrap_or_default();
            let subtitle = format!(
                "{} · {} · {}",
                v.status,
                src.strip_prefix("external/").unwrap_or(src),
                v.key.strip_prefix("external/").unwrap_or(&v.key)
            );
            let image = icon::render(v, 64);
            unsafe {
                device_row(
                    string(&v.key).as_ptr(),
                    string(title).as_ptr(),
                    string(&subtitle).as_ptr(),
                    string(&a.alias).as_ptr(),
                    image.as_ptr(),
                    a.visible.into(),
                    v.digits.into(),
                    a.hide_offline.into(),
                );
            }
        }
        for row in &self.sources {
            let last = row
                .last
                .map(|t| {
                    t.duration_since(SystemTime::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs()
                })
                .unwrap_or_default();
            let subtitle = if last == 0 {
                row.status.clone()
            } else {
                let mut local = unsafe { std::mem::zeroed::<libc::tm>() };
                unsafe {
                    libc::localtime_r(&(last as i64), &mut local);
                }
                format!(
                    "Last success {:02}:{:02}:{:02} · {}",
                    local.tm_hour, local.tm_min, local.tm_sec, row.status
                )
            };
            unsafe {
                source_row(
                    string(&row.key).as_ptr(),
                    string(&subtitle).as_ptr(),
                    row.enabled.into(),
                    row.interval as i32,
                );
            }
        }
        unsafe {
            finish_rows(
                self.cfg.notifications.into(),
                self.cfg.threshold.into(),
                self.cfg.hide_offline.into(),
                self.startup.into(),
                string(&self.error).as_ptr(),
            );
        }
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn settings_tick(state: *mut Bridge) -> c_int {
    let b = unsafe { &mut *state };
    if b.updates.has_changed().unwrap_or(false)
        && let Some(s) = b.updates.borrow_and_update().as_ref()
    {
        s.render()
    }
    match b.commands.try_recv() {
        Ok(Action::Show) => 1,
        Ok(Action::Quit) | Err(std::sync::mpsc::TryRecvError::Disconnected) => 2,
        _ => 0,
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn settings_edit(
    state: *mut Bridge,
    key: *const c_char,
    field: *const c_char,
    value: *const c_char,
) {
    let text = |s| unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned();
    let action = match text(field).as_str() {
        "refresh" => Action::Refresh,
        "quit" => Action::Quit,
        field => Action::Edit(text(key), field.into(), text(value)),
    };
    let _ = unsafe { &*state }.tx.send(action);
}
pub fn start(
    tx: Sender,
    updates: watch::Receiver<Option<Snapshot>>,
    commands: Receiver<Action>,
    dir: PathBuf,
    show: bool,
) -> anyhow::Result<()> {
    let mut bridge = Bridge {
        tx,
        updates,
        commands,
    };
    let path = string(&dir.to_string_lossy());
    anyhow::ensure!(
        unsafe {
            settings_run(
                (&mut bridge as *mut Bridge).cast(),
                path.as_ptr(),
                show.into(),
            )
        } == 0,
        "GTK could not open the display"
    );
    Ok(())
}

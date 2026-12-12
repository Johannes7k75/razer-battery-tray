mod collect;
mod icon;
mod install;
mod model;
mod tray;
mod ui;
use anyhow::Result;
use collect::Plugin;
use model::*;
use notify::Watcher;
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};
use tokio::sync::{mpsc, watch};
use zbus::Connection;

const APP: &str = "io.github.RazerBatteryTray";
const SERVICE: &str = "razer-battery-tray.service";
type Sender = mpsc::UnboundedSender<Action>;
enum Action {
    Show,
    Refresh,
    Quit,
    Scan,
    Edit(String, String, String),
    Done(String, u64, Result<Vec<Device>>),
}
struct Control(Sender);
#[zbus::interface(name = "io.github.RazerBatteryTray")]
impl Control {
    fn show(&self) {
        let _ = self.0.send(Action::Show);
    }
}
struct Job {
    plugin: Plugin,
    due: Instant,
    busy: Option<u64>,
    last: Option<SystemTime>,
    error: String,
    devices: BTreeMap<String, Device>,
}
impl Job {
    fn new(plugin: Plugin) -> Self {
        Self {
            plugin,
            due: Instant::now(),
            busy: None,
            last: None,
            error: String::new(),
            devices: BTreeMap::new(),
        }
    }
    fn enabled(&self, s: &Source) -> bool {
        s.enabled && s.digest.as_ref() == Some(&self.plugin.hash)
    }
    fn finish(&mut self, result: Result<Vec<Device>>) {
        self.busy = None;
        match result {
            Ok(devices) => {
                self.last = Some(SystemTime::now());
                self.error.clear();
                let mut old = std::mem::take(&mut self.devices);
                for mut d in devices {
                    if let Some(prev) = old.remove(&d.id) {
                        // Some sleeping receivers report a sudden zero.
                        if d.kind == "mouse"
                            && d.battery == Some(0)
                            && prev.battery.is_some_and(|b| b >= 5)
                            && d.charging != Some(true)
                        {
                            d.connected = false;
                            d.battery = prev.battery;
                        }
                    }
                    self.devices.insert(d.id.clone(), d);
                }
                for (id, mut d) in old {
                    d.connected = false;
                    self.devices.insert(id, d);
                }
            }
            Err(e) => {
                self.error = format!("{e:#}");
                for d in self.devices.values_mut() {
                    d.connected = false;
                }
            }
        }
    }
}
struct App {
    cfg: Config,
    config_path: PathBuf,
    dir: PathBuf,
    jobs: BTreeMap<String, Job>,
    next: u64,
    notified: HashSet<String>,
    startup: bool,
    error: String,
}
fn service(action: &str) -> bool {
    std::process::Command::new("systemctl")
        .args(["--user", action, SERVICE])
        .stdout(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}
impl App {
    fn scan(&mut self) -> Result<()> {
        let found = collect::discover(&self.dir)?;
        self.jobs
            .retain(|key, job| found.get(key) == Some(&job.plugin));
        for (key, plugin) in found {
            self.cfg.collectors.entry(key.clone()).or_default();
            self.jobs.entry(key).or_insert_with(|| Job::new(plugin));
        }
        Ok(())
    }
    fn edit(&mut self, key: String, field: &str, value: String) -> Result<()> {
        let on = value == "1";
        let mut cfg = self.cfg.clone();
        match field {
            "startup" => {
                anyhow::ensure!(
                    service(if on { "enable" } else { "disable" }),
                    "Install the user service before changing login startup. Check systemctl --user."
                );
                self.startup = on;
                return Ok(());
            }
            "notifications" => cfg.notifications = on,
            "threshold" => cfg.threshold = value.parse::<u8>()?.clamp(1, 100),
            "hide" => cfg.hide_offline = on,
            "palette" => {
                let slot = cfg
                    .palette
                    .colors
                    .get_mut(key.parse::<usize>()?)
                    .ok_or_else(|| anyhow::anyhow!("Unknown color"))?;
                *slot = u32::from_str_radix(value.trim_start_matches('#'), 16)?;
                cfg.palette.validate()?;
            }
            "limit" => {
                let slot = cfg
                    .palette
                    .limits
                    .get_mut(key.parse::<usize>()?)
                    .ok_or_else(|| anyhow::anyhow!("Unknown band"))?;
                *slot = value.parse()?;
                cfg.palette.validate()?;
            }
            "reset_palette" => cfg.palette = Palette::default(),
            "reset" => {
                cfg.palette = Palette::default();
                for a in cfg.devices.values_mut() {
                    a.digits = false;
                    a.alias.clear();
                }
            }
            "enabled" | "interval" => {
                let Some(job) = self.jobs.get_mut(&key) else {
                    return Ok(());
                };
                let source = cfg.collectors.get_mut(&key).unwrap();
                if field == "enabled" {
                    source.enabled = on;
                    source.digest = on.then(|| job.plugin.hash.clone());
                } else {
                    source.interval = value.parse::<u64>()?.clamp(1, 3600)
                }
                job.due = Instant::now();
            }
            _ => {
                let a = cfg.devices.entry(key).or_default();
                match field {
                    "visible" => a.visible = on,
                    "alias" => a.alias = value,
                    "digits" => a.digits = on,
                    "offline" => a.hide_offline = on,
                    _ => return Ok(()),
                }
            }
        }
        cfg.save(&self.config_path)?;
        self.cfg = cfg;
        Ok(())
    }
    fn poll(&mut self, tx: &Sender) {
        for (key, job) in &mut self.jobs {
            let s = &self.cfg.collectors[key];
            if !job.enabled(s) || job.busy.is_some() || Instant::now() < job.due {
                continue;
            }
            self.next += 1;
            let number = self.next;
            job.busy = Some(number);
            job.due = Instant::now() + Duration::from_secs(s.interval);
            let tx = tx.clone();
            let plugin = job.plugin.clone();
            let key = key.clone();
            tokio::spawn(async move {
                let result = collect::run(&plugin).await;
                let _ = tx.send(Action::Done(key, number, result));
            });
        }
    }
    fn snapshot(&self) -> ui::Snapshot {
        let mut seen = HashSet::new();
        let mut devices = vec![];
        let mut sources = vec![];
        for (key, job) in &self.jobs {
            let source = &self.cfg.collectors[key];
            let enabled = job.enabled(source);
            let names = job
                .devices
                .values()
                .map(|d| d.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let status = if !enabled {
                if source.enabled {
                    "Changed · enable again"
                } else {
                    "Disabled"
                }
                .into()
            } else if !job.error.is_empty() {
                job.error.clone()
            } else if job.last.is_some() {
                if names.is_empty() {
                    "No battery devices".into()
                } else {
                    names
                }
            } else {
                "Discovering…".into()
            };
            sources.push(ui::SourceRow {
                key: key.clone(),
                enabled,
                interval: source.interval,
                status,
                last: job.last,
            });
            if !enabled {
                continue;
            }
            for d in job.devices.values() {
                if let Some(serial) = d.serial.as_ref().filter(|s| !s.trim().is_empty())
                    && !seen.insert(serial.trim().to_ascii_lowercase())
                {
                    continue;
                }
                let id = format!("{key}/{}", d.id);
                devices.push((View::new(id, d, &self.cfg), d.name.clone(), key.clone()));
            }
        }
        ui::Snapshot {
            cfg: self.cfg.clone(),
            sources,
            devices,
            startup: self.startup,
            error: self.error.clone(),
        }
    }
    fn publish(
        &mut self,
        bus: &Connection,
        display: &watch::Sender<Vec<View>>,
        ui: &watch::Sender<Option<ui::Snapshot>>,
    ) {
        let snapshot = self.snapshot();
        let mut icons = vec![];
        for (v, _, _) in &snapshot.devices {
            if v.battery.is_some() && !v.low {
                self.notified.remove(&v.key);
            }
            if self.cfg.notifications && v.low && self.notified.insert(v.key.clone()) {
                let bus = bus.clone();
                let body = v.label();
                tokio::spawn(async move {
                    let hints = std::collections::HashMap::<String, zbus::zvariant::Value>::new();
                    if let Err(e) = bus
                        .call_method(
                            Some("org.freedesktop.Notifications"),
                            "/org/freedesktop/Notifications",
                            Some("org.freedesktop.Notifications"),
                            "Notify",
                            &(
                                "Razer Battery Tray",
                                0u32,
                                "battery-caution",
                                "Low battery",
                                body,
                                Vec::<String>::new(),
                                hints,
                                -1i32,
                            ),
                        )
                        .await
                    {
                        eprintln!("Notification: {e}")
                    }
                });
            }
            if v.visible {
                icons.push(v.clone())
            }
        }
        if icons.is_empty() {
            icons.push(View {
                key: "setup".into(),
                name: "Razer Battery Tray".into(),
                kind: "battery".into(),
                status: "Open settings".into(),
                battery: None,
                charging: false,
                color: 0x63df9b,
                digits: false,
                visible: true,
                low: false,
            });
        }
        display.send_if_modified(|old| {
            if old != &icons {
                *old = icons;
                true
            } else {
                false
            }
        });
        ui.send_replace(Some(snapshot));
    }
}
async fn run(
    mut app: App,
    bus: Connection,
    tx: Sender,
    mut rx: mpsc::UnboundedReceiver<Action>,
    ui: watch::Sender<Option<ui::Snapshot>>,
    events: std::sync::mpsc::Sender<Action>,
) {
    let (display, views) = watch::channel(vec![]);
    tokio::spawn(tray::run(bus.clone(), views, tx.clone()));
    let changes = tx.clone();
    let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if event.is_ok_and(|e| !matches!(e.kind, notify::EventKind::Access(_))) {
            let _ = changes.send(Action::Scan);
        }
    })
    .and_then(|mut w| {
        w.watch(&app.dir, notify::RecursiveMode::NonRecursive)?;
        Ok(w)
    });
    if let Err(e) = &watcher {
        eprintln!("Collector directory watch: {e}")
    }
    app.publish(&bus, &display, &ui);
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    let mut scan = tokio::time::interval(Duration::from_secs(60));
    scan.reset();
    loop {
        let action = tokio::select! {
            _=tick.tick()=>{app.poll(&tx);continue}
            _=scan.tick()=>Action::Scan,
            Some(a)=rx.recv()=>a,
        };
        match action {
            Action::Show => {
                let _ = events.send(Action::Show);
                continue;
            }
            Action::Quit => {
                let _ = events.send(Action::Quit);
                break;
            }
            Action::Scan => {
                if let Err(e) = app.scan() {
                    app.error = e.to_string()
                }
            }
            Action::Edit(k, f, v) => {
                app.error = app
                    .edit(k, &f, v)
                    .err()
                    .map(|e| e.to_string())
                    .unwrap_or_default()
            }
            Action::Refresh => {
                if let Err(e) = app.scan() {
                    app.error = e.to_string()
                }
                for j in app.jobs.values_mut() {
                    j.due = Instant::now();
                }
            }
            Action::Done(k, n, res) => {
                if let Some(j) = app.jobs.get_mut(&k).filter(|j| j.busy == Some(n)) {
                    j.finish(res)
                }
            }
        }
        app.poll(&tx);
        app.publish(&bus, &display, &ui);
    }
}
async fn register_control(
    builder: zbus::connection::Builder<'_>,
    tx: Sender,
) -> Result<Option<Connection>> {
    let bus = builder.serve_at("/Tray", Control(tx))?.build().await?;
    match bus
        .request_name_with_flags(APP, zbus::fdo::RequestNameFlags::DoNotQueue.into())
        .await
    {
        Ok(_) => Ok(Some(bus)),
        Err(zbus::Error::NameTaken) => {
            bus.call_method(Some(APP), "/Tray", Some(APP), "Show", &())
                .await?;
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}

fn main() -> Result<()> {
    // Frame generation is unnecessary for the tray's GTK window. Use the
    // LSFG layer's own opt-out while leaving GTK's renderer choice intact.
    // SAFETY: This runs at process entry, before Tokio or GTK starts threads.
    unsafe { std::env::set_var("DISABLE_LSFGVK", "1") };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .enable_all()
        .build()?;
    let (tx, rx) = mpsc::unbounded_channel();
    let Some(bus) = rt.block_on(register_control(
        zbus::connection::Builder::session()?,
        tx.clone(),
    ))?
    else {
        return Ok(());
    };
    let dir = xdg("XDG_DATA_HOME", ".local/share").join("razer-battery-tray/collectors");
    std::fs::create_dir_all(&dir)?;
    let config_path = xdg("XDG_CONFIG_HOME", ".config").join("razer-battery-tray/config.toml");
    let mut cfg = Config::load(&config_path)?;
    let show = !config_path.exists() || std::env::args().any(|a| a == "--settings");
    install::seed(&dir, &mut cfg, &config_path)?;
    let mut app = App {
        cfg,
        config_path,
        dir: dir.clone(),
        jobs: BTreeMap::new(),
        next: 0,
        notified: HashSet::new(),
        startup: service("is-enabled"),
        error: String::new(),
    };
    app.scan()?;
    let pending_approval = app.jobs.iter().any(|(key, job)| {
        let source = &app.cfg.collectors[key];
        source.enabled && !job.enabled(source)
    });
    if pending_approval {
        app.error = "A collector changed. Re-enable it in Collectors to resume polling.".into();
    }
    let (snapshots, updates) = watch::channel(None);
    let (events, commands) = std::sync::mpsc::channel();
    rt.spawn(run(app, bus, tx.clone(), rx, snapshots, events));
    ui::start(tx, updates, commands, dir, show || pending_approval)
}

#[cfg(test)]
mod tests;

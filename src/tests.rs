use super::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use zbus::connection::Builder;

pub fn peer_builders() -> (Builder<'static>, Builder<'static>) {
    let (a, b) = zbus::connection::socket::Channel::pair();
    let guid = zbus::Guid::generate();
    let server = Builder::authenticated_socket(a, guid.clone())
        .unwrap()
        .p2p();
    let client = Builder::authenticated_socket(b, guid).unwrap().p2p();
    (server, client)
}
pub async fn pair() -> (Connection, Connection) {
    let (server, client) = peer_builders();
    tokio::try_join!(server.build(), client.build()).unwrap()
}
async fn run_script(name: &str, scenario: &str) -> Vec<Device> {
    let dir = temp();
    let file = dir.join(name);
    let stderr = dir.join("stderr");
    let script = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("collectors")
            .join(name),
    )
    .unwrap();
    let (shebang, body) = script.split_once('\n').unwrap();
    let mock = include_str!("../tests/fake_bus.py");
    fs::write(
        &file,
        format!(
            "{shebang}\nimport sys\nsys.stderr = open({stderr:?}, 'w')\nscenario = '{scenario}'\n{mock}\n{body}"
        ),
    )
    .unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).unwrap();
    let plugin = collect::discover(&dir)
        .unwrap()
        .remove(&format!("external/{name}"))
        .unwrap();
    let result = collect::run(&plugin).await.unwrap();
    let diagnostics = fs::read_to_string(stderr).unwrap();
    fs::remove_dir_all(dir).unwrap();
    match (name, scenario) {
        ("openrazer", "timeout" | "charging_only") => assert!(diagnostics.is_empty()),
        ("openrazer", "unexpected") => assert!(diagnostics.contains("Unexpected driver failure")),
        _ => {}
    }
    result
}

#[tokio::test]
async fn headset_live_cached_and_offline() {
    for (mode, connected, battery, charging) in [
        ("live", true, Some(84), Some(true)),
        ("cached", true, Some(71), None),
        ("offline", false, None, None),
    ] {
        let d = run_script("blackshark", mode).await.remove(0);
        assert_eq!(d.id, "headset");
        assert_eq!(
            (d.connected, d.battery, d.charging),
            (connected, battery, charging)
        );
    }
}

#[tokio::test]
async fn openrazer_capability_serial_and_unknown() {
    let devices = run_script("openrazer", "live").await;
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].battery, Some(66));
    assert_ne!(devices[0].serial, devices[1].serial);
    assert_eq!(devices[1].battery, None);
    assert!(!devices[1].connected);
}
pub fn device(id: &str, kind: &str) -> Device {
    Device {
        id: id.into(),
        kind: kind.into(),
        serial: Some(id.into()),
        name: kind.into(),
        battery: Some(84),
        charging: Some(false),
        connected: true,
    }
}
fn temp() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("razer-test-{}", zbus::Guid::generate()));
    fs::create_dir(&dir).unwrap();
    dir
}
#[tokio::test]
async fn plugin_lifecycle() {
    let dir = temp();
    let file = dir.join("example");
    fs::write(&file, include_str!("../examples/demo.sh")).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).unwrap();
    let found = collect::discover(&dir).unwrap();
    let plugin = &found["external/example"];
    let job = Job::new(plugin.clone());
    let mut s = Source::default();
    assert!(!job.enabled(&s));
    s.enabled = true;
    s.digest = Some(plugin.hash.clone());
    assert!(job.enabled(&s));
    assert_eq!(collect::run(plugin).await.unwrap().len(), 5);
    fs::write(&file, "#!/bin/sh\necho invalid").unwrap();
    assert!(collect::run(plugin).await.is_err());
    let new = collect::discover(&dir)
        .unwrap()
        .remove("external/example")
        .unwrap();
    assert!(!Job::new(new.clone()).enabled(&s));
    assert!(collect::run(&new).await.is_err());
    fs::remove_file(file).unwrap();
    assert!(collect::discover(&dir).unwrap().is_empty());
    fs::remove_dir(dir).unwrap();
}
#[test]
fn settings_and_icons() {
    let dir = temp();
    let path = dir.join("config.toml");
    let mut cfg = Config::default();
    cfg.devices.insert(
        "test".into(),
        Appearance {
            visible: true,
            alias: "Travel mouse".into(),
            ..Default::default()
        },
    );
    cfg.save(&path).unwrap();
    let cfg = Config::load(&path).unwrap();
    fs::remove_dir_all(dir).unwrap();
    for size in [16, 22, 24, 32] {
        let mut images = HashSet::new();
        for kind in ["mouse", "keyboard", "headset", "controller", "other"] {
            let d = device("test", kind);
            let mut view = View::new("test".into(), &d, &cfg);
            assert!(view.visible);
            assert_eq!(view.name, "Travel mouse");
            for digits in [false, true] {
                view.digits = digits;
                for charging in [true, false] {
                    view.charging = charging;
                    view.color = cfg.palette.color(view.battery, charging);
                    let image = icon::render(&view, size);
                    assert_eq!(image.len(), (size * size * 4) as usize);
                    assert!(images.insert(image));
                }
            }
        }
    }
}
#[test]
fn hotplug_sleep_and_recovery() {
    let mut job = Job::new(Plugin {
        path: "test".into(),
        hash: String::new(),
    });
    let mut d = device("a", "mouse");
    job.finish(Ok(vec![d.clone()]));
    d.battery = Some(0);
    job.finish(Ok(vec![d.clone()]));
    assert!(!job.devices["a"].connected);
    d.battery = Some(80);
    job.finish(Ok(vec![d.clone()]));
    assert!(job.devices["a"].connected);
    job.finish(Ok(vec![]));
    assert!(!job.devices["a"].connected);
    job.finish(Err(anyhow::anyhow!("daemon unavailable")));
    job.finish(Ok(vec![d]));
    assert!(job.error.is_empty() && job.devices["a"].connected);
}

#[test]
fn selection_deduplication_and_persistence() {
    let dir = temp();
    let mut app = App {
        config_path: dir.join("config.toml"),
        dir: dir.clone(),
        cfg: Config::default(),
        startup: false,
        error: String::new(),
        next: 0,
        notified: HashSet::new(),
        jobs: BTreeMap::new(),
    };
    install::seed(&dir, &mut app.cfg, &app.config_path).unwrap();
    fs::write(dir.join("demo"), include_str!("../examples/demo.sh")).unwrap();
    fs::set_permissions(dir.join("demo"), fs::Permissions::from_mode(0o700)).unwrap();
    app.scan().unwrap();
    for key in ["external/openrazer", "external/blackshark"] {
        app.edit(key.into(), "enabled", "1".into()).unwrap();
    }
    let key = "external/demo";
    app.edit(key.into(), "enabled", "1".into()).unwrap();
    app.jobs
        .get_mut("external/openrazer")
        .unwrap()
        .finish(Ok(vec![device("a", "mouse"), device("b", "mouse")]));
    app.jobs
        .get_mut("external/blackshark")
        .unwrap()
        .finish(Ok(vec![device("c", "headset")]));
    app.jobs.get_mut(key).unwrap().finish(Ok(vec![
        device("a", "mouse"),
        device("d", "keyboard"),
        device("e", "controller"),
    ]));
    assert_eq!(app.snapshot().devices.len(), 5);
    for id in ["external/demo/e", "external/openrazer/b"] {
        app.edit(id.into(), "visible", "1".into()).unwrap();
    }
    app.edit("2".into(), "limit", "85".into()).unwrap();
    app.edit("2".into(), "palette", "#caeed0".into()).unwrap();
    assert!(app.edit("1".into(), "limit", "86".into()).is_err());
    app.cfg = Config::load(&app.config_path).unwrap();
    assert!(
        app.snapshot()
            .devices
            .iter()
            .all(|(v, _, _)| v.color == 0xcaeed0)
    );
    app.edit(String::new(), "reset_palette", String::new())
        .unwrap();
    assert_eq!(app.cfg.palette.limits, [15, 30, 60]);
    let visible = |app: &App| {
        app.snapshot()
            .devices
            .into_iter()
            .filter(|row| row.0.visible)
            .map(|row| row.0.key)
            .collect::<Vec<_>>()
    };
    assert_eq!(visible(&app), ["external/demo/e", "external/openrazer/b"]);
    app.edit("external/demo/e".into(), "offline", "1".into())
        .unwrap();
    app.jobs.get_mut(key).unwrap().finish(Ok(vec![]));
    assert_eq!(visible(&app), ["external/openrazer/b"]);
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn collector_timeout() {
    let dir = temp();
    let file = dir.join("slow");
    fs::write(&file, "#!/bin/sh\nsleep 30").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).unwrap();
    let plugin = collect::discover(&dir)
        .unwrap()
        .remove("external/slow")
        .unwrap();
    let result = tokio::time::timeout(Duration::from_secs(7), collect::run(&plugin))
        .await
        .unwrap();
    assert!(result.unwrap_err().to_string().contains("timed out"));
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn live_directory_changes() {
    let dir = temp();
    let mut app = App {
        config_path: dir.with_extension("toml"),
        dir: dir.clone(),
        cfg: Config::default(),
        startup: false,
        error: String::new(),
        next: 0,
        notified: HashSet::new(),
        jobs: BTreeMap::new(),
    };
    app.scan().unwrap();
    let (_server, bus) = pair().await;
    let (tx, rx) = mpsc::unbounded_channel();
    let (updates, mut snapshots) = watch::channel(None);
    let (events, _commands) = std::sync::mpsc::channel();
    let task = tokio::spawn(run(app, bus, tx.clone(), rx, updates, events));
    let wait_for = async |rx: &mut watch::Receiver<Option<ui::Snapshot>>,
                          count: usize,
                          enabled: bool,
                          devices: usize| {
        tokio::time::timeout(Duration::from_secs(3), async {
            rx.wait_for(|s| {
                s.as_ref().is_some_and(|s| {
                    s.sources.len() == count
                        && s.sources.iter().all(|row| row.enabled == enabled)
                        && s.devices.len() == devices
                })
            })
            .await
            .unwrap();
        })
        .await
        .unwrap();
    };
    wait_for(&mut snapshots, 0, false, 0).await;
    let file = dir.join("demo");
    fs::write(&file, include_str!("../examples/demo.sh")).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).unwrap();
    wait_for(&mut snapshots, 1, false, 0).await;
    tx.send(Action::Edit(
        "external/demo".into(),
        "enabled".into(),
        "1".into(),
    ))
    .unwrap();
    wait_for(&mut snapshots, 1, true, 5).await;
    fs::write(&file, "#!/bin/sh\nexit 1").unwrap();
    wait_for(&mut snapshots, 1, false, 0).await;
    fs::remove_file(file).unwrap();
    wait_for(&mut snapshots, 0, false, 0).await;
    tx.send(Action::Quit).unwrap();
    task.await.unwrap();
    fs::remove_file(dir.with_extension("toml")).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn startup_registers_control_from_sync_main() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (server, client) = peer_builders();
    let _server = rt.block_on(register_control(server, tx)).unwrap().unwrap();
    let client = rt.block_on(client.build()).unwrap();
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(3), async {
            client
                .call_method(Some(APP), "/Tray", Some(APP), "Show", &())
                .await
                .unwrap();
            assert!(matches!(rx.recv().await, Some(Action::Show)));
        })
        .await
        .unwrap();
    });
}

#[test]
fn palette_boundaries_charging_and_legacy_settings() {
    let cfg: Config = toml::from_str(
        r##"
        [devices.headset]
        visible = true
        digits = true
        color = "#0000ff"
    "##,
    )
    .unwrap();
    let mut d = device("headset", "headset");
    for (pct, band) in [
        (0, 0),
        (15, 0),
        (16, 1),
        (30, 1),
        (31, 2),
        (60, 2),
        (61, 3),
        (100, 3),
    ] {
        d.battery = Some(pct);
        for charging in [true, false] {
            d.charging = Some(charging);
            let v = View::new("headset".into(), &d, &cfg);
            assert!(v.digits && v.visible);
            assert_eq!(v.color, cfg.palette.colors[if charging { 4 } else { band }]);
        }
    }
}

#[test]
fn fill_rises_inside_the_silhouette_and_digits_mask_it() {
    for kind in ["mouse", "headset"] {
        let mut d = device("test", kind);
        d.battery = Some(50);
        let mut view = View::new("test".into(), &d, &Config::default());
        let image = icon::render(&view, 48);
        let pixel = |x: usize, y: usize| (y * 48 + x) * 4;
        let x = if kind == "mouse" { 15 } else { 9 };
        assert!(
            image[pixel(x, 12)..][..3]
                .iter()
                .zip([128, 138, 150])
                .all(|(c, expected)| c.abs_diff(expected) <= 1)
        );
        assert_eq!(&image[pixel(x, 32)..][..3], &[255, 216, 57]);
        assert_eq!(image[pixel(0, 0) + 3], 0);
        view.digits = true;
        let overlay = icon::render(&view, 48);
        assert!(overlay.chunks_exact(4).any(|p| p == [255, 255, 255, 255]));
        assert!(
            overlay
                .chunks_exact(4)
                .zip(image.chunks_exact(4))
                .any(|(p, base)| p[3] == 255 && p[0] < 20 && base[0] > 120)
        );
        assert_eq!(&image[..pixel(0, 9)], &overlay[..pixel(0, 9)]);
    }
}

#[test]
fn migrate_enabled_collectors_and_respect_user_files() {
    let dir = temp();
    let config = dir.join("config.toml");
    let mut cfg: Config = toml::from_str(
        r#"
        [collectors.blackshark]
        enabled=true
        interval=7
        [collectors.openrazer]
        enabled=true
        interval=5
        [devices."blackshark/headset"]
        visible=true
        digits=true
        [devices."openrazer/mouse123"]
        alias="Work"
        visible=true
    "#,
    )
    .unwrap();
    install::seed(&dir, &mut cfg, &config).unwrap();
    let mut cfg = Config::load(&config).unwrap();
    assert!(cfg.devices["external/blackshark/headset"].digits);
    assert_eq!(cfg.devices["external/openrazer/mouse123"].alias, "Work");
    assert_eq!(cfg.collectors["external/blackshark"].interval, 7);
    assert_eq!(cfg.collectors.len(), 2);
    let scripts = collect::discover(&dir).unwrap();
    assert_eq!(scripts.len(), 2);
    for (key, script) in scripts {
        assert!(Job::new(script).enabled(&cfg.collectors[&key]));
    }
    fs::remove_file(dir.join("blackshark")).unwrap();
    fs::write(dir.join("openrazer"), "#!/bin/sh\nexit 1").unwrap();
    install::seed(&dir, &mut cfg, &config).unwrap();
    let mut scripts = collect::discover(&dir).unwrap();
    assert_eq!(scripts.len(), 1);
    let changed = Job::new(scripts.remove("external/openrazer").unwrap());
    assert!(!changed.enabled(&cfg.collectors["external/openrazer"]));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn install_preserves_existing_scripts_and_requires_activation() {
    let dir = temp();
    let file = dir.join("openrazer");
    fs::write(&file, "#!/bin/sh\nexit 1").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).unwrap();
    let mut cfg = Config::default();
    cfg.collectors.insert(
        "openrazer".into(),
        Source {
            enabled: true,
            ..Source::default()
        },
    );
    install::seed(&dir, &mut cfg, &dir.join("config.toml")).unwrap();
    assert_eq!(fs::read_to_string(file).unwrap(), "#!/bin/sh\nexit 1");
    let scripts = collect::discover(&dir).unwrap();
    assert_eq!(scripts.len(), 2);
    for (key, script) in scripts {
        assert!(!Job::new(script).enabled(&cfg.collectors[&key]));
    }
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn receiver_stays_present_while_mouse_disconnects_and_reconnects() {
    let mut cfg = Config {
        hide_offline: true,
        ..Default::default()
    };
    let key = "external/openrazer/A";
    cfg.devices.insert(
        key.into(),
        Appearance {
            visible: true,
            ..Default::default()
        },
    );
    let mut job = Job::new(Plugin {
        path: "openrazer".into(),
        hash: String::new(),
    });
    for (mode, visible) in [
        ("live", true),
        ("timeout", false),
        ("timeout", false),
        ("live", true),
        ("charging_only", true),
        ("unexpected", true),
    ] {
        job.finish(Ok(run_script("openrazer", mode).await));
        let mouse = &job.devices["A"];
        assert_eq!(
            View::new(key.into(), mouse, &cfg).visible,
            visible,
            "{mode}"
        );
        if !visible {
            assert_eq!(mouse.status(), "Disconnected");
            let show_offline = Config {
                hide_offline: false,
                ..cfg.clone()
            };
            assert!(View::new(key.into(), mouse, &show_offline).visible);
        }
    }
}

# Razer Battery Tray

One Rust tray process with a GTK4 settings window. Every collector is a short-lived executable that prints a JSON report. The two included scripts are working examples of this interface.

- [openrazer](collectors/openrazer) discovers devices on the OpenRazer session bus and checks each for battery support.
- [blackshark](collectors/blackshark) queries blacksharkd for live battery and charging status and falls back to its cached percentage.

Both scripts use `/usr/bin/python3` and the system D-Bus bindings (`python-dbus` on Arch Linux or `python3-dbus` on Debian). Each script can run directly from a terminal in your desktop session.

## Try it on KDE Plasma

The bundled Linux x86-64 executable is in `target/release/`. Run this from the extracted project directory in a graphical session with GTK 4.10+ and a StatusNotifierItem host.

```sh
./target/release/razer-battery-tray --settings
```

On first launch the app copies the two scripts into `${XDG_DATA_HOME:-$HOME/.local/share}/razer-battery-tray/collectors/`. Open **Collectors** and enable the scripts you want. On upgrade, the app migrates the old intervals, activation and device settings. Prior activation applies only to the exact bundled content.

Edit the installed files to customize either collector. Re-enable a changed script to approve it. The app upgrades the original OpenRazer script to detect wireless disconnects, preserving custom scripts and removals. To restore a removed collector, copy it from `collectors/` back into the folder with its original filename and executable permissions.

Select **Show in tray** for the Basilisk and BlackShark. The colored portion of each silhouette fills from the bottom. **Show digits** overlays the percentage with a 2 px dark outline.

**Icon colors** sets the shared palette and the upper limit of each band. Defaults are red through 15%, orange through 30%, yellow through 60% and green above 60%. Charging overrides the band color with turquoise. Left-click any icon for settings. Right-click for readings, refresh and quit. Closing the window keeps the application running. Starting a second copy brings the existing window forward.

**General** controls low battery notifications, the threshold (20% by default), hiding disconnected devices, and login startup. Notifications apply to all devices from enabled collectors, including devices with hidden icons. OpenRazer can also send battery notifications independently. Preferences are stored in `$XDG_CONFIG_HOME/razer-battery-tray/config.toml`, normally under `~/.config`.

For a desktop smoke test, compare the two battery levels with the existing trays. Disconnect, reconnect and charge each device. Verify that settings survive a restart and that removing the last selected icon leaves a settings icon. Quit the test instance when finished.

## Build and test

Install Rust with Cargo, a C compiler, pkg-config, and GTK4 development files. The Rust core uses Tokio, zbus and Cairo. The GTK view in `src/settings.c` builds via pkg-config.

```sh
cargo test --locked
cargo build --release --locked
```

## User service

To make login startup available, install the executable and unit for your account.

```sh
install -Dm755 target/release/razer-battery-tray ~/.local/bin/razer-battery-tray
install -Dm644 packaging/razer-battery-tray.service ~/.config/systemd/user/razer-battery-tray.service
systemctl --user daemon-reload
```

**Start at login** toggles the new service for future sessions. The installed razer-tray-bin package also has a USB hotplug rule that starts razer-tray.service. When migrating later, mask that old tray service for your account and disable blackshark-tray.service. Keep blacksharkd and OpenRazer active.

## Add a collector

Choose **Collectors → Open collector folder**. The default directory is `~/.local/share/razer-battery-tray/collectors/`, respecting XDG_DATA_HOME. To try five simulated devices, including two mice with the same model name, run

```sh
install -Dm755 examples/demo.sh "${XDG_DATA_HOME:-$HOME/.local/share}/razer-battery-tray/collectors/demo"
```

Enable **demo** in Collectors. Removing the file removes the source and its icons. Changing its contents requires enabling it again. The app watches the folder and periodically rescans it. Click **Refresh** to rescan immediately.

Any executable regular file with a non-hidden filename can be a collector. Scripts need a shebang. The program runs with your account permissions, inherits your environment, and receives no arguments. Use absolute paths or XDG directories to find resources because the app launches the verified file through an open descriptor. Only enable trusted programs.

Exit successfully and print one UTF-8 JSON object to stdout per invocation. Send diagnostics to stderr. For example, a collector reading a battery from Linux sysfs could contain

```sh
#!/bin/sh
set -eu
battery=/sys/class/power_supply/BAT0
level=$(cat "$battery/capacity")
printf '{"version":1,"devices":[{"id":"BAT0","name":"Laptop","kind":"battery","connected":true,"battery":%s}]}\n' "$level"
```

- Each entry requires a stable, unique string `id`, a `name`, a `kind` and a boolean `connected`. Use `mouse`, `keyboard`, `controller` or `headset` for the matching silhouette. Other kinds use the battery symbol.
- Optional fields are integer `battery` (0–100), boolean `charging` and string `serial`. Omit unknown values or use null. When serials match, the first enabled collector in filename order supplies the reading.
- Return the full device list each time. Omitted devices are marked disconnected for the session. Settings are keyed by collector name and device ID.
- OpenRazer and BlackShark start at 5 seconds. New scripts default to 30 seconds. BlackShark updates arrive on each poll or manual refresh. Each can be set from 1 to 3600 seconds. Runs time out after 5 seconds and have a 1 MiB stdout limit. Invalid responses appear in Collectors and are retried on the next poll.

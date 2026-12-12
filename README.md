# Razer Battery Tray

A Linux tray app that shows battery levels for OpenRazer devices and BlackShark headsets. Each device gets its own icon, with optional percentage overlays.

## Screenshots

**Battery fill**

![Headset and mouse icons filled to different battery levels, including turquoise for charging.](docs/images/battery-fill.png)

**Percentage overlay**

![The same device icons with outlined battery percentages.](docs/images/battery-percent.png)

## Install

### Arch Linux and CachyOS (x86-64)

Download the package and `SHA256SUMS` from [GitHub Releases](https://github.com/Johannes7k75/razer-battery-tray/releases). In a desktop terminal, open the download folder and run the following, using the filename for the version you downloaded.

```sh
sha256sum --check SHA256SUMS
sudo pacman -U ./razer-battery-tray-0.1.0-1-x86_64.pkg.tar.zst
systemctl --user enable --now razer-battery-tray.service
```

### From source

You’ll need a systemd user session, a compatible tray such as KDE Plasma, and Rust, Cargo, Make, a C compiler, pkg-config, and GTK 4.10+ development files. The included collectors use Python 3, its D-Bus bindings, and the OpenRazer or BlackShark daemon for your devices.

```sh
git clone https://github.com/Johannes7k75/razer-battery-tray.git
cd razer-battery-tray
make install
```

The installer builds the app, starts its user service, and enables it at login. Once it’s running, the installer stops any legacy BlackShark and Razer tray services and masks the legacy Razer tray so it stays stopped on USB reconnect.

## Set up your devices

Click the tray icon to open settings, then choose the collectors you need.

| Collector | Reads battery data from |
| --- | --- |
| [openrazer](collectors/openrazer) | OpenRazer devices with battery support, including the Basilisk V3 Pro |
| [blackshark](collectors/blackshark) | The BlackShark V2 X HyperSpeed through `blacksharkd` |

Enable the collector in **Collectors**. Once its devices appear under **Devices**, select **Show in tray** for each one you want to monitor. Adjust the polling interval in **Collectors**, the palette in **Icon colors**, and offline visibility in **General**.

## Create a collector

A collector is an executable that the tray runs at the polling interval. Each run prints one JSON report to stdout and exits. Start with this test script, which reports a mouse at 84%.

```sh
collector_dir="${XDG_DATA_HOME:-$HOME/.local/share}/razer-battery-tray/collectors"
mkdir -p "$collector_dir"
cat > "$collector_dir/example-mouse" <<'EOF'
#!/bin/sh
cat <<'JSON'
{
  "version": 1,
  "devices": [
    {"id": "my-mouse", "name": "Example mouse", "kind": "mouse",
     "connected": true, "battery": 84, "charging": false}
  ]
}
JSON
EOF
chmod +x "$collector_dir/example-mouse"
"$collector_dir/example-mouse"
```

In **Collectors**, click **Refresh** and enable **example-mouse**. Then select **Show in tray** for **Example mouse** on the **Devices** tab.

For a real device, replace the sample values with readings from your device or service. Keep the `id` stable between runs so the tray remembers its settings. Report `connected: false` when the device goes offline. Send diagnostics to stderr so stdout stays valid JSON. After editing a collector, enable it again to approve the updated script.

See the [collector guide](docs/collectors.md) for supported fields, polling limits, and a sysfs battery example.

## Release a version

Update the version in `Cargo.toml` and `Cargo.lock`, then commit the release changes. Create and push a matching tag.

```sh
git tag -a v0.1.0 -m "Razer Battery Tray v0.1.0"
git push origin v0.1.0
```

GitHub Actions tests the tagged code, builds the Arch package and checksum, and publishes them to GitHub Releases.

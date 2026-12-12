#!/usr/bin/env bash
set -euo pipefail

project_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
unit_dir="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
unit=razer-battery-tray.service
bus_name=io.github.RazerBatteryTray

case "$*" in
    --help)
        printf 'Usage: %s [--prebuilt]\n' "${0##*/}"
        printf 'Install and start the user service, then stop the legacy trays.\n'
        printf 'Use --prebuilt to install the release binary already in target/release.\n'
        exit 0
        ;;
    ""|--prebuilt) ;;
    *) printf 'Usage: %s [--prebuilt]\n' "${0##*/}" >&2; exit 2 ;;
esac

systemctl --user show-environment >/dev/null
if [[ $# == 0 ]]; then
    "${CARGO:-cargo}" build --locked --release \
        --manifest-path "$project_dir/Cargo.toml" --target-dir "$project_dir/target"
fi

install -Dm755 "$project_dir/target/release/razer-battery-tray" "$HOME/.local/bin/razer-battery-tray"
install -Dm644 "$project_dir/packaging/$unit" "$unit_dir/$unit"
systemctl --user daemon-reload

tray_pid() {
    busctl --user call org.freedesktop.DBus /org/freedesktop/DBus \
        org.freedesktop.DBus GetConnectionUnixProcessID s "$bus_name" 2>/dev/null |
        cut -d ' ' -f 2
}

manual_pid=$(tray_pid || true)
service_pid=$(systemctl --user show --property=MainPID --value "$unit")
if [[ -n "$manual_pid" && "$manual_pid" != "$service_pid" ]]; then
    executable=$(readlink "/proc/$manual_pid/exe")
    executable=${executable% (deleted)}
    if [[ ${executable##*/} != razer-battery-tray ]]; then
        printf 'The tray D-Bus name belongs to an unexpected executable.\n' >&2
        exit 1
    fi
    kill -TERM "$manual_pid"
    for ((attempt=0; attempt<50; attempt++)); do
        [[ -z $(tray_pid || true) ]] && break
        sleep 0.1
    done
fi

systemctl --user restart "$unit"
ready=false
for ((attempt=0; attempt<50; attempt++)); do
    service_pid=$(systemctl --user show --property=MainPID --value "$unit")
    if [[ "$service_pid" != 0 && $(tray_pid || true) == "$service_pid" ]]; then
        sleep 1
        [[ $(tray_pid || true) == "$service_pid" ]] || continue
        ready=true
        break
    fi
    sleep 0.1
done
if [[ "$ready" != true ]]; then
    printf 'The unified tray did not start. Check the user service journal.\n' >&2
    journalctl --user -u "$unit" -n 15 --no-pager
    exit 1
fi

systemctl --user enable "$unit"
if systemctl --user cat blackshark-tray.service >/dev/null 2>&1; then
    systemctl --user disable --now blackshark-tray.service
fi
mouse_tray_state=$(systemctl --user is-enabled razer-tray.service 2>/dev/null || true)
if [[ "$mouse_tray_state" == masked ]]; then
    systemctl --user stop razer-tray.service
elif systemctl --user cat razer-tray.service >/dev/null 2>&1; then
    systemctl --user disable --now razer-tray.service
    systemctl --user mask razer-tray.service
fi

printf 'Installed and enabled the unified tray. Any installed legacy trays were stopped.\n'

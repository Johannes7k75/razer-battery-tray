# Collector interface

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

#!/usr/bin/env bash
set -euo pipefail
if (( EUID != 0 )); then
    printf 'Run this script with administrator privileges using sudo %s\n' "$0" >&2
    exit 1
fi
project_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
install -Dm644 "$project_dir/packaging/udev/70-hyperx-control.rules" /etc/udev/rules.d/70-hyperx-control.rules
udevadm control --reload-rules
printf 'USB permission rule installed. Reconnect the HyperX dongle.\n'

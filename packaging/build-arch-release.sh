#!/usr/bin/env bash
set -euo pipefail

tag=${1:-}
if [[ ! "$tag" =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]; then
    printf 'Expected a release tag in the form vMAJOR.MINOR.PATCH.\n' >&2
    exit 2
fi
if [[ $(uname -m) != x86_64 ]]; then
    printf 'This release package targets x86-64 Arch Linux.\n' >&2
    exit 2
fi

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
project_dir=$PWD
export RAZER_PACKAGE_VERSION=${tag#v}
version=$(cargo metadata --locked --no-deps --format-version 1 | python3 -c     'import json, sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "razer-battery-tray"))')
if [[ "$version" != "$RAZER_PACKAGE_VERSION" ]]; then
    printf 'Tag %s does not match Cargo.toml version %s.\n' "$tag" "$version" >&2
    exit 2
fi

cargo build --locked --release --target-dir "$project_dir/target"
package_dir=$(mktemp -d)
trap 'rm -rf -- "$package_dir"' EXIT
cp -- packaging/arch/PKGBUILD target/release/razer-battery-tray "$package_dir/"
sed 's|^ExecStart=.*|ExecStart=/usr/bin/razer-battery-tray|' \
    packaging/razer-battery-tray.service > "$package_dir/razer-battery-tray.service"

cd -- "$package_dir"
makepkg --geninteg >> PKGBUILD
makepkg --noconfirm
asset="razer-battery-tray-$version-1-x86_64.pkg.tar.zst"
sha256sum "$asset" > SHA256SUMS
install -Dm644 "$asset" "$project_dir/dist/$asset"
install -Dm644 SHA256SUMS "$project_dir/dist/SHA256SUMS"

#!/usr/bin/env bash
# Build an x86_64 AppImage from a packaged Linux desktop directory.
#
# Usage: packaging/linux/build-appimage.sh <app_dir> <version> <out_dir>
set -euo pipefail

if [[ $# -ne 3 ]]; then
  echo "Usage: $0 <app_dir> <version> <out_dir>" >&2
  exit 2
fi

app_dir=$1
version=$2
out_dir=$3

repo_root=$(cd "$(dirname "$0")/../.." && pwd)
[[ -d "$app_dir" ]] || { echo "error: app_dir not found: $app_dir" >&2; exit 1; }

appimagetool_bin=${APPIMAGETOOL:-appimagetool}
command -v "$appimagetool_bin" >/dev/null || {
  echo "error: appimagetool not found in PATH (set APPIMAGETOOL or install appimagetool)" >&2
  exit 1
}

runner=$(find "$app_dir" -maxdepth 1 -type f -executable -print | head -n 1)
[[ -n "$runner" ]] || { echo "error: no executable runner found in $app_dir" >&2; exit 1; }
runner_name=$(basename "$runner")

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

appdir="$stage/XCPC-Workstation.AppDir"
install -dm755 "$appdir/usr/lib/xcpc-workstation"
cp -a "$app_dir/." "$appdir/usr/lib/xcpc-workstation/"

cat > "$appdir/AppRun" <<EOF
#!/usr/bin/env sh
HERE=\$(CDPATH= cd -- "\$(dirname -- "\$0")" && pwd)
exec "\$HERE/usr/lib/xcpc-workstation/$runner_name" "\$@"
EOF
chmod 755 "$appdir/AppRun"

install -Dm644 \
  "$repo_root/packaging/linux/dev.xcpc.workstation.desktop" \
  "$appdir/dev.xcpc.workstation.desktop"
install -Dm644 \
  "$repo_root/assets/brand/icon-256.png" \
  "$appdir/dev.xcpc.workstation.png"
ln -s dev.xcpc.workstation.png "$appdir/.DirIcon"

mkdir -p "$out_dir"
out_appimage="$out_dir/xcpc-workstation-${version}-linux-x86_64.AppImage"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$appimagetool_bin" "$appdir" "$out_appimage"
chmod +x "$out_appimage"
echo "Built $out_appimage"

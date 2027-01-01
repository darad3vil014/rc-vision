#!/usr/bin/env bash
set -euo pipefail

# Install RCVision binary, application icons, and desktop entry into ~/.local
# so Pop!_OS / COSMIC / GNOME / KDE launchers display the app name and icon cleanly.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_SRC="${SCRIPT_DIR}/rc-vision-app"
DESKTOP_SRC="${SCRIPT_DIR}/org.rcvision.RCVision.desktop"
PNG_SRC="${SCRIPT_DIR}/org.rcvision.RCVision.png"
SVG_SRC="${SCRIPT_DIR}/org.rcvision.RCVision.svg"

if [[ ! -f "${BIN_SRC}" ]]; then
  echo "Error: ${BIN_SRC} not found. Run this script from inside the RCVision Linux bundle directory." >&2
  exit 1
fi

BIN_DIR="${HOME}/.local/bin"
APP_DIR="${HOME}/.local/share/applications"
ICON_PNG_DIR="${HOME}/.local/share/icons/hicolor/256x256/apps"
ICON_SVG_DIR="${HOME}/.local/share/icons/hicolor/scalable/apps"

mkdir -p "${BIN_DIR}" "${APP_DIR}" "${ICON_PNG_DIR}" "${ICON_SVG_DIR}"

install -m 755 "${BIN_SRC}" "${BIN_DIR}/rc-vision-app"
install -m 644 "${PNG_SRC}" "${ICON_PNG_DIR}/org.rcvision.RCVision.png"
install -m 644 "${SVG_SRC}" "${ICON_SVG_DIR}/org.rcvision.RCVision.svg"
sed "s|^Exec=.*|Exec=${BIN_DIR}/rc-vision-app|" "${DESKTOP_SRC}" > "${APP_DIR}/org.rcvision.RCVision.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q "${APP_DIR}" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "${HOME}/.local/share/icons/hicolor" >/dev/null 2>&1 || true
fi

echo "Installed RCVision to ${BIN_DIR}/rc-vision-app"
echo "Desktop entry installed at ${APP_DIR}/org.rcvision.RCVision.desktop"
echo "Ensure ${BIN_DIR} is on your PATH, or launch RCVision from your application launcher."

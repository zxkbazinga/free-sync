#!/usr/bin/env bash
# 从 Tauri 生成的 .app 制作 dmg。
# 不直接使用 Tauri 内置 dmg 打包器：它的 create-dmg 脚本依赖旧版 hdiutil 行为，
# 在 macOS 27 上会因挂载检测失败而中断。
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "非 macOS 系统，跳过 dmg 打包。"
  exit 0
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET_TRIPLE="${TAURI_TARGET_TRIPLE:-}"
if [[ -n "$TARGET_TRIPLE" ]]; then
  BUNDLE_ROOT="$ROOT/src-tauri/target/$TARGET_TRIPLE/release/bundle"
else
  BUNDLE_ROOT="$ROOT/src-tauri/target/release/bundle"
fi
APP="$BUNDLE_ROOT/macos/FreeSync.app"

if [[ ! -d "$APP" ]]; then
  echo "找不到 $APP，请先运行 npm run tauri:build" >&2
  exit 1
fi

# 先签名（同时清除 quarantine），避免打开时提示“应用已损坏”。
bash "$ROOT/scripts/sign_macos_app.sh" "$APP"

VERSION="$(node -p "require('$ROOT/package.json').version")"
case "$(uname -m)" in
  arm64) ARCH_NAME="aarch64" ;;
  x86_64) ARCH_NAME="x86_64" ;;
  *) ARCH_NAME="$(uname -m)" ;;
esac

OUT_DIR="$BUNDLE_ROOT/dmg"
mkdir -p "$OUT_DIR"
DMG="$OUT_DIR/FreeSync_${VERSION}_${ARCH_NAME}.dmg"
rm -f "$DMG"

xattr -dr com.apple.quarantine "$APP" 2>/dev/null || true
hdiutil create -volname "FreeSync" -srcfolder "$APP" -ov -format UDZO "$DMG"
xattr -dr com.apple.quarantine "$DMG" 2>/dev/null || true
echo "已生成安装包: $DMG"

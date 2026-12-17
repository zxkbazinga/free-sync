#!/usr/bin/env bash
# 从 Tauri 生成的 .app 制作「拖拽安装」DMG。
#
# 打开 dmg 后会看到 FreeSync.app 和 Applications 快捷方式，
# 把 app 图标拖到 Applications 即可完成安装，不用再自己打开系统的应用程序目录。
#
# 不直接使用 Tauri 内置 dmg 打包器：它的 create-dmg 依赖旧版 hdiutil 行为，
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
xattr -dr com.apple.quarantine "$APP" 2>/dev/null || true

VERSION="$(node -p "require('$ROOT/package.json').version")"
if [[ "$TARGET_TRIPLE" == *universal* ]]; then
  ARCH_NAME="universal"
else
  case "$(uname -m)" in
    arm64) ARCH_NAME="aarch64" ;;
    x86_64) ARCH_NAME="x86_64" ;;
    *) ARCH_NAME="$(uname -m)" ;;
  esac
fi

OUT_DIR="$BUNDLE_ROOT/dmg"
mkdir -p "$OUT_DIR"
DMG="$OUT_DIR/FreeSync_${VERSION}_${ARCH_NAME}.dmg"
rm -f "$DMG"

STAGE="$(mktemp -d "${TMPDIR:-/tmp}/freesync-dmg.XXXXXX")"
RW_DMG="$STAGE/FreeSync-rw.dmg"
MOUNT=""
cleanup() {
  if [[ -n "$MOUNT" ]]; then
    hdiutil detach "$MOUNT" -force 2>/dev/null || true
  fi
  rm -rf "$STAGE"
}
trap cleanup EXIT

APP_MB="$(du -sm "$APP" | awk '{print $1}')"
# 留出 HFS+ 元数据、DS_Store 与后续写入的余量。
SIZE_MB=$((APP_MB + 60))

# 先清掉可能残留的同名卷，保证挂载到 /Volumes/FreeSync（Finder 才能识别为 disk）。
hdiutil detach "/Volumes/FreeSync" -force 2>/dev/null || true
echo "创建可写镜像（${SIZE_MB} MB）…"
hdiutil create \
  -size "${SIZE_MB}m" \
  -fs HFS+ \
  -volname "FreeSync" \
  -type UDIF \
  -layout SPUD \
  "$RW_DMG" >/dev/null

ATTACH_OUT="$(hdiutil attach "$RW_DMG" -noverify -noautoopen)"
MOUNT="$(printf '%s\n' "$ATTACH_OUT" | awk '/\/Volumes\// {print $3; exit}')"
if [[ -z "$MOUNT" || ! -d "$MOUNT" ]]; then
  echo "挂载可写镜像失败：$ATTACH_OUT" >&2
  exit 1
fi

# Applications 快捷方式是拖拽安装的关键：直接把 app 拖到这个图标即可。
cp -R "$APP" "$MOUNT/FreeSync.app"
ln -s /Applications "$MOUNT/Applications"

# 安装窗口背景与卷图标：dmg 挂载后桌面上的磁盘图标也用 FreeSync 的新 logo。
ICON_DIR="$ROOT/src-tauri/icons"
mkdir -p "$MOUNT/.background"
if [[ -f "$ICON_DIR/dmg-background.png" ]]; then
  cp "$ICON_DIR/dmg-background.png" "$MOUNT/.background/background.png"
fi
if [[ -f "$ICON_DIR/icon.icns" ]]; then
  cp "$ICON_DIR/icon.icns" "$MOUNT/.VolumeIcon.icns"
  if command -v SetFile >/dev/null 2>&1; then
    SetFile -a C "$MOUNT" 2>/dev/null || echo "卷图标标记失败（不影响安装）"
  fi
fi

# 布置 Finder 窗口：图标视图、固定两个图标的位置，打开即是一个安装界面。
# CI 上 Finder 自动化可能没有权限，失败也不影响 dmg 里的 Applications 链接。
AS="$STAGE/layout.applescript"
cat >"$AS" <<'APPLESCRIPT'
tell application "Finder"
  tell disk "FreeSync"
    open
    delay 1
    set current view of container window to icon view
    set toolbar visible of container window to false
    set statusbar visible of container window to false
    set bounds of container window to {100, 100, 660, 380}
    set opts to icon view options of container window
    set arrangement of opts to not arranged
    set icon size of opts to 96
    try
      set background picture of opts to file ".background:background.png"
    end try
    set position of item "FreeSync.app" of container window to {160, 190}
    set position of item "Applications" of container window to {440, 190}
    update without registering applications
    delay 1
    close
  end tell
end tell
APPLESCRIPT

# macOS 没有 GNU timeout，用 perl alarm 给 Finder 交互加硬超时。
if perl -e 'alarm 25; exec @ARGV' osascript "$AS" >/dev/null 2>&1; then
  echo "已设置拖拽安装窗口布局"
else
  echo "窗口布局美化不可用（不影响拖拽安装，DMG 内已含 Applications 快捷方式）"
fi

hdiutil detach "$MOUNT" -force >/dev/null
MOUNT=""
hdiutil convert "$RW_DMG" -format UDZO -o "$DMG" -ov >/dev/null
xattr -dr com.apple.quarantine "$DMG" 2>/dev/null || true

# 校验最终只读镜像里确实保留了两个图标。
if VERIFY="$(hdiutil attach "$DMG" -noverify -noautoopen 2>/dev/null \
  | awk '/\/Volumes\// {print $3; exit}')" && [[ -n "$VERIFY" ]]; then
  if [[ -L "$VERIFY/Applications" && -d "$VERIFY/FreeSync.app" ]]; then
    echo "校验通过：DMG 内含 FreeSync.app 与 Applications 快捷方式"
  else
    echo "警告：DMG 内未找到 Applications 快捷方式" >&2
  fi
  hdiutil detach "$VERIFY" -force >/dev/null 2>&1 || true
else
  echo "警告：无法挂载 DMG 做内容校验（不影响产物生成）" >&2
fi

echo "已生成安装包: $DMG"

#!/usr/bin/env bash
# 对 macOS .app 进行代码签名。
#
# - 默认使用 ad-hoc 签名（本机签名），可避免本机打开时出现“已损坏”的误报。
# - 如果提供了 Apple Developer ID 证书（环境变量），则使用正式签名，便于分发。
#
# 环境变量：
#   MACOS_CERT_P12_BASE64  Developer ID Application 证书的 base64 内容
#   MACOS_CERT_PASSWORD    该 p12 证书的密码
#   MACOS_SIGNING_IDENTITY  可选，签名身份名称，默认自动查找 Developer ID Application
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "非 macOS 系统，跳过签名。"
  exit 0
fi

APP="${1:-}"
if [[ -z "$APP" || ! -d "$APP" ]]; then
  echo "用法: bash scripts/sign_macos_app.sh <path/to/FreeSync.app>" >&2
  exit 1
fi

echo "签名应用: $APP"
# 隔离属性会让 Gatekeeper 误报“应用已损坏”，先递归清除。
xattr -dr com.apple.quarantine "$APP" 2>/dev/null || true

if [[ -n "${MACOS_CERT_P12_BASE64:-}" && -n "${MACOS_CERT_PASSWORD:-}" ]]; then
  echo "使用 Developer ID 证书签名。"
  TMP_DIR="$(mktemp -d)"
  KEYCHAIN="$TMP_DIR/free-sync-signing.keychain-db"
  P12="$TMP_DIR/cert.p12"
  KEYCHAIN_PASSWORD="$(openssl rand -hex 24)"
  cleanup() {
    security delete-keychain "$KEYCHAIN" 2>/dev/null || true
    rm -rf "$TMP_DIR"
  }
  trap cleanup EXIT

  printf '%s' "$MACOS_CERT_P12_BASE64" | base64 --decode > "$P12"
  security create-keychain -p "$KEYCHAIN_PASSWORD" "$KEYCHAIN"
  security set-keychain-settings -lut 21600 "$KEYCHAIN"
  security unlock-keychain -p "$KEYCHAIN_PASSWORD" "$KEYCHAIN"
  security import "$P12" -k "$KEYCHAIN" -P "$MACOS_CERT_PASSWORD" -T /usr/bin/codesign >/dev/null
  security set-key-partition-list -S apple-tool:,apple:,codesign: \
    -s -k "$KEYCHAIN_PASSWORD" "$KEYCHAIN" >/dev/null

  IDENTITY="${MACOS_SIGNING_IDENTITY:-}"
  if [[ -z "$IDENTITY" ]]; then
    IDENTITY="$(security find-identity -v -p codesigning "$KEYCHAIN" \
      | awk -F'"' '/Developer ID Application/{print $2; exit}')"
  fi
  if [[ -z "$IDENTITY" ]]; then
    echo "未在证书中找到 Developer ID Application 身份。" >&2
    exit 1
  fi

  codesign --force --deep --options runtime --timestamp \
    --sign "$IDENTITY" --keychain "$KEYCHAIN" "$APP"
else
  echo "未提供 Developer ID 证书，使用 ad-hoc 签名。"
  codesign --force --deep --sign - "$APP"
fi

# 再清一次，避免签名过程带入隔离属性。
xattr -dr com.apple.quarantine "$APP" 2>/dev/null || true
codesign --verify --deep --strict --verbose=2 "$APP"
echo "签名完成: $APP"

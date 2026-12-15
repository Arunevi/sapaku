#!/bin/sh
# Pemasang Sapaku untuk macOS, tanpa peringatan "Apple could not verify".
# Pakai: curl -fsSL https://sapaku.temuhati.site/update/install.sh | sh
set -eu
BASE="https://sapaku.temuhati.site/update"
APP="/Applications/Sapaku.app"
[ "$(uname -s)" = Darwin ] || { echo "Skrip ini khusus macOS."; exit 1; }

echo "→ Mencari versi terbaru Sapaku…"
JSON=$(curl -fsSL "$BASE/latest.json")
VER=$(printf '%s' "$JSON" | tr -d '\n' | sed -n 's/.*"version"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')
URL=$(printf '%s' "$JSON" | tr ',' '\n' | sed -n 's/.*"url"[[:space:]]*:[[:space:]]*"\([^"]*\.app\.tar\.gz\)".*/\1/p' | head -n1)
[ -n "$URL" ] || { echo "Tidak menemukan file Mac di server update."; exit 1; }

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
# Selalu pakai ${VER}: bash 3.2 bawaan Mac menganggap byte "…" bagian dari nama variabel.
echo "→ Mengunduh Sapaku ${VER:-terbaru}…"
curl -fL --progress-bar "$URL" -o "$TMP/sapaku.tar.gz"
tar -xzf "$TMP/sapaku.tar.gz" -C "$TMP"
[ -d "$TMP/Sapaku.app" ] || { echo "Isi unduhan tidak sesuai."; exit 1; }

pkill -x Sapaku 2>/dev/null || true
echo "→ Memasang ke /Applications…"
if [ -w /Applications ] && { [ ! -e "$APP" ] || [ -w "$APP" ]; }; then
  rm -rf "$APP"; mv "$TMP/Sapaku.app" "$APP"
  xattr -dr com.apple.quarantine "$APP" 2>/dev/null || true
else
  echo "  (perlu kata sandi Mac Anda)"
  sudo rm -rf "$APP"; sudo mv "$TMP/Sapaku.app" "$APP"
  sudo xattr -dr com.apple.quarantine "$APP" 2>/dev/null || true
fi
echo "✓ Sapaku ${VER:-terbaru} terpasang. Membuka…"
open "$APP"

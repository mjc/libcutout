#!/usr/bin/env bash
set -euo pipefail

repo_root="${DEVENV_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
abi="${CUTOUT_ANDROID_ABI:-arm64-v8a}"
keystore="${CUTOUT_ANDROID_RELEASE_KEYSTORE:-$HOME/.config/secrets/android-release.keystore}"
password_file="${CUTOUT_ANDROID_RELEASE_KEYSTORE_PASSWORD_FILE:-$HOME/.config/secrets/android-release.password}"
alias_name="${CUTOUT_ANDROID_RELEASE_KEYSTORE_ALIAS:-cutout-release}"
expected_cert_sha256="${CUTOUT_ANDROID_RELEASE_KEYSTORE_SHA256:-94bc38434b9423f8941e58b193dbefd14de8d7dec083e7ea4033d428110b004a}"
expected_cert_sha256="${expected_cert_sha256//:/}"
expected_cert_sha256="$(printf '%s' "$expected_cert_sha256" | tr '[:upper:]' '[:lower:]')"
download_host="${CUTOUT_ANDROID_DOWNLOAD_HOST:-tina}"
download_path="${CUTOUT_ANDROID_DOWNLOAD_PATH:-/var/lib/cutout-downloads/cutout-alpha.apk}"
download_url="${CUTOUT_ANDROID_DOWNLOAD_URL:-https://cutout.lol/downloads/cutout-alpha.apk}"
skip_upload="${CUTOUT_ANDROID_SKIP_UPLOAD:-0}"

if [[ ! -r "$keystore" ]]; then
  echo "error: missing readable Android release keystore at $keystore" >&2
  exit 1
fi
if [[ ! -r "$password_file" ]]; then
  echo "error: missing readable Android release password file at $password_file" >&2
  exit 1
fi
if [[ -z "${ANDROID_SDK_ROOT:-}" || ! -d "$ANDROID_SDK_ROOT/build-tools" ]]; then
  echo "error: ANDROID_SDK_ROOT/build-tools is not available" >&2
  exit 1
fi

build_tools="$(find "$ANDROID_SDK_ROOT/build-tools" -mindepth 1 -maxdepth 1 \( -type d -o -type l \) | sort -V | tail -n 1)"
if [[ -z "$build_tools" || ! -x "$build_tools/zipalign" || ! -x "$build_tools/apksigner" ]]; then
  echo "error: zipalign/apksigner not found under $ANDROID_SDK_ROOT/build-tools" >&2
  exit 1
fi

release_dir="$repo_root/target/android-tests/build/outputs/apk/release"
unsigned_apk="$release_dir/cutout-release-unsigned.apk"
aligned_apk="$release_dir/cutout-release-aligned.apk"
signed_apk="$release_dir/cutout-release-signed.apk"

gradle --no-daemon --max-workers=2 --console=plain \
  --project-cache-dir "$repo_root/target/android-tests/gradle-cache" \
  -Pcutout.android.abi="$abi" \
  -p "$repo_root/android" \
  :assembleRelease

if [[ ! -f "$unsigned_apk" ]]; then
  echo "error: expected unsigned release APK at $unsigned_apk" >&2
  exit 1
fi

pw_tmp="$(mktemp)"
cleanup() {
  rm -f "$pw_tmp"
}
trap cleanup EXIT
chmod 600 "$pw_tmp"
# Fleet password file stores the raw password on line 1 (not KEY=VALUE).
head -n 1 "$password_file" | tr -d '\r\n' > "$pw_tmp"
if [[ ! -s "$pw_tmp" ]]; then
  echo "error: release password file is empty on line 1: $password_file" >&2
  exit 1
fi

rm -f "$aligned_apk" "$signed_apk"
"$build_tools/zipalign" -f -p 4 "$unsigned_apk" "$aligned_apk"
"$build_tools/apksigner" sign \
  --ks "$keystore" \
  --ks-key-alias "$alias_name" \
  --ks-pass "file:$pw_tmp" \
  --out "$signed_apk" \
  "$aligned_apk"
rm -f "$pw_tmp"

cert_line="$("$build_tools/apksigner" verify --print-certs "$signed_apk" | grep -m 1 'certificate SHA-256 digest:' || true)"
actual_cert_sha256="$(printf '%s' "$cert_line" | sed -E 's/.*digest:[[:space:]]*//' | tr -d ':' | tr '[:upper:]' '[:lower:]')"
if [[ "$actual_cert_sha256" != "$expected_cert_sha256" ]]; then
  echo "error: signed APK cert SHA-256 mismatch (expected $expected_cert_sha256, got ${actual_cert_sha256:-none})" >&2
  exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
  local_sha="$(sha256sum "$signed_apk" | awk '{print $1}')"
else
  local_sha="$(shasum -a 256 "$signed_apk" | awk '{print $1}')"
fi
apk_size="$(wc -c < "$signed_apk" | tr -d '[:space:]')"
printf 'signed_apk=%s\napk_bytes=%s\napk_sha256=%s\ncert_sha256=%s\n' \
  "$signed_apk" "$apk_size" "$local_sha" "$actual_cert_sha256"

if [[ "$skip_upload" == "1" ]]; then
  exit 0
fi

remote_dir="$(dirname "$download_path")"
remote_base="$(basename "$download_path")"
remote_tmp="$remote_dir/.${remote_base}.tmp"

scp "$signed_apk" "${download_host}:${remote_tmp}"
remote_sha="$(ssh -o BatchMode=yes "$download_host" "chmod 0644 '$remote_tmp' && mv -f '$remote_tmp' '$download_path' && sha256sum '$download_path' | awk '{print \$1}'")"
if [[ "$remote_sha" != "$local_sha" ]]; then
  echo "error: remote SHA-256 mismatch (expected $local_sha, got ${remote_sha:-none})" >&2
  exit 1
fi

# Check HTTPS HEAD from the hosting node (avoids macOS LibreSSL cert-hash issue).
headers="$(ssh -o BatchMode=yes "$download_host" "curl -sSI '$download_url'")"
status_line="$(printf '%s\n' "$headers" | head -n 1 | tr -d '\r')"
printf 'url=%s\nhttp_status=%s\n' "$download_url" "$status_line"
if [[ "$status_line" != *" 200"* ]]; then
  echo "error: expected HTTP 200 for $download_url, got: $status_line" >&2
  exit 1
fi
printf '%s\n' "$headers" | grep -iE '^(content-type|content-length|last-modified|etag|cache-control|x-robots-tag):' | tr -d '\r'

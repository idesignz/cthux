# shellcheck shell=bash
# The files that cthux loads to update itself. Sourced by the scripts that make them.

# pack_update <app> <folder>
pack_update() {
  # macOS's tar adds a ._ file for each file with attributes.
  COPYFILE_DISABLE=1 tar --no-xattrs -czf "$2/cthux.app.tar.gz" -C "$(dirname "$1")" "$(basename "$1")"
}

# sign_update <archive> <version> <tauri>
# The key comes in TAURI_SIGNING_PRIVATE_KEY_PATH, its password in TAURI_SIGNING_PRIVATE_KEY_PASSWORD.
sign_update() {
  # A key in the environment would clash with the path.
  env -u TAURI_SIGNING_PRIVATE_KEY "$3" signer sign --app-version "$2" "$1" </dev/null >/dev/null
}

# The ID of the key that the content of a .pub or a .sig file names.
key_id() { base64 -D <<<"$1" | sed -n 2p | base64 -D | head -c 10 | tail -c 8 | od -An -tx1; }

# signed_by <sig file> <public key>
signed_by() {
  local signature public
  signature=$(key_id "$(cat "$1")") && public=$(key_id "$2") || return 1
  [ -n "$signature" ] && [ "$signature" = "$public" ]
}

# write_feed <version> <notes file> <sig file> <address of the archive> <out>
write_feed() {
  jq -n --arg version "$1" --rawfile notes "$2" --arg date "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
    --rawfile signature "$3" --arg url "$4" \
    '{version: $version, notes: $notes, pub_date: $date, platforms: {"darwin-aarch64": {signature: $signature, url: $url}}}' >"$5"
}

# throwaway_key <folder> <tauri>: `key` and `key.pub` without a password.
throwaway_key() {
  mkdir -p "$1"
  "$2" signer generate --ci -p '' -w "$1/key" >/dev/null
}

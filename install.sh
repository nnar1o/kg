#!/bin/sh
set -eu

OWNER="nnar1o"
REPO="kg"
BINARIES="kg kg-mcp kg-tui"

install_dir="${KG_INSTALL_DIR:-$HOME/.local/bin}"

fail() {
    echo "error: $*" >&2
    exit 1
}

detect_target() {
    os="$(uname -s)"
    arch="$(uname -m)"

    case "$os/$arch" in
        Linux/x86_64)
            printf '%s\n' "x86_64-unknown-linux-gnu"
            ;;
        Darwin/x86_64)
            printf '%s\n' "x86_64-apple-darwin"
            ;;
        Darwin/arm64|Darwin/aarch64)
            printf '%s\n' "aarch64-apple-darwin"
            ;;
        *)
            return 1
            ;;
    esac
}

sha256_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{print $1}'
    else
        fail "no sha256sum or shasum found; cannot verify downloads"
    fi
}

target="$(detect_target)" || {
    fail "no prebuilt binaries for $(uname -s)/$(uname -m); supported: Linux x86_64, macOS x86_64, macOS arm64"
}

echo "Installing kg ($target) to $install_dir..."

mkdir -p "$install_dir"

tmp_dir="$(mktemp -d)"
trap 'rm -rf "$tmp_dir"' EXIT INT TERM

release_url="https://github.com/$OWNER/$REPO/releases/latest/download"
curl -fsSL "$release_url/checksums.txt" -o "$tmp_dir/checksums.txt" ||
    fail "could not download checksums.txt; refusing to install unverified binaries"

# Phase 1: download and verify every binary before touching the install
# directory, so a failed or interrupted install preserves previous binaries.
for bin in $BINARIES; do
    asset="$bin-$target"
    url="$release_url/$asset"
    echo "Downloading $bin..."
    curl -fsSL "$url" -o "$tmp_dir/$asset" || fail "could not download $asset"

    expected="$(awk -v asset="$asset" '$2 == asset {print $1}' "$tmp_dir/checksums.txt")"
    [ -n "$expected" ] || fail "checksum for $asset not found"

    actual="$(sha256_file "$tmp_dir/$asset")"
    [ "$actual" = "$expected" ] || fail "checksum mismatch for $asset"
done

# Phase 2: all downloads verified; move them into place.
for bin in $BINARIES; do
    asset="$bin-$target"
    mv "$tmp_dir/$asset" "$install_dir/$bin"
    chmod +x "$install_dir/$bin"
done

echo "Done! Add $install_dir to your PATH:"
echo "  export PATH=\"\$HOME/.local/bin:\$PATH\""

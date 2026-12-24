#!/bin/sh
# Installs the latest timeline-tui on macOS or Linux.
# Set TIMELINE_TUI_BIN_DIR to install somewhere other than ~/.local/bin.
set -eu

main() {
    url=https://github.com/vishnuraj21/timeline-tui/releases/latest/download
    bin_dir=${TIMELINE_TUI_BIN_DIR:-$HOME/.local/bin}

    case $(uname -m) in
        arm64 | aarch64) arch=aarch64 ;;
        x86_64 | amd64) arch=x86_64 ;;
        *) fail "there is no build for $(uname -m) processors" ;;
    esac
    case $(uname -s) in
        Darwin)
            # Asks about the Mac itself, since a terminal under Rosetta says x86_64.
            if [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" != 1 ]; then
                fail "there is no build for Intel Macs, but the README explains how to build it"
            fi
            target=aarch64-apple-darwin
            ;;
        Linux) target=$arch-unknown-linux-musl ;;
        *) fail "there is no build for $(uname -s)" ;;
    esac
    archive=timeline-tui-$target.tar.gz

    dir=$(mktemp -d)
    trap 'rm -rf "$dir"' EXIT
    echo "Downloading $archive"
    curl -fsSL "$url/$archive" -o "$dir/$archive" || fail "the download failed"
    curl -fsSL "$url/SHA256SUMS" -o "$dir/SHA256SUMS" || fail "the download failed"

    expected=$(awk -v name="$archive" '$2 == name { print $1 }' "$dir/SHA256SUMS")
    if command -v sha256sum >/dev/null; then
        actual=$(sha256sum "$dir/$archive" | cut -d ' ' -f 1)
    else
        actual=$(shasum -a 256 "$dir/$archive" | cut -d ' ' -f 1)
    fi
    if [ -z "$expected" ] || [ "$expected" != "$actual" ]; then
        fail "the download is damaged (its checksum doesn't match)"
    fi

    tar -xzf "$dir/$archive" -C "$dir"
    mkdir -p "$bin_dir"
    # Moved into place, since overwriting a running program can fail.
    cp "$dir/timeline-tui" "$bin_dir/.timeline-tui.new"
    chmod 755 "$bin_dir/.timeline-tui.new"
    mv -f "$bin_dir/.timeline-tui.new" "$bin_dir/timeline-tui"
    echo "Installed $bin_dir/timeline-tui"

    case ":$PATH:" in
        *":$bin_dir:"*) echo "Start it with: timeline-tui" ;;
        *)
            echo "To start it as timeline-tui, add this line to your shell's startup file"
            echo "(such as ~/.zshrc or ~/.bashrc) and open a new terminal:"
            echo "  export PATH=\"$bin_dir:\$PATH\""
            ;;
    esac
}

fail() {
    echo "Could not install timeline-tui: $1" >&2
    exit 1
}

# Called last, so a partly downloaded script does nothing.
main

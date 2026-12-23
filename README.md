# timeline-tui

Plan and track weekly tasks in the terminal. The companion to the Timeline web app.

## Install

macOS and Linux:

```
curl -fsSL https://raw.githubusercontent.com/vishnuraj21/timeline-tui/main/install.sh | sh
```

Windows, in PowerShell:

```
irm https://raw.githubusercontent.com/vishnuraj21/timeline-tui/main/install.ps1 | iex
```

Then start it with `timeline-tui`. On Windows, use Windows Terminal. Run the same command again to update.

Press `?` in the app for all keys. The window must be at least 70 by 22; 110 columns or more also shows the menu.

## Your data

Every change is saved right away, one JSON file per timeline:

- macOS: `~/Library/Application Support/timeline-tui`
- Linux: `~/.local/share/timeline-tui`
- Windows: `%APPDATA%\timeline-tui`

Set `TIMELINE_TUI_DIR` to use another folder.

Press `i` to import and `o` to export CSV. The format is the web app's, so timelines can move both ways.

## Build from source

Needs Rust 1.88 or newer, from <https://rustup.rs>. On Windows, Rust also needs the Visual Studio C++ Build Tools, which its installer offers to set up.

```
cargo run --release
```

To install it as a `timeline-tui` command, run `cargo install --path .`

## Release

Set the new `version` in `Cargo.toml`, run `cargo build` to update `Cargo.lock`, and commit both. Then push a matching tag:

```
git tag v0.1.0
git push origin main v0.1.0
```

GitHub tests and builds the app, then publishes the release.

## License

[MIT](LICENSE)

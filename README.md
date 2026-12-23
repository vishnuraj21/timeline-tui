# timeline-tui

Plan and track weekly tasks in the terminal. The companion to the Timeline web app.

## Run

Needs Rust 1.88 or newer, from <https://rustup.rs>.

```
cargo run --release
```

On Windows, use Windows Terminal. Rust there also needs the Visual Studio C++ Build Tools, which its installer offers to set up.

To install it as a `timeline-tui` command, run `cargo install --path .`

Press `?` in the app for all keys. The window must be at least 70 by 22; 110 columns or more also shows the menu.

## Your data

Every change is saved right away, one JSON file per timeline:

- macOS: `~/Library/Application Support/timeline-tui`
- Linux: `~/.local/share/timeline-tui`
- Windows: `%APPDATA%\timeline-tui`

Set `TIMELINE_TUI_DIR` to use another folder.

Press `i` to import and `o` to export CSV. The format is the web app's, so timelines can move both ways.
# timeline-tui

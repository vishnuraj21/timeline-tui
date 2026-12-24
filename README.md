# timeline-tui

Plan and track weekly tasks in the terminal.

## Install

Linux:

```
curl -fsSL https://raw.githubusercontent.com/vishnuraj21/timeline-tui/main/install.sh | sh
```

Windows, in PowerShell:

```
irm https://raw.githubusercontent.com/vishnuraj21/timeline-tui/main/install.ps1 | iex
```

macOS, with Rust from <https://rustup.rs>:

```
cargo install --locked --git https://github.com/vishnuraj21/timeline-tui
```

Then start it with `timeline-tui`. On Windows, use Windows Terminal, or open Timeline from the Start menu. Run the same command again to update.

Press `?` in the app for all keys, and `c` to switch between dark and light colors. The window must be at least 70 by 22; 110 columns or more also shows the menu.

## Tasks

A week can have several tasks, each with its own status. Press `a` to add one, or `Enter` while writing one to start the next. The up and down arrows select a task, and `s` changes its status. To remove a task, clear its text.

Press `y` to clone a timeline. The new one gets the same start and end dates, vacation and on-call days, and you enter its deadline.

## Icons

Ghostty and WezTerm have the icons for vacation, on call and the deadline built in. In other terminals, simpler ones are used. To get the full icons there:

1. Install a [Nerd Font](https://www.nerdfonts.com/font-downloads), such as JetBrainsMono Nerd Font, and select it in the terminal's settings.
2. Set `TIMELINE_TUI_ICONS` to `nerd` and open a new terminal. In Windows, run `setx TIMELINE_TUI_ICONS nerd`. Elsewhere, add `export TIMELINE_TUI_ICONS=nerd` to your shell's startup file.

Set it to `plain` for the simpler icons everywhere.

## Your data

Every change is saved right away, one JSON file per timeline:

- macOS: `~/Library/Application Support/timeline-tui`
- Linux: `~/.local/share/timeline-tui`
- Windows: `%APPDATA%\timeline-tui`

Set `TIMELINE_TUI_DIR` to use another folder.

Press `i` to import and `o` to export CSV.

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

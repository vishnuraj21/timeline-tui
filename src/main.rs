mod app;
mod csv_io;
mod editor;
mod form;
mod input;
mod model;
mod store;
#[cfg(test)]
mod tests;
mod theme;
mod ui;

use std::{io, time::Duration};

use chrono::Local;
use ratatui::{
    DefaultTerminal,
    crossterm::{
        event::{self, DisableBracketedPaste, EnableBracketedPaste, Event},
        execute,
    },
};

use crate::{app::App, store::Store};

fn main() -> io::Result<()> {
    let dir = Store::default_dir()
        .ok_or_else(|| io::Error::other("No data folder found. Set TIMELINE_TUI_DIR to one."))?;
    let mut app = App::new(Store::open(dir)?, Local::now().date_naive())?;

    let mut terminal = ratatui::init();
    // Only sets pasted text apart from typing, so the app runs fine without it. On
    // Windows such pastes can't be read; `input` recognizes them instead.
    if cfg!(not(windows)) {
        let _ = execute!(io::stdout(), EnableBracketedPaste);
    }
    let result = run(&mut terminal, &mut app);
    if cfg!(not(windows)) {
        let _ = execute!(io::stdout(), DisableBracketedPaste);
    }
    ratatui::restore();
    result
}

fn run(terminal: &mut DefaultTerminal, app: &mut App) -> io::Result<()> {
    while !app.quit {
        app.today = Local::now().date_naive();
        terminal.draw(|frame| ui::draw(frame, app))?;
        // Wakes up now and then so "today" stays right past midnight.
        if !event::poll(Duration::from_secs(30))? {
            continue;
        }
        let mut events = vec![event::read()?];
        while event::poll(Duration::ZERO)? {
            events.push(event::read()?);
        }
        for event in input::normalize(events) {
            match event {
                Event::Key(key) => app.handle_key(key),
                Event::Paste(text) => app.handle_paste(&text),
                _ => {}
            }
            if app.quit {
                break;
            }
        }
    }
    Ok(())
}

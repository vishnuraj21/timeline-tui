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

use std::{
    io::{self, BufWriter, Stdout},
    time::Duration,
};

use chrono::Local;
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    crossterm::{
        event::{self, DisableBracketedPaste, EnableBracketedPaste, Event},
        execute, queue,
        terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate},
    },
};

use crate::{app::App, store::Store};

fn main() -> io::Result<()> {
    let dir = Store::default_dir()
        .ok_or_else(|| io::Error::other("No data folder found. Set TIMELINE_TUI_DIR to one."))?;
    let mut app = App::new(Store::open(dir)?, Local::now().date_naive())?;

    ratatui::init();
    // Only sets pasted text apart from typing, so the app runs fine without it. On
    // Windows such pastes can't be read; `input` recognizes them instead.
    if cfg!(not(windows)) {
        let _ = execute!(io::stdout(), EnableBracketedPaste);
    }
    let result = run(&mut app);
    if cfg!(not(windows)) {
        let _ = execute!(io::stdout(), DisableBracketedPaste);
    }
    ratatui::restore();
    result
}

fn run(app: &mut App) -> io::Result<()> {
    // Holds a whole frame, so the terminal gets it at once rather than in pieces.
    let output = BufWriter::with_capacity(256 * 1024, io::stdout());
    let mut terminal = Terminal::new(CrosstermBackend::new(output))?;
    while !app.quit {
        app.today = Local::now().date_naive();
        draw(&mut terminal, app)?;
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

/// Terminals that know synchronized updates show the frame only once it is complete.
/// Others ignore them.
fn draw(
    terminal: &mut Terminal<CrosstermBackend<BufWriter<Stdout>>>,
    app: &mut App,
) -> io::Result<()> {
    queue!(terminal.backend_mut(), BeginSynchronizedUpdate)?;
    terminal.draw(|frame| ui::draw(frame, app))?;
    execute!(terminal.backend_mut(), EndSynchronizedUpdate)
}

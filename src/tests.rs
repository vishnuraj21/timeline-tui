//! Drives the whole app with key presses and reads the drawn screen.

use std::{fs, path::PathBuf};

use ratatui::{
    Terminal,
    backend::TestBackend,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
};

use crate::{
    app::{App, Column, Mode},
    model::{Status, tests::day},
    store::Store,
    ui,
};

struct Harness {
    app: App,
    terminal: Terminal<TestBackend>,
    dir: PathBuf,
}

impl Harness {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("timeline-tui-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut harness = Self {
            app: App::new(Store::open(dir.clone()).unwrap(), day("2026-12-22")).unwrap(),
            terminal: Terminal::new(TestBackend::new(130, 30)).unwrap(),
            dir,
        };
        harness.draw();
        harness
    }

    fn with_timeline(name: &str) -> Self {
        let mut harness = Self::new(name);
        harness.keys("n");
        harness.keys("Launch");
        for date in ["2026-12-14", "2027-01-08", "2027-01-13"] {
            harness.press(KeyCode::Tab);
            harness.app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
            harness.keys(date);
        }
        harness.press(KeyCode::Enter);
        assert!(matches!(harness.app.mode, Mode::Navigate));
        harness
    }

    fn draw(&mut self) {
        self.terminal.draw(|frame| ui::draw(frame, &mut self.app)).unwrap();
    }

    fn press(&mut self, code: KeyCode) {
        self.app.handle_key(code.into());
        self.draw();
    }

    fn keys(&mut self, text: &str) {
        text.chars().for_each(|c| self.press(KeyCode::Char(c)));
    }

    fn screen(&self) -> String {
        let buffer = self.terminal.backend().buffer();
        let width = usize::from(buffer.area.width);
        let lines = buffer.content.chunks(width);
        lines.map(|line| line.iter().map(|c| c.symbol()).collect::<String>() + "\n").collect()
    }

    fn date(&self) -> String {
        self.app.rows[self.app.row].date.to_string()
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn creates_edits_and_reloads() {
    let mut h = Harness::with_timeline("edit");
    let screen = h.screen();
    for text in ["Launch", "16 days", "4 buffer days", "Tue, 22nd Dec"] {
        assert!(screen.contains(text), "missing {text} in\n{screen}");
    }

    h.keys("wShip it");
    h.press(KeyCode::Esc);
    h.keys("sss");
    assert!(h.screen().contains("✓ Done"));
    h.keys("lquit is typed, not run");
    assert!(!h.app.quit);

    let reloaded = App::new(Store::open(h.dir.clone()).unwrap(), day("2026-12-22")).unwrap();
    assert_eq!(reloaded.timelines, h.app.timelines);
    let task = &reloaded.timelines[0].tasks[&day("2026-12-21")];
    assert_eq!((task.text.as_str(), task.status), ("Ship it", Status::Done));
    assert!(task.done_at.is_some());
}

#[test]
fn moves_around() {
    let mut h = Harness::with_timeline("move");
    assert_eq!(h.date(), "2026-12-22");
    h.keys("j");
    assert_eq!(h.date(), "2026-12-28");
    h.keys("kk");
    assert_eq!(h.date(), "2026-12-14");
    // The task column moves by block: week, Saturday, Sunday, week.
    h.press(KeyCode::Down);
    assert_eq!(h.date(), "2026-12-19");
    h.press(KeyCode::Up);
    assert_eq!(h.date(), "2026-12-14");
    h.keys("d");
    assert_eq!(h.date(), "2027-01-13");
    // Tab visits a merged task once, and Shift+Tab goes back the same way.
    h.keys("t");
    h.press(KeyCode::Home);
    let mut visited = Vec::new();
    for _ in 0..12 {
        visited.push((h.app.row, h.app.column));
        h.press(KeyCode::Tab);
    }
    assert_eq!(visited.iter().filter(|(_, column)| *column == Column::Task).count(), 2);
    for cell in visited.iter().rev() {
        h.press(KeyCode::BackTab);
        assert_eq!((h.app.row, h.app.column), *cell);
    }
}

#[test]
fn exports_imports_and_deletes() {
    let mut h = Harness::with_timeline("files");
    h.keys("lnote");
    h.press(KeyCode::Esc);
    let path = h.dir.join("Copy.csv");
    for (key, expected) in [("o", 1), ("i", 2)] {
        h.keys(key);
        h.app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        h.app.handle_paste(path.to_str().unwrap());
        h.press(KeyCode::Enter);
        assert_eq!(h.app.timelines.len(), expected);
    }
    assert_eq!(h.app.timelines[1].notes, h.app.timelines[0].notes);
    assert_eq!(h.app.current().unwrap().details.name, "Copy");

    h.keys("xn");
    assert_eq!(h.app.timelines.len(), 2);
    h.keys("xyxy");
    assert!(h.screen().contains("No timelines yet"));
    // Nothing here should fail without a timeline.
    h.keys("tdjklws[]exo");
    h.press(KeyCode::Down);
}

#[test]
fn column_lines_have_no_gaps() {
    let mut h = Harness::with_timeline("lines");
    for keys in ["", "j", "l", "d"] {
        h.keys(keys);
        let screen = h.screen();
        // From the headings to the line above the footer.
        let lines: Vec<Vec<char>> = screen.lines().map(|line| line.chars().collect()).collect();
        let columns: Vec<usize> = (0..130).filter(|x| lines[1][*x] == '│').collect();
        assert_eq!(columns.len(), 4);
        for (y, line) in lines.iter().enumerate().take(29).skip(1) {
            for x in &columns {
                assert_eq!(line[*x], '│', "gap at {x}, {y} after {keys:?} in\n{screen}");
            }
        }
    }
}

#[test]
fn draws_at_any_size() {
    let mut h = Harness::with_timeline("sizes");
    h.keys("wA long task that has to wrap over quite a few lines in a narrow window");
    for (width, height) in [(200, 60), (130, 30), (80, 24), (70, 22), (30, 5), (1, 1)] {
        h.terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        for key in ["", "m", "m", "?"] {
            h.press(KeyCode::Esc);
            h.keys(key);
        }
        h.press(KeyCode::Esc);
        for key in ["n", "e", "i", "o", "x"] {
            h.keys(key);
            h.press(KeyCode::Esc);
        }
    }
}

//! Drives the whole app with key presses and reads the drawn screen.

use std::{fs, path::PathBuf};

use ratatui::{
    Terminal,
    backend::TestBackend,
    buffer::Cell,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    style::{Color, Modifier},
};
use unicode_width::UnicodeWidthStr;

use crate::{
    app::{App, Column, HAS_DISTRACTION, Mode},
    model::{Details, Status, Task, tests::day},
    store::Store,
    theme::DONE,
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
        let text = |line: &[Cell]| {
            let mut text = String::new();
            let mut x = 0;
            while x < line.len() {
                let symbol = line[x].symbol();
                text += symbol;
                // A wide character covers its second column, whatever was there before.
                let columns = symbol.width().max(1);
                text += &" ".repeat(columns - 1);
                x += columns;
            }
            text + "\n"
        };
        lines.map(text).collect()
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
    for text in ["Launch", "15 days", "4 buffer days", "Tue, 22nd Dec"] {
        assert!(screen.contains(text), "missing {text} in\n{screen}");
    }

    h.keys("wShip it");
    h.press(KeyCode::Esc);
    h.keys("sss");
    assert!(h.screen().contains("✓ Done"));
    // Bold and green, also while selected.
    let buffer = h.terminal.backend().buffer();
    let check = buffer.content.iter().find(|cell| cell.symbol() == "✓").unwrap();
    assert_eq!(check.fg, *DONE);
    assert!(check.modifier.contains(Modifier::BOLD));
    h.keys("lquit is typed, not run");
    assert!(!h.app.quit);

    let reloaded = App::new(Store::open(h.dir.clone()).unwrap(), day("2026-12-22")).unwrap();
    assert_eq!(reloaded.timelines, h.app.timelines);
    let task = &reloaded.timelines[0].tasks[&day("2026-12-21")][0];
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
    // From the first week's tasks to the ones of its Saturday.
    for _ in 0..if HAS_DISTRACTION { 12 } else { 7 } {
        visited.push((h.app.row, h.app.column));
        h.press(KeyCode::Tab);
    }
    assert_eq!(visited.iter().filter(|(_, column)| *column == Column::Task).count(), 2);
    for cell in visited.iter().rev() {
        h.press(KeyCode::BackTab);
        assert_eq!((h.app.row, h.app.column), *cell);
    }
    h.press(KeyCode::Right);
    h.press(KeyCode::Right);
    assert_eq!(h.app.column == Column::Distraction, HAS_DISTRACTION);
}

#[test]
fn keeps_several_tasks_a_week() {
    let mut h = Harness::with_timeline("tasks");
    let tasks = |h: &Harness| -> Vec<(String, Status)> {
        let tasks = h.app.timelines[0].tasks.get(&day("2026-12-21"));
        tasks.into_iter().flatten().map(|task| (task.text.clone(), task.status)).collect()
    };
    let list = |entries: &[(&str, Status)]| -> Vec<(String, Status)> {
        entries.iter().map(|(text, status)| (text.to_string(), *status)).collect()
    };
    use Status::*;

    // Enter goes on to the next task, and out of an empty one.
    h.keys("wOne");
    h.press(KeyCode::Enter);
    h.keys("Two");
    h.press(KeyCode::Enter);
    h.press(KeyCode::Enter);
    assert!(matches!(h.app.mode, Mode::Navigate));
    assert_eq!(tasks(&h), list(&[("One", ToDo), ("Two", ToDo)]));

    // The status belongs to the selected task.
    assert_eq!(h.app.task, 1);
    h.keys("sss");
    h.press(KeyCode::Up);
    h.keys("s");
    assert_eq!(tasks(&h), list(&[("One", InProgress), ("Two", Done)]));
    let screen = h.screen();
    assert!(screen.contains("◐ In progress") && screen.contains("✓ Done"), "{screen}");

    // Adding from any column, and between two others.
    h.press(KeyCode::Right);
    h.keys("aThree");
    h.press(KeyCode::Esc);
    h.press(KeyCode::Up);
    h.press(KeyCode::Up);
    h.press(KeyCode::Enter);
    h.press(KeyCode::Enter);
    h.keys("Between");
    h.press(KeyCode::Esc);
    let four = [("One", InProgress), ("Between", ToDo), ("Two", Done), ("Three", ToDo)];
    assert_eq!(tasks(&h), list(&four));

    // Up and down pass through each task, then on to the next week.
    h.press(KeyCode::Down);
    h.press(KeyCode::Down);
    assert_eq!((h.date().as_str(), h.app.task), ("2026-12-22", 3));
    h.press(KeyCode::Down);
    assert_eq!((h.date().as_str(), h.app.task), ("2026-12-26", 0));
    h.press(KeyCode::Up);
    assert_eq!((h.date().as_str(), h.app.task), ("2026-12-21", 3));

    // A cleared task goes away, and moving on lands on the one after it.
    h.press(KeyCode::Up);
    h.press(KeyCode::Up);
    h.press(KeyCode::Enter);
    h.app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    h.press(KeyCode::Down);
    assert_eq!(h.app.cell_text(h.app.row, Column::Task), "Two");
    h.press(KeyCode::Esc);
    let three = [("One", InProgress), ("Two", Done), ("Three", ToDo)];
    assert_eq!(tasks(&h), list(&three));

    // "w" opens the first task still to do, and an unused new one leaves no trace.
    h.keys("w");
    assert_eq!(h.app.task, 0);
    h.press(KeyCode::Esc);
    h.keys("a");
    h.press(KeyCode::Tab);
    h.press(KeyCode::Esc);
    assert_eq!(tasks(&h), list(&three));

    let reloaded = App::new(Store::open(h.dir.clone()).unwrap(), day("2026-12-22")).unwrap();
    assert_eq!(reloaded.timelines, h.app.timelines);
}

#[test]
fn reads_files_with_one_task_a_week() {
    let mut h = Harness::with_timeline("old");
    h.keys("wOld");
    h.press(KeyCode::Esc);
    let path = h.dir.join(format!("{}.json", h.app.timelines[0].id));
    let mut file: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let task = file["tasks"]["2026-12-21"][0].take();
    assert_eq!(task["text"], "Old");
    file["tasks"]["2026-12-21"] = task;
    fs::write(&path, file.to_string()).unwrap();
    let reloaded = App::new(Store::open(h.dir.clone()).unwrap(), day("2026-12-22")).unwrap();
    assert_eq!(reloaded.timelines, h.app.timelines);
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
    h.keys("tdjklwsa[]exoy");
    h.press(KeyCode::Down);
}

#[test]
fn clones_the_dates_but_not_the_content() {
    let mut h = Harness::with_timeline("clone");
    h.keys("wTask");
    h.press(KeyCode::Esc);
    h.keys("lNote");
    h.press(KeyCode::Esc);
    let details = &mut h.app.timelines[0].details;
    details.vacation.insert(day("2026-12-24"));
    details.on_call.insert(day("2026-12-28"));

    h.keys("y");
    assert!(h.screen().contains("Clone timeline"));
    // The deadline has to be entered.
    h.press(KeyCode::Enter);
    assert_eq!(h.app.timelines.len(), 1);
    h.keys("2027-01-20");
    h.press(KeyCode::Enter);

    let [original, clone] = &h.app.timelines[..] else { panic!() };
    let expected = Details {
        name: "Launch copy".into(),
        deadline: day("2027-01-20"),
        ..original.details.clone()
    };
    assert_eq!(clone.details, expected);
    assert!(clone.tasks.is_empty() && clone.notes.is_empty());
    assert!(!original.tasks.is_empty() && !original.notes.is_empty());
    assert_ne!(clone.id, original.id);
    assert_eq!(h.app.selected, 1);
}

#[test]
fn marks_have_room_beside_the_date() {
    let mut h = Harness::with_timeline("marks");
    let deadline = day("2027-01-13");
    for (vacation, on_call) in [(false, false), (true, false), (true, true)] {
        let details = &mut h.app.timelines[0].details;
        details.vacation.extend(vacation.then_some(deadline));
        details.on_call.extend(on_call.then_some(deadline));
        h.keys("d");
        let screen = h.screen();
        let mut cells = screen.lines().flat_map(|line| line.split('│'));
        let is_day = |cell: &&str| cell.contains("Wed, 13th Jan") && !cell.contains("Due");
        let cell = cells.find(is_day).unwrap();
        // Every mark has a space on both sides.
        let marks = cell.split_once("Jan").unwrap().1;
        let count = 1 + usize::from(vacation) + usize::from(on_call);
        assert_eq!(marks.split_whitespace().count(), count, "{cell:?}");
        assert!(marks.split_whitespace().all(|mark| mark.width() <= 2), "{cell:?}");
        assert!(marks.starts_with(' ') && marks.ends_with("  "), "{cell:?}");
    }
}

#[test]
fn graphs_the_planned_work() {
    let mut h = Harness::with_timeline("graph");
    h.keys("g");
    assert!(h.screen().contains("No tasks yet"));
    h.press(KeyCode::Esc);

    // Three tasks this week and one on its Saturday, one of them done.
    let task = |text: &str| Task { text: text.into(), ..Task::default() };
    let tasks = &mut h.app.timelines[0].tasks;
    tasks.insert(day("2026-12-21"), vec![task("a"), task("b"), task("c")]);
    tasks.insert(day("2026-12-26"), vec![task("d")]);
    tasks.insert(day("2027-01-04"), vec![task("e"), task(" ")]);
    // The one of a later week was done last week, before the others.
    let done_at = |date: &str| Some(format!("{date}T12:00:00Z").parse().unwrap());
    tasks.get_mut(&day("2027-01-04")).unwrap()[0] =
        Task { status: Status::Done, done_at: done_at("2026-12-16"), ..task("e") };
    tasks.get_mut(&day("2026-12-26")).unwrap()[0] =
        Task { status: Status::Done, done_at: done_at("2026-12-22"), ..task("d") };
    let progress = |h: &Harness, today: &str| -> (Vec<_>, Vec<_>) {
        let weeks = h.app.timelines[0].progress(day(today));
        weeks.iter().map(|week| (week.planned, week.completed)).unzip()
    };
    let planned = vec![0, 4, 4, 5, 5];
    // The completed line ends this week.
    let completed = vec![Some(1), Some(2), None, None, None];
    assert_eq!(progress(&h, "2026-12-22"), (planned.clone(), completed));
    let completed = vec![Some(1), Some(2), Some(2), Some(2), Some(2)];
    assert_eq!(progress(&h, "2027-03-01"), (planned.clone(), completed));

    // Nothing is completed before the start, and tasks done then count from the first week.
    let completed = vec![Some(2), None, None, None, None];
    assert_eq!(progress(&h, "2026-12-01"), (planned, completed));

    h.keys("g");
    let screen = h.screen();
    for text in ["Planned 5 hours", "Completed 2 hours", "●", "◆", "51", "52", "53"] {
        assert!(screen.contains(text), "missing {text} in\n{screen}");
    }
    h.keys("g");
    assert!(matches!(h.app.mode, Mode::Navigate));

    // The longest timeline, in every size from the smallest window up.
    h.app.timelines[0].details.deadline = day("2029-12-10");
    h.app.mode = Mode::Graph;
    for (width, height) in [(70, 22), (90, 24), (130, 30), (250, 80)] {
        h.terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        for tasks in [1, 9, 130] {
            h.app.timelines[0].tasks.insert(day("2026-12-14"), vec![task("x"); tasks]);
            h.draw();
        }
    }
}

#[test]
fn wide_characters_keep_the_background() {
    let mut h = Harness::with_timeline("wide");
    let details = &mut h.app.timelines[0].details;
    details.vacation.extend([day("2026-12-24"), day("2027-01-13")]);
    h.keys("w日本 ☀\u{fe0f} trip");
    for code in [KeyCode::Null, KeyCode::Esc, KeyCode::End] {
        h.press(code);
        let buffer = h.terminal.backend().buffer();
        for (index, cell) in buffer.content.iter().enumerate() {
            let at = buffer.pos_of(index);
            assert!(cell.bg != Color::Reset && cell.fg != Color::Reset, "{at:?} {cell:?}");
        }
    }
}

#[test]
fn switches_and_remembers_the_theme() {
    let mut h = Harness::with_timeline("theme");
    let background = |h: &Harness| h.terminal.backend().buffer()[(129, 20)].bg;
    let dark = background(&h);
    h.keys("c");
    assert_ne!(background(&h), dark);
    let reopened = App::new(Store::open(h.dir.clone()).unwrap(), day("2026-12-22")).unwrap();
    assert!(reopened.light && reopened.message.is_none());
    h.keys("c");
    assert_eq!(background(&h), dark);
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
        assert_eq!(columns.len(), 3 + usize::from(HAS_DISTRACTION));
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
    for _ in 0..12 {
        h.press(KeyCode::Enter);
        h.keys("Another task in the same week");
    }
    for (width, height) in [(200, 60), (130, 30), (80, 24), (70, 22), (30, 5), (1, 1)] {
        h.terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        for key in ["", "m", "m", "?"] {
            h.press(KeyCode::Esc);
            h.keys(key);
        }
        h.press(KeyCode::Esc);
        for key in ["n", "e", "y", "i", "o", "x"] {
            h.keys(key);
            h.press(KeyCode::Esc);
        }
    }
}

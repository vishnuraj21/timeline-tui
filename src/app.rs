//! Application state and what each key does.

use std::{fs, ops::Range, path::PathBuf};

use chrono::{NaiveDate, Utc};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::{
    csv_io,
    editor::{Editor, line_count},
    form::{Form, Outcome},
    model::{Details, Notes, Row, Status, Task, Timeline, block_key, build_rows},
    store::Store,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Task,
    LearnLog,
    Distraction,
}

/// Whether the table has the last column. Without it, notes saved there are kept but not
/// shown.
pub const HAS_DISTRACTION: bool = false;

const LAST_COLUMN: Column = if HAS_DISTRACTION { Column::Distraction } else { Column::LearnLog };

/// Height of the padding between days, shared by the one above and the one below.
pub const PADDING: usize = 1;

/// Text widths of the editable columns, set by the last draw.
#[derive(Clone, Copy, Default)]
pub struct TextWidths {
    pub task: usize,
    pub learn_log: usize,
    pub distraction: usize,
}

impl TextWidths {
    pub fn of(self, column: Column) -> usize {
        match column {
            Column::Task => self.task,
            Column::LearnLog => self.learn_log,
            Column::Distraction => self.distraction,
        }
    }
}

pub enum PromptKind {
    Import,
    Export,
}

pub struct Prompt {
    pub kind: PromptKind,
    pub path: Editor,
    pub error: Option<String>,
    /// Existing file the user was warned about; Enter again replaces it.
    overwrite: Option<PathBuf>,
}

pub enum Mode {
    Navigate,
    Edit(Editor),
    Form(Box<Form>),
    Prompt(Prompt),
    ConfirmDelete,
    Help,
    Graph,
}

pub struct App {
    store: Store,
    pub today: NaiveDate,
    pub timelines: Vec<Timeline>,
    pub selected: usize,
    /// Days of the selected timeline.
    pub rows: Vec<Row>,
    pub row: usize,
    /// Which of the week's tasks is selected.
    pub task: usize,
    pub column: Column,
    pub mode: Mode,
    /// `None` until toggled: the menu then shows only where there is room.
    pub menu_open: Option<bool>,
    pub message: Option<String>,
    pub quit: bool,
    /// Whether the light theme is on.
    pub light: bool,

    // Set while drawing, and needed to move by wrapped line and to scroll.
    pub widths: TextWidths,
    pub scroll: usize,
    pub center: bool,
    pub menu_visible: bool,
}

impl App {
    pub fn new(store: Store, today: NaiveDate) -> std::io::Result<Self> {
        let (timelines, unreadable) = store.load()?;
        let message =
            (!unreadable.is_empty()).then(|| format!("Could not read {}", unreadable.join(", ")));
        let mut app = Self {
            light: store.is_light(),
            store,
            today,
            timelines,
            selected: 0,
            rows: Vec::new(),
            row: 0,
            task: 0,
            column: Column::Task,
            mode: Mode::Navigate,
            menu_open: None,
            message,
            quit: false,
            widths: TextWidths::default(),
            scroll: 0,
            center: false,
            menu_visible: false,
        };
        app.open(0);
        Ok(app)
    }

    pub fn current(&self) -> Option<&Timeline> {
        self.timelines.get(self.selected)
    }

    /// Shows a timeline with the cursor on today, or on its first day.
    fn open(&mut self, index: usize) {
        self.selected = index.min(self.timelines.len().saturating_sub(1));
        self.rows = self.current().map(|t| build_rows(&t.details)).unwrap_or_default();
        self.row = self.row_of(self.today).unwrap_or(0);
        self.task = 0;
        self.scroll = 0;
        self.center = true;
    }

    fn row_of(&self, date: NaiveDate) -> Option<usize> {
        self.rows.iter().position(|row| row.date == date)
    }

    fn save(&mut self) {
        if let Some(timeline) = self.timelines.get(self.selected)
            && let Err(error) = self.store.save(timeline)
        {
            self.message = Some(format!("Your latest change could not be saved: {error}"));
        }
    }

    // Cells

    /// The text of a cell, which for tasks is that of the selected one.
    pub fn cell_text(&self, row: usize, column: Column) -> &str {
        let (Some(timeline), Some(row)) = (self.current(), self.rows.get(row)) else { return "" };
        let notes = timeline.notes.get(&row.date);
        match column {
            Column::Task => {
                let tasks = timeline.tasks.get(&row.block);
                tasks.and_then(|tasks| tasks.get(self.task)).map_or("", |task| &task.text)
            }
            Column::LearnLog => notes.map_or("", |notes| &notes.learn_log),
            Column::Distraction => notes.map_or("", |notes| &notes.distraction),
        }
    }

    /// The tasks of a day's week. One may be blank while it is being written.
    pub fn tasks(&self, row: usize) -> &[Task] {
        let tasks = || self.current()?.tasks.get(&self.rows.get(row)?.block);
        tasks().map_or(&[], Vec::as_slice)
    }

    /// The lines each of a week's tasks takes, counted from the top of the cell: its
    /// text, then its status once there is any text. A blank line separates them.
    pub fn task_lines(&self, row: usize) -> Vec<Range<usize>> {
        let mut start = 0;
        let lines = self.tasks(row).iter().map(|task| {
            let height = line_count(&task.text, self.widths.task) + usize::from(!task.is_blank());
            let lines = start..start + height;
            start = lines.end + 1;
            lines
        });
        lines.collect()
    }

    fn set_cell_text(&mut self, text: String) {
        let Some(Row { date, block, .. }) = self.rows.get(self.row).cloned() else { return };
        let Some(timeline) = self.timelines.get_mut(self.selected) else { return };
        match self.column {
            Column::Task => {
                let tasks = timeline.tasks.entry(block).or_default();
                match tasks.get_mut(self.task) {
                    Some(task) => task.text = text,
                    None => tasks.push(Task { text, ..Task::default() }),
                }
            }
            Column::LearnLog => notes_for(timeline, date).learn_log = text,
            Column::Distraction => notes_for(timeline, date).distraction = text,
        }
        self.save();
    }

    /// Height of every row: tall enough for its notes, with the last day of a
    /// block stretched when the tasks need more lines.
    pub fn row_heights(&self) -> Vec<usize> {
        let lines = |row, column| line_count(self.cell_text(row, column), self.widths.of(column));
        let mut heights: Vec<usize> = (0..self.rows.len())
            .map(|row| lines(row, Column::LearnLog).max(lines(row, LAST_COLUMN)) + PADDING)
            .collect();
        for last in 0..self.rows.len() {
            let start = self.rows[last].block_start;
            if self.rows.get(last + 1).is_some_and(|next| next.block_start == start) {
                continue;
            }
            let needed = self.task_lines(last).last().map_or(1, |lines| lines.end) + PADDING;
            let height: usize = heights[start..=last].iter().sum();
            heights[last] += needed.saturating_sub(height);
        }
        heights
    }

    // Keys

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.quit = true;
            return;
        }
        self.message = None;
        match &mut self.mode {
            Mode::Navigate => self.navigate(key),
            Mode::Edit(_) => self.edit(key),
            Mode::Form(form) => match form.handle_key(key) {
                Outcome::Open => {}
                Outcome::Cancel => self.mode = Mode::Navigate,
                Outcome::Submit(details) => {
                    let editing = form.editing;
                    self.mode = Mode::Navigate;
                    self.submit_form(details, editing);
                }
            },
            Mode::Prompt(_) => self.handle_prompt_key(key),
            Mode::ConfirmDelete => {
                self.mode = Mode::Navigate;
                if key.code == KeyCode::Char('y') {
                    self.delete();
                }
            }
            Mode::Graph => {
                if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('g' | 'q')) {
                    self.mode = Mode::Navigate;
                }
            }
            Mode::Help => {
                if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('?' | 'q')) {
                    self.mode = Mode::Navigate;
                }
            }
        }
    }

    pub fn handle_paste(&mut self, text: &str) {
        match &mut self.mode {
            Mode::Edit(editor) => {
                editor.insert(text);
                let text = editor.text();
                self.set_cell_text(text);
            }
            Mode::Form(form) => form.paste(text),
            Mode::Prompt(prompt) => prompt.path.insert(&text.replace(['\n', '\r'], "")),
            _ => {}
        }
    }

    fn navigate(&mut self, key: KeyEvent) {
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return;
        }
        // Letters work with Caps Lock on too.
        let code = match key.code {
            KeyCode::Char(c) => KeyCode::Char(c.to_ascii_lowercase()),
            code => code,
        };
        match code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('?') => self.mode = Mode::Help,
            KeyCode::Char('n') => self.mode = Mode::Form(Box::new(Form::create(self.today))),
            KeyCode::Char('i') => {
                self.mode = Mode::Prompt(Prompt {
                    kind: PromptKind::Import,
                    path: Editor::default(),
                    error: None,
                    overwrite: None,
                });
            }
            KeyCode::Char('c') => {
                self.light = !self.light;
                if let Err(error) = self.store.set_light(self.light) {
                    self.message = Some(format!("The theme could not be saved: {error}"));
                }
            }
            KeyCode::Char('m') => self.menu_open = Some(!self.menu_visible),
            _ if self.current().is_none() => {}
            KeyCode::Up => {
                self.move_vertical(false);
            }
            KeyCode::Down => {
                self.move_vertical(true);
            }
            KeyCode::Left => {
                self.column = match self.column {
                    Column::Distraction => Column::LearnLog,
                    _ => Column::Task,
                };
            }
            KeyCode::Right => {
                self.column = match self.column {
                    Column::Task => Column::LearnLog,
                    _ => LAST_COLUMN,
                };
            }
            KeyCode::Tab => self.move_cell(true),
            KeyCode::BackTab => self.move_cell(false),
            KeyCode::Home => self.go_to(0),
            KeyCode::End => self.go_to(self.rows.len() - 1),
            KeyCode::Char('j') | KeyCode::PageDown => self.move_week(true),
            KeyCode::Char('k') | KeyCode::PageUp => self.move_week(false),
            KeyCode::Enter => self.start_editing(false),
            KeyCode::Char('t') => {
                self.jump(self.today, "Today");
            }
            KeyCode::Char('d') => {
                let deadline = self.timelines[self.selected].details.deadline;
                self.jump(deadline, "The deadline");
            }
            KeyCode::Char('l') => self.edit_today(Column::LearnLog),
            KeyCode::Char('w') => self.edit_today(Column::Task),
            KeyCode::Char('s') => self.cycle_status(),
            KeyCode::Char('a') => {
                self.column = Column::Task;
                self.add_task(self.tasks(self.row).len());
            }
            KeyCode::Char('[') if self.selected > 0 => self.open(self.selected - 1),
            KeyCode::Char(']') if self.selected + 1 < self.timelines.len() => {
                self.open(self.selected + 1);
            }
            KeyCode::Char('e') => {
                let details = &self.timelines[self.selected].details;
                self.mode = Mode::Form(Box::new(Form::edit(details, self.today)));
            }
            KeyCode::Char('y') => {
                let details = &self.timelines[self.selected].details;
                self.mode = Mode::Form(Box::new(Form::copy(details, self.today)));
            }
            KeyCode::Char('g') => self.mode = Mode::Graph,
            KeyCode::Char('x') => self.mode = Mode::ConfirmDelete,
            KeyCode::Char('o') => self.prompt_export(),
            _ => {}
        }
    }

    fn edit(&mut self, key: KeyEvent) {
        let width = self.widths.of(self.column);
        let Mode::Edit(editor) = &mut self.mode else { return };
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Navigate;
                self.drop_blank_tasks(self.row);
            }
            KeyCode::Tab | KeyCode::BackTab => {
                let before = self.row;
                self.move_cell(key.code == KeyCode::Tab);
                self.drop_blank_tasks(before);
                self.start_editing(false);
            }
            // Like a list: on to a new task, or out when this one was left empty.
            KeyCode::Enter if self.column == Column::Task => {
                let is_blank = self.cell_text(self.row, Column::Task).trim().is_empty();
                if is_blank {
                    self.mode = Mode::Navigate;
                    self.drop_blank_tasks(self.row);
                } else {
                    self.add_task(self.task + 1);
                }
            }
            KeyCode::Up | KeyCode::Down => {
                let down = key.code == KeyCode::Down;
                let before = self.row;
                if !editor.move_line(down, width) && self.move_vertical(down) {
                    self.drop_blank_tasks(before);
                    self.start_editing(down);
                }
            }
            // The next day, or the next week for tasks.
            KeyCode::Char('n') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                let before = self.row;
                if self.column == Column::Task {
                    self.move_week(true);
                } else {
                    self.move_vertical(true);
                }
                self.drop_blank_tasks(before);
                if self.row == before {
                    self.mode = Mode::Navigate;
                } else {
                    self.start_editing(false);
                }
            }
            code => {
                let used = if code == KeyCode::Enter {
                    editor.insert("\n");
                    true
                } else {
                    editor.handle_key(key)
                };
                let text = editor.text();
                if used && text != self.cell_text(self.row, self.column) {
                    self.set_cell_text(text);
                }
            }
        }
    }

    /// Starts writing a new task at a place in the week's list.
    fn add_task(&mut self, index: usize) {
        let block = self.rows[self.row].block;
        let tasks = self.timelines[self.selected].tasks.entry(block).or_default();
        self.task = index.min(tasks.len());
        tasks.insert(self.task, Task::default());
        self.start_editing(false);
    }

    /// Removes the tasks left empty in a row's week, keeping the same one selected.
    fn drop_blank_tasks(&mut self, row: usize) {
        let block = self.rows[row].block;
        let Some(tasks) = self.timelines[self.selected].tasks.get_mut(&block) else { return };
        let count = tasks.len();
        let blank_before = tasks.iter().take(self.task).filter(|task| task.is_blank()).count();
        tasks.retain(|task| !task.is_blank());
        let left = tasks.len();
        if left == count {
            return;
        }
        if self.rows[self.row].block == block {
            self.task = (self.task - blank_before).min(left.saturating_sub(1));
        }
        if left == 0 {
            self.timelines[self.selected].tasks.remove(&block);
        }
        self.save();
    }

    fn start_editing(&mut self, at_start: bool) {
        let text = self.cell_text(self.row, self.column);
        let editor = if at_start { Editor::at_start(text) } else { Editor::new(text) };
        self.mode = Mode::Edit(editor);
    }

    // Moving

    /// Selects a day, and the first task when that is in another week.
    fn go_to(&mut self, row: usize) {
        if self.rows[row].block_start != self.rows[self.row].block_start {
            self.task = 0;
        }
        self.row = row;
    }

    /// Moves one day, or one task in the task column. Returns false at the edge.
    fn move_vertical(&mut self, down: bool) -> bool {
        if self.column == Column::Task {
            if down && self.task + 1 < self.tasks(self.row).len() {
                self.task += 1;
                return true;
            }
            if !down && self.task > 0 {
                self.task -= 1;
                return true;
            }
        }
        let target = match (self.column, down) {
            (Column::Task, true) => self.next_block(self.row),
            (Column::Task, false) => self.rows[self.row]
                .block_start
                .checked_sub(1)
                .map(|previous| self.rows[previous].block_start),
            (_, true) => Some(self.row + 1).filter(|row| *row < self.rows.len()),
            (_, false) => self.row.checked_sub(1),
        };
        if let Some(target) = target {
            self.go_to(target);
            if self.column == Column::Task && !down {
                self.task = self.tasks(target).len().saturating_sub(1);
            }
        }
        target.is_some()
    }

    fn next_block(&self, row: usize) -> Option<usize> {
        let start = self.rows[row].block_start;
        (row + 1..self.rows.len()).find(|next| self.rows[*next].block_start != start)
    }

    /// Goes to the first day of the next or previous Monday to Friday block.
    fn move_week(&mut self, down: bool) {
        let start = self.rows[self.row].block_start;
        let is_week =
            |row: &usize| self.rows[*row].block_start == *row && !self.rows[*row].is_weekend();
        let target = if down {
            (start + 1..self.rows.len()).find(is_week)
        } else {
            (0..start).rev().find(is_week)
        };
        if let Some(target) = target {
            self.go_to(target);
            self.task = 0;
        }
    }

    /// Goes to the next or previous cell in reading order, counting a merged task once.
    fn move_cell(&mut self, forward: bool) {
        let owns_task = |row: usize| self.rows[row].block_start == row;
        let (row, column) = if forward {
            match self.column {
                Column::Task => (self.rows[self.row].block_start, Column::LearnLog),
                column if column != LAST_COLUMN => (self.row, LAST_COLUMN),
                _ if self.row + 1 == self.rows.len() => return,
                _ if owns_task(self.row + 1) => (self.row + 1, Column::Task),
                _ => (self.row + 1, Column::LearnLog),
            }
        } else {
            match self.column {
                Column::Distraction => (self.row, Column::LearnLog),
                Column::LearnLog if owns_task(self.row) => (self.row, Column::Task),
                Column::LearnLog => (self.row - 1, LAST_COLUMN),
                Column::Task => match self.rows[self.row].block_start.checked_sub(1) {
                    Some(previous) => (previous, LAST_COLUMN),
                    None => return,
                },
            }
        };
        self.go_to(row);
        self.column = column;
    }

    fn jump(&mut self, date: NaiveDate, label: &str) -> bool {
        let row = self.row_of(date);
        match row {
            Some(row) => {
                self.go_to(row);
                self.center = true;
            }
            None => self.message = Some(format!("{label} is outside this timeline.")),
        }
        row.is_some()
    }

    fn edit_today(&mut self, column: Column) {
        if self.jump(self.today, "Today") {
            self.column = column;
            if column == Column::Task {
                let is_open = |task: &Task| task.status != Status::Done;
                self.task = self.tasks(self.row).iter().position(is_open).unwrap_or(0);
            }
            self.start_editing(false);
        }
    }

    // Changing timelines

    fn cycle_status(&mut self) {
        let block = self.rows[self.row].block;
        let tasks = self.timelines[self.selected].tasks.get_mut(&block);
        match tasks.and_then(|tasks| tasks.get_mut(self.task)) {
            Some(task) => {
                task.set_status(task.status.next(), Utc::now());
                self.save();
            }
            None => self.message = Some("There is no task here. Press a to add one.".into()),
        }
    }

    fn add(&mut self, timeline: Timeline) {
        self.timelines.push(timeline);
        self.open(self.timelines.len() - 1);
        self.save();
    }

    fn submit_form(&mut self, details: Details, editing: bool) {
        if editing {
            let date = self.rows[self.row].date;
            self.timelines[self.selected].details = details;
            self.open(self.selected);
            self.row = self.row_of(date).unwrap_or(self.row);
            self.save();
        } else {
            self.add(Timeline::new(details, Utc::now()));
        }
    }

    fn delete(&mut self) {
        match self.store.remove(&self.timelines[self.selected]) {
            Ok(()) => {
                let removed = self.timelines.remove(self.selected);
                self.open(self.selected);
                self.message = Some(format!("Deleted {}", removed.details.name));
            }
            Err(error) => self.message = Some(format!("Could not delete it: {error}")),
        }
    }

    // Import and export

    fn prompt_export(&mut self) {
        let name: String = self.timelines[self.selected]
            .details
            .name
            .chars()
            .map(|c| if "\\/:*?\"<>|".contains(c) { '-' } else { c })
            .collect();
        let dir = dirs::download_dir().filter(|dir| dir.is_dir()).unwrap_or_else(|| ".".into());
        self.mode = Mode::Prompt(Prompt {
            kind: PromptKind::Export,
            path: Editor::new(&dir.join(format!("{name}.csv")).display().to_string()),
            error: None,
            overwrite: None,
        });
    }

    fn handle_prompt_key(&mut self, key: KeyEvent) {
        let Mode::Prompt(prompt) = &mut self.mode else { return };
        match key.code {
            KeyCode::Esc => self.mode = Mode::Navigate,
            KeyCode::Enter => {
                let path = expand_path(&prompt.path.text());
                let confirmed = prompt.overwrite.as_ref() == Some(&path);
                let result = if path.as_os_str().is_empty() {
                    Err("Enter a file path.".to_string())
                } else {
                    match prompt.kind {
                        PromptKind::Import => self.import(&path),
                        PromptKind::Export if path.exists() && !confirmed => {
                            prompt.overwrite = Some(path);
                            Err("That file exists. Press Enter again to replace it.".to_string())
                        }
                        PromptKind::Export => self.export(&path),
                    }
                };
                match result {
                    Ok(message) => {
                        self.mode = Mode::Navigate;
                        self.message = Some(message);
                    }
                    Err(error) => {
                        if let Mode::Prompt(prompt) = &mut self.mode {
                            prompt.error = Some(error);
                        }
                    }
                }
            }
            _ => {
                if prompt.path.handle_key(key) {
                    prompt.error = None;
                    prompt.overwrite = None;
                }
            }
        }
    }

    fn import(&mut self, path: &PathBuf) -> Result<String, String> {
        let bytes = fs::read(path).map_err(|error| format!("Could not read the file: {error}"))?;
        let text = String::from_utf8(bytes).map_err(|_| "The file isn't UTF-8 text.")?;
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        self.add(csv_io::import(&text, &name, Utc::now())?);
        Ok(format!("Imported {name}"))
    }

    fn export(&self, path: &PathBuf) -> Result<String, String> {
        let timeline = self.current().ok_or("There is nothing to export.")?;
        fs::write(path, csv_io::export(timeline)?)
            .map_err(|error| format!("Could not write the file: {error}"))?;
        Ok(format!("Exported to {}", path.display()))
    }

    pub fn is_current_block(&self, row: &Row) -> bool {
        row.block == block_key(self.today)
    }
}

fn notes_for(timeline: &mut Timeline, date: NaiveDate) -> &mut Notes {
    timeline.notes.entry(date).or_default()
}

/// Accepts `~` and the quoting terminals add when a file is dropped on them.
fn expand_path(text: &str) -> PathBuf {
    let text = text.trim();
    let quoted =
        ['\'', '"'].iter().find_map(|quote| text.strip_prefix(*quote)?.strip_suffix(*quote));
    let text = match quoted {
        Some(inner) => inner.to_string(),
        None if cfg!(unix) => text.replace("\\ ", " "),
        None => text.to_string(),
    };
    let in_home = text.strip_prefix("~/").or_else(|| text.strip_prefix("~\\"));
    match (in_home, dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(text),
    }
}

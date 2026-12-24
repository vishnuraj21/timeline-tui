//! The form for creating and editing a timeline.

use std::collections::BTreeSet;

use chrono::{Days, Months, NaiveDate};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::{editor::Editor, model::Details};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Start,
    End,
    Deadline,
    Vacation,
    OnCall,
}

const FIELDS: [Field; 6] =
    [Field::Name, Field::Start, Field::End, Field::Deadline, Field::Vacation, Field::OnCall];

pub enum Outcome {
    Open,
    Cancel,
    Submit(Details),
}

pub struct Form {
    pub title: &'static str,
    /// Whether this edits an existing timeline.
    pub editing: bool,
    pub focus: Field,
    pub name: Editor,
    pub start: Editor,
    pub end: Editor,
    pub deadline: Editor,
    pub vacation: BTreeSet<NaiveDate>,
    pub on_call: BTreeSet<NaiveDate>,
    /// First day of an on-call range whose last day is not picked yet.
    pub range_start: Option<NaiveDate>,
    pub vacation_cursor: NaiveDate,
    pub on_call_cursor: NaiveDate,
    pub error: Option<String>,
}

pub fn parse_date(text: &str) -> Option<NaiveDate> {
    let text = text.trim();
    ["%Y-%m-%d", "%Y%m%d"].iter().find_map(|f| NaiveDate::parse_from_str(text, f).ok())
}

impl Form {
    pub fn create(today: NaiveDate) -> Self {
        Self {
            title: "Create timeline",
            editing: false,
            focus: Field::Name,
            name: Editor::default(),
            start: Editor::new(&today.to_string()),
            end: Editor::default(),
            deadline: Editor::default(),
            vacation: BTreeSet::new(),
            on_call: BTreeSet::new(),
            range_start: None,
            vacation_cursor: today,
            on_call_cursor: today,
            error: None,
        }
    }

    pub fn edit(details: &Details, today: NaiveDate) -> Self {
        let cursor = today.clamp(details.start, details.last_day());
        Self {
            title: "Edit timeline",
            editing: true,
            name: Editor::new(&details.name),
            start: Editor::new(&details.start.to_string()),
            end: Editor::new(&details.end.to_string()),
            deadline: Editor::new(&details.deadline.to_string()),
            vacation: details.vacation.clone(),
            on_call: details.on_call.clone(),
            ..Self::create(cursor)
        }
    }

    /// A new timeline with the dates and marked days of another. Only its deadline is
    /// left to fill in, so that comes first.
    pub fn copy(details: &Details, today: NaiveDate) -> Self {
        Self {
            title: "Clone timeline",
            editing: false,
            focus: Field::Deadline,
            name: Editor::new(&format!("{} copy", details.name)),
            deadline: Editor::default(),
            ..Self::edit(details, today)
        }
    }

    /// The dates entered so far; `None` where a bound is missing or invalid.
    pub fn bounds(&self) -> (Option<NaiveDate>, Option<NaiveDate>) {
        let end = parse_date(&self.end.text());
        let deadline = parse_date(&self.deadline.text());
        (parse_date(&self.start.text()), end.max(deadline))
    }

    pub fn in_bounds(&self, day: NaiveDate) -> bool {
        let (first, last) = self.bounds();
        first.is_none_or(|first| day >= first) && last.is_none_or(|last| day <= last)
    }

    fn text_field(&mut self) -> Option<&mut Editor> {
        match self.focus {
            Field::Name => Some(&mut self.name),
            Field::Start => Some(&mut self.start),
            Field::End => Some(&mut self.end),
            Field::Deadline => Some(&mut self.deadline),
            Field::Vacation | Field::OnCall => None,
        }
    }

    pub fn paste(&mut self, text: &str) {
        self.error = None;
        if let Some(field) = self.text_field() {
            field.insert(&text.trim().replace(['\n', '\r'], " "));
        }
    }

    fn move_focus(&mut self, step: usize) {
        let index = FIELDS.iter().position(|field| *field == self.focus).unwrap_or(0);
        self.focus = FIELDS[(index + step) % FIELDS.len()];
        self.range_start = None;
        for cursor in [Field::Vacation, Field::OnCall] {
            if self.focus == cursor {
                self.clamp_cursor();
            }
        }
    }

    fn cursor_mut(&mut self) -> &mut NaiveDate {
        match self.focus {
            Field::OnCall => &mut self.on_call_cursor,
            _ => &mut self.vacation_cursor,
        }
    }

    fn clamp_cursor(&mut self) {
        let (first, last) = self.bounds();
        let cursor = self.cursor_mut();
        if let Some(last) = last {
            *cursor = (*cursor).min(last);
        }
        if let Some(first) = first {
            *cursor = (*cursor).max(first);
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Outcome {
        match key.code {
            KeyCode::Esc => return Outcome::Cancel,
            KeyCode::Enter => return self.submit(),
            KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                return self.submit();
            }
            KeyCode::Tab => self.move_focus(1),
            KeyCode::BackTab => self.move_focus(FIELDS.len() - 1),
            _ => match self.focus {
                Field::Vacation | Field::OnCall => self.handle_calendar_key(key),
                Field::Name => self.edit_text(key),
                _ if matches!(key.code, KeyCode::Up | KeyCode::Down) => {
                    self.step_date(key.code == KeyCode::Up);
                }
                _ => match key.code {
                    // Date fields take only digits and dashes.
                    KeyCode::Char(c)
                        if key.modifiers.is_empty() && !c.is_ascii_digit() && c != '-' => {}
                    _ => self.edit_text(key),
                },
            },
        }
        Outcome::Open
    }

    fn edit_text(&mut self, key: KeyEvent) {
        if self.text_field().is_some_and(|field| field.handle_key(key)) {
            self.error = None;
        }
    }

    /// Moves the focused date by a day. An empty one starts at the start date.
    fn step_date(&mut self, forward: bool) {
        let start = self.bounds().0;
        let Some(field) = self.text_field() else { return };
        let date = match parse_date(&field.text()) {
            Some(date) if forward => date.checked_add_days(Days::new(1)),
            Some(date) => date.checked_sub_days(Days::new(1)),
            None => start,
        };
        if let Some(date) = date {
            *field = Editor::new(&date.to_string());
            self.error = None;
        }
    }

    fn handle_calendar_key(&mut self, key: KeyEvent) {
        let cursor = *self.cursor_mut();
        let moved = match key.code {
            KeyCode::Left => cursor.checked_sub_days(Days::new(1)),
            KeyCode::Right => cursor.checked_add_days(Days::new(1)),
            KeyCode::Up => cursor.checked_sub_days(Days::new(7)),
            KeyCode::Down => cursor.checked_add_days(Days::new(7)),
            KeyCode::PageUp => cursor.checked_sub_months(Months::new(1)),
            KeyCode::PageDown => cursor.checked_add_months(Months::new(1)),
            KeyCode::Char(' ') if self.in_bounds(cursor) => {
                self.pick(cursor);
                return;
            }
            _ => return,
        };
        if let Some(moved) = moved {
            *self.cursor_mut() = moved;
            self.clamp_cursor();
        }
    }

    fn pick(&mut self, day: NaiveDate) {
        if self.focus == Field::Vacation {
            if !self.vacation.remove(&day) {
                self.vacation.insert(day);
            }
        } else if let Some(start) = self.range_start.take() {
            let (first, last) = (start.min(day), start.max(day));
            self.on_call.extend(first.iter_days().take_while(|day| *day <= last));
        } else if self.on_call.contains(&day) {
            // Picking a marked day removes the whole range around it.
            let forward = day.iter_days().take_while(|day| self.on_call.contains(day));
            let backward = std::iter::successors(day.pred_opt(), NaiveDate::pred_opt)
                .take_while(|day| self.on_call.contains(day));
            for day in forward.chain(backward).collect::<Vec<_>>() {
                self.on_call.remove(&day);
            }
        } else {
            // Marked right away, so a single day needs no second pick.
            self.on_call.insert(day);
            self.range_start = Some(day);
        }
    }

    fn submit(&mut self) -> Outcome {
        match self.details() {
            Ok(details) => Outcome::Submit(details),
            Err(error) => {
                self.error = Some(error);
                Outcome::Open
            }
        }
    }

    fn details(&self) -> Result<Details, String> {
        let date = |field: &Editor, label: &str| {
            parse_date(&field.text()).ok_or(format!("Enter the {label} as YYYY-MM-DD."))
        };
        let within = |days: &BTreeSet<NaiveDate>| {
            days.iter().copied().filter(|day| self.in_bounds(*day)).collect()
        };
        let name = self.name.text().trim().to_string();
        if name.is_empty() {
            return Err("Enter a name.".into());
        }
        let details = Details {
            name,
            start: date(&self.start, "start date")?,
            end: date(&self.end, "end date")?,
            deadline: date(&self.deadline, "deadline")?,
            vacation: within(&self.vacation),
            on_call: within(&self.on_call),
        };
        details.validate()?;
        Ok(details)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::{day, details};

    #[test]
    fn picks_and_removes_on_call_ranges() {
        let mut form =
            Form::edit(&Details { on_call: BTreeSet::new(), ..details() }, day("2026-04-02"));
        form.focus = Field::OnCall;
        for code in [KeyCode::Char(' '), KeyCode::Right, KeyCode::Right, KeyCode::Char(' ')] {
            form.handle_key(code.into());
        }
        assert_eq!(form.on_call.len(), 3);
        form.handle_key(KeyCode::Left.into());
        form.handle_key(KeyCode::Char(' ').into());
        assert!(form.on_call.is_empty());
    }

    #[test]
    fn drops_days_outside_the_new_dates() {
        let mut form = Form::edit(&details(), day("2026-04-02"));
        form.start = Editor::new("20260407");
        let Outcome::Submit(result) = form.handle_key(KeyCode::Enter.into()) else { panic!() };
        assert!(result.vacation.is_empty());
        assert_eq!(result.on_call.len(), 1);
    }
}

//! Timelines and the date rules around them.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, Utc, Weekday};
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    ToDo,
    InProgress,
    Blocked,
    Done,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::ToDo => "To do",
            Status::InProgress => "In progress",
            Status::Blocked => "Blocked",
            Status::Done => "Done",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Status::ToDo => Status::InProgress,
            Status::InProgress => Status::Blocked,
            Status::Blocked => Status::Done,
            Status::Done => Status::ToDo,
        }
    }

    /// Unknown or missing statuses count as to do.
    pub fn parse(text: &str) -> Self {
        match text.trim().to_lowercase().as_str() {
            "in progress" => Status::InProgress,
            "blocked" => Status::Blocked,
            "done" => Status::Done,
            _ => Status::ToDo,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub text: String,
    #[serde(default)]
    pub status: Status,
    /// When the task was marked done. Unset for any other status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_at: Option<DateTime<Utc>>,
}

impl Task {
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    pub fn set_status(&mut self, status: Status, now: DateTime<Utc>) {
        if status != self.status {
            self.done_at = (status == Status::Done).then_some(now);
            self.status = status;
        }
    }

    pub fn done_on(&self) -> Option<NaiveDate> {
        self.done_at.map(|at| at.with_timezone(&Local).date_naive())
    }

    /// Calendar weeks from the one it was planned for to the one it was done in, or to
    /// this one while it is not done.
    pub fn weeks_late(&self, planned: NaiveDate, today: NaiveDate) -> i64 {
        // Imported tasks may not say when they were done.
        let end = match self.status {
            Status::Done => self.done_on().unwrap_or(planned),
            _ => today,
        };
        (week_start(end) - week_start(planned)).num_weeks().max(0)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Notes {
    #[serde(default)]
    pub learn_log: String,
    #[serde(default)]
    pub distraction: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Details {
    pub name: String,
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub deadline: NaiveDate,
    #[serde(default)]
    pub vacation: BTreeSet<NaiveDate>,
    #[serde(default)]
    pub on_call: BTreeSet<NaiveDate>,
}

impl Details {
    /// The table runs to the deadline if that is later, so buffer days show.
    pub fn last_day(&self) -> NaiveDate {
        self.end.max(self.deadline)
    }

    pub fn is_buffer(&self, date: NaiveDate) -> bool {
        date > self.end && date < self.deadline
    }

    pub fn buffer_days(&self) -> i64 {
        ((self.deadline - self.end).num_days() - 1).max(0)
    }

    /// Weekdays between `today` and the deadline, counting neither, minus vacation and
    /// on-call days. Before the timeline starts, they count from its first day.
    pub fn working_days_left(&self, today: NaiveDate) -> usize {
        let first = self.start.max(today + Days::new(1));
        first
            .iter_days()
            .take_while(|day| *day < self.deadline)
            .filter(|day| !is_weekend(*day))
            .filter(|day| !self.vacation.contains(day) && !self.on_call.contains(day))
            .count()
    }

    pub fn validate(&self) -> Result<(), String> {
        const MAX_DAYS: i64 = 3 * 366;
        if self.name.trim().is_empty() {
            return Err("Enter a name.".into());
        }
        if self.end < self.start {
            return Err("The end date is before the start date.".into());
        }
        if self.deadline < self.start {
            return Err("The deadline is before the start date.".into());
        }
        if (self.last_day() - self.start).num_days() > MAX_DAYS {
            return Err("A timeline can cover at most three years. Check the years.".into());
        }
        Ok(())
    }
}

/// Hours of work up to the end of a week. Every task counts as one hour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    /// The week's Monday.
    pub week: NaiveDate,
    pub planned: usize,
    /// Counted in the week a task was done. Unset for weeks still ahead.
    pub completed: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    pub id: String,
    pub created_at: DateTime<Utc>,
    #[serde(flatten)]
    pub details: Details,
    /// Keyed by block, see [`block_key`].
    #[serde(default, deserialize_with = "read_tasks")]
    pub tasks: BTreeMap<NaiveDate, Vec<Task>>,
    #[serde(default)]
    pub notes: BTreeMap<NaiveDate, Notes>,
}

impl Timeline {
    pub fn new(details: Details, now: DateTime<Utc>) -> Self {
        Self {
            id: format!("{:x}", now.timestamp_micros()),
            created_at: now,
            details,
            tasks: BTreeMap::new(),
            notes: BTreeMap::new(),
        }
    }

    /// The work planned and completed week by week, both as running totals.
    pub fn progress(&self, today: NaiveDate) -> Vec<Progress> {
        let rows = build_rows(&self.details);
        let mut weeks: Vec<Progress> = Vec::new();
        for row in &rows {
            let week = week_start(row.date);
            if weeks.last().is_none_or(|last| last.week != week) {
                weeks.push(Progress { week, planned: 0, completed: None });
            }
        }
        // The timeline's week that a day falls in, or the nearest one.
        let index_of = |date: NaiveDate| {
            weeks.partition_point(|week| week.week <= week_start(date)).saturating_sub(1)
        };
        let now = index_of(today);

        let (mut planned, mut completed) = (vec![0; weeks.len()], vec![0; weeks.len()]);
        for (index, row) in rows.iter().enumerate() {
            if index != row.block_start {
                continue;
            }
            for task in self.tasks.get(&row.block).into_iter().flatten() {
                if task.is_blank() {
                    continue;
                }
                planned[index_of(row.date)] += 1;
                if task.status == Status::Done {
                    // Imported tasks may not say when they were done.
                    completed[index_of(task.done_on().unwrap_or(row.date)).min(now)] += 1;
                }
            }
        }

        let has_begun = today >= self.details.start || completed.iter().any(|count| *count > 0);
        let (mut planned_total, mut completed_total) = (0, 0);
        for (index, week) in weeks.iter_mut().enumerate() {
            planned_total += planned[index];
            completed_total += completed[index];
            week.planned = planned_total;
            week.completed = (has_begun && index <= now).then_some(completed_total);
        }
        weeks
    }
}

/// Files from before a week could have several tasks hold just one, not in a list.
fn read_tasks<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<NaiveDate, Vec<Task>>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved {
        One(Task),
        Many(Vec<Task>),
    }
    let saved = BTreeMap::<NaiveDate, Saved>::deserialize(deserializer)?;
    let mut tasks = BTreeMap::new();
    for (block, saved) in saved {
        let mut list = match saved {
            Saved::One(task) => vec![task],
            Saved::Many(list) => list,
        };
        list.retain(|task| !task.is_blank());
        if !list.is_empty() {
            tasks.insert(block, list);
        }
    }
    Ok(tasks)
}

/// One day in the table.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub date: NaiveDate,
    pub block: NaiveDate,
    /// Index of the first row sharing this row's week and task cells.
    pub block_start: usize,
}

impl Row {
    pub fn is_weekend(&self) -> bool {
        is_weekend(self.date)
    }
}

pub fn is_weekend(date: NaiveDate) -> bool {
    matches!(date.weekday(), Weekday::Sat | Weekday::Sun)
}

pub fn week_start(date: NaiveDate) -> NaiveDate {
    date - Days::new(date.weekday().num_days_from_monday().into())
}

/// Days sharing their tasks: the week's Monday for Mon–Fri, the day itself for Sat/Sun.
pub fn block_key(date: NaiveDate) -> NaiveDate {
    if is_weekend(date) { date } else { week_start(date) }
}

pub fn build_rows(details: &Details) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    let last = details.last_day();
    for date in details.start.iter_days().take_while(|day| *day <= last) {
        let block = block_key(date);
        let block_start = match rows.last() {
            Some(previous) if previous.block == block => previous.block_start,
            _ => rows.len(),
        };
        rows.push(Row { date, block, block_start });
    }
    rows
}

/// "Fri, 3rd Apr"
pub fn format_day(date: NaiveDate) -> String {
    let day = date.day();
    let suffix = match (day % 10, day) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{}, {day}{suffix} {}", date.format("%a"), date.format("%b"))
}

/// Text safe to draw: line breaks are `\n` and other control characters are gone.
pub fn clean_text(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', "    ")
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    /// 1 Apr 2026 is a Wednesday.
    pub fn details() -> Details {
        Details {
            name: "Test".into(),
            start: day("2026-04-01"),
            end: day("2026-04-10"),
            deadline: day("2026-04-14"),
            vacation: [day("2026-04-06")].into(),
            on_call: [day("2026-04-07")].into(),
        }
    }

    #[test]
    fn formats_days() {
        for (date, expected) in [
            ("2026-04-03", "Fri, 3rd Apr"),
            ("2026-04-11", "Sat, 11th Apr"),
            ("2026-04-22", "Wed, 22nd Apr"),
            ("2026-05-31", "Sun, 31st May"),
        ] {
            assert_eq!(format_day(day(date)), expected);
        }
    }

    #[test]
    fn merges_weekdays_and_runs_to_the_deadline() {
        let starts: Vec<_> = build_rows(&details()).iter().map(|r| r.block_start).collect();
        assert_eq!(starts, [0, 0, 0, 3, 4, 5, 5, 5, 5, 5, 10, 11, 12, 12]);
    }

    #[test]
    fn counts_days() {
        for before in ["2025-12-29", "2026-03-31"] {
            assert_eq!(details().working_days_left(day(before)), 7);
        }
        assert_eq!(details().working_days_left(day("2026-04-01")), 6);
        assert_eq!(details().working_days_left(day("2026-04-14")), 0);
        assert_eq!(details().buffer_days(), 3);
    }

    #[test]
    fn stamps_done_tasks() {
        let (first, later) = (DateTime::UNIX_EPOCH, Utc::now());
        let mut task = Task { text: "a".into(), ..Task::default() };
        task.set_status(Status::Done, first);
        task.set_status(Status::Done, later);
        assert_eq!(task.done_at, Some(first));
        task.set_status(Status::ToDo, later);
        assert_eq!(task.done_at, None);
    }

    #[test]
    fn counts_the_weeks_a_task_is_late() {
        let task = |status, done: Option<&str>| Task {
            text: "a".into(),
            status,
            done_at: done.map(|date| format!("{date}T12:00:00Z").parse().unwrap()),
        };
        // Planned for the week of Monday 2026-04-06, or its Saturday.
        for (status, done, today, expected) in [
            (Status::ToDo, None, "2026-04-01", 0),
            (Status::ToDo, None, "2026-04-12", 0),
            (Status::Blocked, None, "2026-04-13", 1),
            (Status::Done, Some("2026-04-10"), "2026-06-01", 0),
            (Status::Done, Some("2026-03-30"), "2026-06-01", 0),
            (Status::Done, Some("2026-04-20"), "2026-06-01", 2),
            (Status::Done, None, "2026-06-01", 0),
        ] {
            for planned in ["2026-04-06", "2026-04-11"] {
                let late = task(status, done).weeks_late(day(planned), day(today));
                assert_eq!(late, expected, "{status:?} {done:?} {planned} {today}");
            }
        }
    }

    #[test]
    fn validates() {
        assert!(details().validate().is_ok());
        assert!(Details { end: day("2026-03-01"), ..details() }.validate().is_err());
        assert!(Details { deadline: day("9999-01-01"), ..details() }.validate().is_err());
    }
}

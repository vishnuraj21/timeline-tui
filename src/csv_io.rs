//! Reads and writes timelines as CSV, one row per day.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};

use crate::app::HAS_DISTRACTION;
use crate::model::{Details, Notes, Status, Task, Timeline, block_key, build_rows, clean_text};
use chrono::Datelike;

const HEADER: [&str; 11] = [
    "ww",
    "date",
    "task",
    "status",
    "done at",
    "learn log",
    "distraction",
    "vacation",
    "deadline",
    "on call",
    "end",
];

pub fn export(timeline: &Timeline) -> Result<Vec<u8>, String> {
    let details = &timeline.details;
    let flag = |on: bool| if on { "yes".to_string() } else { String::new() };
    // The BOM makes Excel read the file as UTF-8.
    let mut writer = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer("\u{feff}".as_bytes().to_vec());
    // Without that column in the table, only a timeline with older notes there has it.
    let has_distraction =
        HAS_DISTRACTION || timeline.notes.values().any(|notes| !notes.distraction.is_empty());
    let skipped = HEADER.iter().position(|title| !has_distraction && *title == "distraction");
    let mut write_record = |cells: Vec<String>| {
        let cells = cells.iter().enumerate().filter(|(index, _)| Some(*index) != skipped);
        writer.write_record(cells.map(|(_, cell)| cell)).map_err(|e| e.to_string())
    };
    write_record(HEADER.map(String::from).to_vec())?;

    for (index, row) in build_rows(details).iter().enumerate() {
        // A week's tasks start on its first row, like the merged cell. Any others follow
        // on rows of their own, with the same date and nothing but the task.
        let tasks = timeline.tasks.get(&row.block).filter(|_| row.block_start == index);
        let mut tasks = tasks.into_iter().flatten().filter(|task| !task.is_blank());
        let notes = timeline.notes.get(&row.date).cloned().unwrap_or_default();
        let mut write = |task: Option<&Task>, day: [String; 6]| {
            let cells = [
                format!("WW{}", row.date.iso_week().week()),
                row.date.to_string(),
                task.map(|t| t.text.clone()).unwrap_or_default(),
                task.map(|t| t.status.label().to_lowercase()).unwrap_or_default(),
                task.and_then(|t| t.done_at)
                    .map(|at| at.to_rfc3339_opts(SecondsFormat::Millis, true))
                    .unwrap_or_default(),
            ];
            write_record(cells.into_iter().chain(day).collect())
        };
        let day = [
            notes.learn_log,
            notes.distraction,
            flag(details.vacation.contains(&row.date)),
            flag(row.date == details.deadline),
            flag(details.on_call.contains(&row.date)),
            flag(row.date == details.end),
        ];
        write(tasks.next(), day)?;
        for task in tasks {
            write(Some(task), Default::default())?;
        }
    }
    writer.into_inner().map_err(|e| e.to_string())
}

pub fn import(text: &str, name: &str, now: DateTime<Utc>) -> Result<Timeline, String> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let columns: Vec<String> = reader
        .headers()
        .map_err(|e| e.to_string())?
        .iter()
        .map(|title| match title.trim().to_lowercase().as_str() {
            // The learn log column's name in older exports.
            "comment" => "learn log".to_string(),
            title => title.to_string(),
        })
        .collect();
    for required in ["date", "task", "learn log", "deadline"] {
        if !columns.iter().any(|column| column == required) {
            return Err(format!("This isn't a timeline CSV: it has no \"{required}\" column."));
        }
    }

    let mut dates = BTreeSet::new();
    let mut tasks: BTreeMap<NaiveDate, Vec<Task>> = BTreeMap::new();
    let mut notes = BTreeMap::new();
    let mut vacation = BTreeSet::new();
    let mut on_call = BTreeSet::new();
    let (mut deadline, mut end) = (None, None);

    for record in reader.records() {
        let record = record.map_err(|e| e.to_string())?;
        if record.iter().all(|value| value.trim().is_empty()) {
            continue;
        }
        let get = |name: &str| {
            let index = columns.iter().position(|column| column == name);
            index.and_then(|i| record.get(i)).unwrap_or("")
        };
        let is_set = |name: &str| get(name).trim().eq_ignore_ascii_case("yes");

        let date_text = get("date").trim();
        let date = NaiveDate::parse_from_str(date_text, "%Y-%m-%d").map_err(|_| {
            format!(
                "\"{}\" isn't a date like 2026-04-03. A spreadsheet app may have changed it.",
                clean_text(date_text)
            )
        })?;
        dates.insert(date);

        let text = clean_text(get("task"));
        if !text.trim().is_empty() {
            let status = Status::parse(get("status"));
            let done_at = DateTime::parse_from_rfc3339(get("done at").trim())
                .ok()
                .filter(|_| status == Status::Done)
                .map(|at| at.to_utc());
            tasks.entry(block_key(date)).or_default().push(Task { text, status, done_at });
        }
        let day_notes = Notes {
            learn_log: clean_text(get("learn log")),
            distraction: clean_text(get("distraction")),
        };
        if day_notes != Notes::default() {
            notes.insert(date, day_notes);
        }
        if is_set("vacation") {
            vacation.insert(date);
        }
        if is_set("on call") {
            on_call.insert(date);
        }
        if is_set("deadline") {
            deadline = deadline.or(Some(date));
        }
        if is_set("end") {
            end = end.or(Some(date));
        }
    }

    let (Some(&start), Some(&last)) = (dates.first(), dates.last()) else {
        return Err("The file has no days in it.".into());
    };
    let name = clean_text(name).replace('\n', " ");
    let details = Details {
        name: if name.trim().is_empty() { "Imported timeline".into() } else { name },
        start,
        // Exports made before the "end" column existed fall back to the last day.
        end: end.unwrap_or(last),
        deadline: deadline.ok_or("No day in the file is marked as the deadline.")?,
        vacation,
        on_call,
    };
    details.validate()?;
    Ok(Timeline { tasks, notes, ..Timeline::new(details, now) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::{day, details};

    #[test]
    fn round_trips() {
        let now = Utc::now();
        let mut timeline = Timeline::new(details(), now);
        let done_at = Some("2026-04-02T09:30:00.123Z".parse().unwrap());
        timeline.tasks.insert(
            day("2026-03-30"),
            vec![
                Task { text: "Plan, \"draft\"\nReview".into(), status: Status::Done, done_at },
                Task { text: "Ship".into(), status: Status::Blocked, done_at: None },
            ],
        );
        timeline.notes.insert(
            day("2026-04-02"),
            Notes { learn_log: "two\nlines, é".into(), distraction: String::new() },
        );
        let export = |timeline: &Timeline| String::from_utf8(export(timeline).unwrap()).unwrap();
        let csv = export(&timeline);
        assert_eq!(csv.contains("distraction"), HAS_DISTRACTION);
        assert_eq!(import(&csv, "Test", now).unwrap(), timeline);

        // Notes in that column are exported even when the table doesn't show it.
        timeline.notes.get_mut(&day("2026-04-02")).unwrap().distraction = "call".into();
        assert_eq!(import(&export(&timeline), "Test", now).unwrap(), timeline);
    }

    #[test]
    fn reads_older_exports_and_explains_bad_files() {
        let now = Utc::now();
        let old = "ww,date,task,comment,distraction,vacation,deadline\nWW14,2026-04-01,a,b,,,yes";
        let timeline = import(old, "Old", now).unwrap();
        assert_eq!(timeline.details.end, day("2026-04-01"));
        assert_eq!(timeline.notes[&day("2026-04-01")].learn_log, "b");
        assert!(import("a,b\n1,2", "x", now).unwrap_err().contains("\"date\""));
        assert!(
            import(&old.replace("2026-04-01", "4/1/26"), "x", now).unwrap_err().contains("4/1/26")
        );
    }
}

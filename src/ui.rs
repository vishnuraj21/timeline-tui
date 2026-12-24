//! Drawing.

use std::{num::NonZeroU16, sync::LazyLock};

use chrono::{Datelike, Local, NaiveDate};
use ratatui::{
    Frame,
    buffer::{Buffer, CellDiffOption},
    layout::{Alignment, Constraint, Layout, Position, Rect},
    style::{Color, Modifier, Style},
    symbols::Marker,
    text::{Line, Span},
    widgets::{
        Block, BorderType, Clear, Paragraph,
        canvas::{Canvas as Plot, Line as PlotLine},
    },
};
use unicode_width::UnicodeWidthStr;

use crate::{
    app::{App, Column, HAS_DISTRACTION, Mode, PADDING, Prompt, PromptKind, TextWidths},
    editor::{Editor, wrap},
    form::{Field, Form},
    model::{Details, Row, Status, Task, format_day, week_start},
    theme::*,
};

const MENU_WIDTH: u16 = 28;
/// Marks at the right of a date, in the color of what they stand for.
struct Marks {
    vacation: &'static str,
    on_call: &'static str,
    deadline: &'static str,
}

/// Columns a mark takes. The last stays free, since terminals draw some of them wider
/// than they should be.
fn mark_width(mark: &str) -> u16 {
    mark.width() as u16 + 1
}

static MARKS: LazyLock<Marks> = LazyLock::new(|| {
    // The marker after this sun asks for the emoji, two columns wide. Not every terminal
    // knows it, and the others may pick the emoji anyway.
    let has_marker = std::env::var("TERM_PROGRAM")
        .is_ok_and(|terminal| matches!(terminal.as_str(), "ghostty" | "WezTerm"));
    Marks {
        vacation: if has_marker { "☀\u{fe0f}" } else { "☀" }, on_call: "❗", deadline: "🏁"
    }
});

const MIN_WIDTH: u16 = 70;
const MIN_HEIGHT: u16 = 22;

fn fg(color: Color) -> Style {
    Style::new().fg(color)
}

pub fn draw(frame: &mut Frame, app: &mut App) {
    set_light(app.light);
    let area = frame.area();
    frame.buffer_mut().set_style(area, Style::new().fg(*TEXT).bg(*BACKGROUND));
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        let text = format!("Make the window at least {MIN_WIDTH} by {MIN_HEIGHT}.");
        frame.render_widget(Paragraph::new(text), area);
        return;
    }

    let [body, footer] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(area);
    app.menu_visible = app.menu_open.unwrap_or(area.width >= 110);
    let menu_width = if app.menu_visible { MENU_WIDTH } else { 0 };
    let [menu, main] =
        Layout::horizontal([Constraint::Length(menu_width), Constraint::Fill(1)]).areas(body);
    if app.menu_visible {
        draw_menu(frame, app, menu);
    }
    if app.current().is_some() {
        let [header, table] =
            Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(main);
        draw_header(frame, app, header);
        draw_table(frame, app, table);
    } else {
        let [_, middle, _] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(3), Constraint::Fill(1)])
                .areas(main);
        let lines = vec![
            Line::styled("No timelines yet", Modifier::BOLD),
            Line::default(),
            Line::styled("Press n to create one, or i to import a CSV.", fg(*MUTED)),
        ];
        frame.render_widget(Paragraph::new(lines).alignment(Alignment::Center), middle);
    }
    draw_footer(frame, app, footer);

    match &app.mode {
        Mode::Form(form) => draw_form(frame, form),
        Mode::Prompt(prompt) => draw_prompt(frame, prompt),
        Mode::ConfirmDelete => draw_confirm(frame, app),
        Mode::Help => draw_help(frame),
        Mode::Graph => draw_graph(frame, app),
        Mode::Navigate | Mode::Edit(_) => {}
    }
    keep_emoji_whole(frame.buffer_mut());
}

fn draw_menu(frame: &mut Frame, app: &App, area: Rect) {
    let buf = frame.buffer_mut();
    buf.set_style(area, Style::new().bg(*PANEL));
    buf.set_string(area.x + 2, area.y, "Timelines", Modifier::BOLD);

    let list = Rect { y: area.y + 2, height: area.height - 2, ..area };
    let visible = usize::from(list.height / 3).max(1);
    let first = app.selected.saturating_sub(visible - 1);
    for (slot, (index, timeline)) in
        app.timelines.iter().enumerate().skip(first).take(visible).enumerate()
    {
        let y = list.y + slot as u16 * 3;
        let selected = index == app.selected;
        if selected {
            buf.set_style(Rect { y, height: 2, ..list }, Style::new().bg(*TODAY));
            for line in 0..2 {
                buf.set_string(list.x, y + line, "▌", fg(*ACCENT));
            }
        }
        let width = usize::from(area.width - 3);
        let name = truncate(&timeline.details.name, width);
        let style = if selected { Style::new().bold() } else { Style::new() };
        buf.set_string(list.x + 2, y, name, style);
        let due = format!("Due {}", format_day(timeline.details.deadline));
        buf.set_string(list.x + 2, y + 1, due, fg(*MUTED));
    }
}

/// Ratatui may blank the second column of emoji like the sun after drawing them, which
/// erases them in some terminals. This makes it treat both columns as one.
fn keep_emoji_whole(buf: &mut Buffer) {
    const TWO: NonZeroU16 = NonZeroU16::new(2).unwrap();
    for index in 0..buf.content.len() {
        let symbol = buf.content[index].symbol();
        if symbol.len() < 3 || symbol.width() != 2 {
            continue;
        }
        let is_sequence = symbol.contains('\u{fe0f}');
        // A dialog may cover the second half.
        let is_whole = buf.content.get(index + 1).is_some_and(|next| next.symbol() == " ");
        let cell = &mut buf.content[index];
        if !is_whole {
            cell.set_symbol(" ");
        } else if is_sequence {
            cell.diff_option = CellDiffOption::ForcedWidth(TWO);
        }
    }
}

fn plural(count: i64, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

/// One line: the name, then the legend and the working days left on the right.
fn draw_header(frame: &mut Frame, app: &App, area: Rect) {
    let Some(timeline) = app.current() else { return };
    let details = &timeline.details;
    let days = (details.deadline - app.today).num_days();
    let counter = match days {
        0 => Span::styled("Due today", fg(*ERROR).bold()),
        ..0 => Span::styled(format!("{} late", plural(-days, "day")), fg(*ERROR).bold()),
        _ => {
            let working = details.working_days_left(app.today) as i64;
            Span::styled(plural(working, "day"), Modifier::BOLD)
        }
    };

    let entry = |mark: &'static str, color: Color, label: String| {
        [Span::styled(mark, fg(color)), Span::styled(format!(" {label}   "), fg(*MUTED))]
    };
    let mut legend = vec![
        entry("▌", *ACCENT, "Today".into()),
        entry(MARKS.vacation, *SUN, "Vacation".into()),
        entry(MARKS.on_call, *ON_CALL, "On call".into()),
        entry(MARKS.deadline, *DEADLINE, "Deadline".into()),
    ];
    if details.buffer_days() > 0 {
        legend.push(entry("╱╱", *MUTED, plural(details.buffer_days(), "buffer day")));
    }

    let inner = Rect { x: area.x + 1, width: area.width - 2, ..area };
    // In a narrow window the legend gives way to the name, last entry first.
    let name_width = details.name.width().min(20) + 2;
    let room = usize::from(inner.width).saturating_sub(name_width + counter.width());
    let entry_width = |entry: &[Span; 2]| entry[0].width() + entry[1].width();
    while legend.iter().map(entry_width).sum::<usize>() > room {
        legend.pop();
    }

    let mut right: Vec<Span> = legend.into_iter().flatten().collect();
    right.push(counter);
    let right = Line::from(right);
    let [left, right_area] =
        Layout::horizontal([Constraint::Fill(1), Constraint::Length(right.width() as u16)])
            .areas(inner);
    let name = truncate(&details.name, usize::from(left.width).saturating_sub(2));
    frame.render_widget(Line::styled(name, Modifier::BOLD), left);
    frame.render_widget(right, right_area);
}

/// A column's left edge and width.
#[derive(Clone, Copy)]
struct Span1D {
    x: u16,
    width: u16,
}

impl Span1D {
    fn text_width(self) -> usize {
        usize::from(self.width.saturating_sub(2)).max(1)
    }
}

/// Draws into the scrolled body of the table, clipping lines outside it.
struct Canvas<'a> {
    buf: &'a mut Buffer,
    area: Rect,
    scroll: usize,
}

impl Canvas<'_> {
    fn y(&self, line: usize) -> Option<u16> {
        let offset = line.checked_sub(self.scroll)?;
        (offset < usize::from(self.area.height)).then(|| self.area.y + offset as u16)
    }

    fn fill(&mut self, x: u16, width: u16, lines: std::ops::Range<usize>, style: Style) {
        for line in lines {
            let Some(y) = self.y(line) else { continue };
            self.buf.set_style(Rect { x, y, width, height: 1 }, style);
        }
    }

    /// The middle line of a cell's visible part, so what is there stays in view.
    fn middle(&self, lines: &std::ops::Range<usize>) -> Option<usize> {
        let bottom = self.scroll + usize::from(self.area.height);
        let visible = lines.start.max(self.scroll)..lines.end.min(bottom);
        (!visible.is_empty()).then(|| visible.start + (visible.len() - 1) / 2)
    }

    fn text(&mut self, x: u16, line: usize, text: &str, width: usize, style: Style) {
        if let Some(y) = self.y(line) {
            let background = self.buf[(x, y)].style();
            let (end, _) = self.buf.set_stringn(x, y, text, width, style);
            // Wide characters clear the style of their second column, which the padding
            // above and below copies.
            for x in x..end {
                let cell = &mut self.buf[(x, y)];
                if cell.bg == Color::Reset {
                    cell.set_style(background.patch(style));
                }
            }
        }
    }
}

/// The status in at most `width` columns, with the weeks the task is late.
fn status_line(task: &Task, weeks_late: i64, width: usize) -> Line<'static> {
    let (icon, style) = match task.status {
        Status::ToDo => ("○", fg(*MUTED)),
        Status::InProgress => ("◐", fg(*ACCENT)),
        Status::Blocked => ("■", fg(*BLOCKED).bold()),
        Status::Done => ("✓", fg(*DONE).bold()),
    };
    let late = if weeks_late > 0 { format!(" +{weeks_late}w") } else { String::new() };
    let room = width.saturating_sub(late.width());
    let label = format!("{icon} {}", task.status.label());
    // The time goes first when there is no room for it, then the date.
    let done = |format| task.done_at.map(|at| at.with_timezone(&Local).format(format).to_string());
    let text = [done(" %-d %b, %H:%M"), done(" %-d %b")]
        .into_iter()
        .flatten()
        .map(|date| format!("{label}{date}"))
        .find(|text| text.width() <= room)
        .unwrap_or_else(|| truncate(&label, room));
    Line::from(vec![Span::styled(text, style), Span::styled(late, fg(*ERROR).bold())])
}

fn draw_table(frame: &mut Frame, app: &mut App, area: Rect) {
    // Columns, separated by one-cell lines.
    let (ww_width, date_width) = (4, app.current().map_or(0, |t| date_width(&t.details)));
    let (task_width, log_width, distraction_width) = if HAS_DISTRACTION {
        let rest = area.width - ww_width - date_width - 4;
        let (task, log) = (rest * 38 / 100, rest * 35 / 100);
        (task, log, rest - task - log)
    } else {
        let rest = area.width - ww_width - date_width - 3;
        (rest / 2, rest - rest / 2, 0)
    };
    let mut x = area.x;
    let [ww, date_column, task_column, log, distraction] =
        [ww_width, date_width, task_width, log_width, distraction_width].map(|width| {
            let column = Span1D { x, width };
            x += width + 1;
            column
        });
    app.widths = TextWidths {
        task: task_column.text_width(),
        learn_log: log.text_width(),
        distraction: distraction.text_width(),
    };

    // Heading
    let buf = frame.buffer_mut();
    buf.set_style(Rect { height: 1, ..area }, Style::new().bg(*PANEL));
    for (column, title) in [
        (ww, "WW"),
        (date_column, "Date"),
        (task_column, "Task"),
        (log, "Log"),
        (distraction, "Ad-hoc"),
    ] {
        if column.width == 0 {
            continue;
        }
        let width = usize::from(column.width);
        buf.set_stringn(column.x, area.y, format!("{title:^width$}"), width, Modifier::BOLD);
    }
    let body = Rect { y: area.y + 1, height: area.height - 1, ..area };

    // Line on which each row's text starts, after a line of padding. The last entry is
    // where another row would start.
    let mut tops = vec![PADDING];
    for height in app.row_heights() {
        tops.push(tops[tops.len() - 1] + height);
    }
    let cell = match app.column {
        Column::Task => {
            let start = tops[app.rows[app.row].block_start];
            match app.task_lines(app.row).as_slice() {
                [] | [_] => start..tops[block_end(&app.rows, app.row)] - PADDING,
                tasks => start + tasks[app.task].start..start + tasks[app.task].end,
            }
        }
        _ => tops[app.row]..tops[app.row + 1] - PADDING,
    };

    app.scroll = scroll_for(app, &tops, cell.clone(), usize::from(body.height));
    let mut canvas = Canvas { buf: frame.buffer_mut(), area: body, scroll: app.scroll };
    let Some(timeline) = app.current() else { return };
    let details = &timeline.details;

    // Only what is on screen, from the start of its first week.
    let shown_from = tops[1..].partition_point(|bottom| *bottom <= app.scroll);
    let shown_to = tops.partition_point(|top| *top < app.scroll + usize::from(body.height));
    let from = app.rows.get(shown_from).map_or(0, |row| row.block_start);
    for (index, row) in app.rows.iter().enumerate().take(shown_to).skip(from) {
        let lines = tops[index]..tops[index + 1] - PADDING;
        let is_today = row.date == app.today;
        let is_deadline = row.date == details.deadline;
        let text_style = if row.date < app.today { fg(*MUTED) } else { fg(*TEXT) };

        // Day cells. Weekends own their week and task cells too.
        let background = if is_today {
            *TODAY
        } else if is_deadline {
            *DEADLINE_ROW
        } else if row.is_weekend() {
            *WEEKEND
        } else {
            *BACKGROUND
        };
        let first = if row.is_weekend() { ww.x } else { date_column.x };
        canvas.fill(first, date_column.x - first, lines.clone(), Style::new().bg(background));
        canvas.fill(date_column.x, date_column.width, lines.clone(), Style::new().bg(background));
        if row.is_weekend() {
            canvas.fill(
                task_column.x,
                task_column.width + 1,
                lines.clone(),
                Style::new().bg(background),
            );
        }
        let right = area.right() - log.x;
        canvas.fill(log.x, right, lines.clone(), Style::new().bg(background));

        draw_date(&mut canvas, app, row.date, date_column, lines.clone(), text_style);

        for (column, span) in [(Column::LearnLog, log), (Column::Distraction, distraction)] {
            if span.width == 0 {
                continue;
            }
            let text = app.cell_text(index, column);
            if text.is_empty() && details.is_buffer(row.date) {
                for line in lines.clone() {
                    let stripes = "╱".repeat(usize::from(span.width));
                    canvas.text(span.x, line, &stripes, stripes.len(), fg(*LINE));
                }
            }
            for (offset, line) in wrap(text, span.text_width()).iter().enumerate() {
                canvas.text(span.x + 1, lines.start + offset, line, span.text_width(), text_style);
            }
        }

        // Merged cells, drawn once per block.
        if row.block_start != index {
            continue;
        }
        let end = block_end(&app.rows, index);
        let lines = tops[index]..tops[end] - PADDING;
        let is_past = app.rows[end - 1].date < app.today;
        let is_current = app.is_current_block(row);
        if !row.is_weekend() {
            let background = if is_current { *THIS_WEEK } else { *BACKGROUND };
            canvas.fill(ww.x, ww.width, lines.clone(), Style::new().bg(background));
            canvas.fill(
                task_column.x,
                task_column.width,
                lines.clone(),
                Style::new().bg(background),
            );
            if let Some(middle) = canvas.middle(&lines) {
                let style = if is_current { fg(*TEXT).bold() } else { fg(*MUTED) };
                let width = usize::from(ww.width);
                let label = format!("{:^width$}", row.date.iso_week().week());
                canvas.text(ww.x, middle, &label, width, style);
            }
        }
        let width = task_column.text_width();
        for (task, task_lines) in app.tasks(index).iter().zip(app.task_lines(index)) {
            let mut line = lines.start + task_lines.start;
            let style = if task.status == Status::Done {
                fg(*DONE).bold().add_modifier(Modifier::CROSSED_OUT)
            } else if is_past {
                fg(*MUTED)
            } else {
                fg(*TEXT)
            };
            for text in wrap(&task.text, width) {
                canvas.text(task_column.x + 1, line, &text, width, style);
                line += 1;
            }
            if !task.is_blank() {
                let mut x = task_column.x + 1;
                for span in status_line(task, task.weeks_late(row.block, app.today), width) {
                    canvas.text(x, line, &span.content, width, span.style);
                    x += span.width() as u16;
                }
            }
        }
    }

    // Column lines, over the backgrounds
    for column in [ww, date_column, task_column, log] {
        if column.x + column.width >= area.right() {
            continue;
        }
        for y in area.y..body.y + (tops[tops.len() - 1] - app.scroll).min(body.height.into()) as u16
        {
            canvas.buf.set_string(column.x + column.width, y, "│", fg(*LINE));
        }
    }

    // The selected cell, or the one task when the week has several
    let span = match app.column {
        Column::Task => task_column,
        Column::LearnLog => log,
        Column::Distraction => distraction,
    };
    match &app.mode {
        Mode::Edit(editor) => {
            canvas.fill(span.x, span.width, cell.clone(), Style::new().bg(*EDITING));
            let (line, column) = editor.position(span.text_width());
            if let Some(y) = canvas.y(cell.start + line) {
                frame.set_cursor_position((span.x + 1 + column as u16, y));
            }
        }
        _ => {
            // Done tasks stay green when selected.
            let is_done = app.column == Column::Task
                && app.tasks(app.row).get(app.task).is_some_and(|task| task.status == Status::Done);
            let style = if is_done { Style::new() } else { fg(*TEXT) };
            canvas.fill(span.x, span.width, cell, style.bg(*CURSOR));
        }
    }
    draw_padding(frame.buffer_mut(), app, body, &tops, [ww, task_column]);
}

/// Draws the lines between days. The upper half of each takes the color of the cell
/// above and the lower half that of the cell below, so every cell has half a line of
/// padding on both sides and its text sits in the middle.
fn draw_padding(buf: &mut Buffer, app: &App, area: Rect, tops: &[usize], merged: [Span1D; 2]) {
    for (index, top) in tops.iter().enumerate() {
        let Some(offset) = (top - PADDING).checked_sub(app.scroll) else { continue };
        if offset >= usize::from(area.height) {
            break;
        }
        let y = area.y + offset as u16;
        let above = index.checked_sub(1).map(|index| &app.rows[index]);
        let below = app.rows.get(index);
        let is_inside_block =
            above.zip(below).is_some_and(|(above, below)| above.block_start == below.block_start);

        for x in area.x..area.right() {
            let is_merged = merged.iter().any(|span| (span.x..span.x + span.width).contains(&x));
            if is_inside_block && is_merged {
                continue;
            }
            // Past the first and last day is plain background. A cell scrolled out of
            // view counts as the same color as its neighbor.
            let color = |row: Option<&Row>, y: u16| match row {
                None => Some(*BACKGROUND),
                Some(_) if (area.y..area.bottom()).contains(&y) => Some(buf[(x, y)].bg),
                Some(_) => None,
            };
            let (upper, lower) = (color(above, y - 1), color(below, y + 1));
            let upper_color = upper.or(lower).unwrap_or(*BACKGROUND);
            let lower_color = lower.unwrap_or(upper_color);
            let cell = &mut buf[(x, y)];
            if cell.symbol() == "│" {
                // Column lines run through unbroken, so they can't show two colors.
                let is_plain = lower_color == *BACKGROUND;
                cell.set_bg(if is_plain { lower_color } else { upper_color });
            } else if upper_color != lower_color {
                cell.set_symbol("▀").set_fg(upper_color).set_bg(lower_color);
            } else {
                cell.set_bg(lower_color);
                if cell.symbol() == " " {
                    cell.set_symbol("─").set_fg(*RULE_LINE);
                }
            }
        }
    }
}

/// The row after the last one sharing `row`'s block.
fn block_end(rows: &[Row], row: usize) -> usize {
    let start = rows[row].block_start;
    row + rows[row..].iter().take_while(|other| other.block_start == start).count()
}

/// The scroll offset that keeps the selected cell, or the text cursor, in view.
fn scroll_for(app: &mut App, tops: &[usize], cell: std::ops::Range<usize>, height: usize) -> usize {
    let limit = tops[tops.len() - 1].saturating_sub(height);
    if std::mem::take(&mut app.center) {
        let scroll = tops[app.row].saturating_sub(height / 2).min(limit);
        // Scrolling by the padding alone would only cut off the first day's.
        return if scroll <= PADDING { 0 } else { scroll };
    }
    let (top, bottom) = match &app.mode {
        Mode::Edit(editor) => {
            let line = cell.start + editor.position(app.widths.of(app.column)).0;
            (line.saturating_sub(1), line + 2)
        }
        // The start matters most when a cell is taller than the table.
        _ => (cell.start - PADDING, (cell.end + PADDING).min(cell.start - PADDING + height)),
    };
    app.scroll.min(top).max(bottom.saturating_sub(height)).min(limit)
}

/// Wide enough for a centered date beside the marks of the day that has the most.
fn date_width(details: &Details) -> u16 {
    let marks = |day: &NaiveDate| -> u16 {
        [
            (details.vacation.contains(day), MARKS.vacation),
            (details.on_call.contains(day), MARKS.on_call),
            (*day == details.deadline, MARKS.deadline),
        ]
        .into_iter()
        .filter(|(marked, _)| *marked)
        .map(|(_, mark)| mark_width(mark))
        .sum()
    };
    let days = details.vacation.iter().chain(&details.on_call).chain([&details.deadline]);
    // The longest date, and on both sides the marks with a column before and after them.
    // A day with all three moves its date aside instead.
    13 + 2 * (days.map(marks).max().unwrap_or(0).min(6) + 2)
}

fn draw_date(
    canvas: &mut Canvas,
    app: &App,
    date: NaiveDate,
    column: Span1D,
    lines: std::ops::Range<usize>,
    text_style: Style,
) {
    let Some(timeline) = app.current() else { return };
    let details = &timeline.details;
    let middle = canvas.middle(&lines);
    // The light theme fills the deadline with solid red, where only white is readable.
    let is_solid = app.light && date == details.deadline;
    let mut marks = Vec::new();
    if date == details.deadline {
        marks.push((MARKS.deadline, *DEADLINE_TEXT, *DEADLINE_TINT));
    }
    if details.vacation.contains(&date) {
        marks.push((MARKS.vacation, *VACATION, *VACATION_TINT));
    }
    if details.on_call.contains(&date) {
        // The red mark would not show on red.
        let mark = if is_solid { "❕" } else { MARKS.on_call };
        marks.push((mark, *ON_CALL, *ON_CALL_TINT));
    }

    // The first mark colors the date; the others show as marks only.
    let mut style = text_style;
    if let Some((_, color, tint)) = marks.first() {
        let is_past = date < app.today;
        style = if is_past && !is_solid { text_style } else { fg(*color) };
        canvas.fill(column.x, column.width, lines.clone(), Style::new().bg(*tint));
    }
    // One column stays free before the border.
    let mut x = column.x + column.width - 1;
    for (mark, color, _) in marks.iter().rev() {
        x -= mark_width(mark);
        if let Some(middle) = middle {
            canvas.text(
                x,
                middle,
                mark,
                mark.width(),
                fg(if is_solid {
                    *DEADLINE_TEXT
                } else if *mark == MARKS.vacation {
                    *SUN
                } else {
                    *color
                }),
            );
        }
    }
    if date == details.deadline {
        style = style.bold();
    }
    if date == app.today {
        style = style.bold();
        for line in lines.clone() {
            canvas.text(column.x, line, "▌", 1, fg(*ACCENT));
        }
    }
    if let Some(middle) = middle {
        let day = format_day(date);
        let centered = column.x + (column.width - day.len() as u16) / 2;
        let x = centered.min(x - 1 - day.len() as u16);
        canvas.text(x, middle, &day, day.len(), style);
    }
}

fn draw_footer(frame: &mut Frame, app: &App, area: Rect) {
    let hints: &[(&str, &str)] = match &app.mode {
        Mode::Edit(_) if app.column == Column::Task => &[
            ("Esc", "done"),
            ("Enter", "next task"),
            ("Tab", "next cell"),
            ("Ctrl+N", "next week"),
        ],
        Mode::Edit(_) => &[("Esc", "leave cell"), ("Tab", "next cell"), ("Ctrl+N", "next day")],
        Mode::Navigate if app.current().is_none() => {
            &[("n", "new"), ("i", "import"), ("q", "quit")]
        }
        _ => &[
            ("Enter", "edit"),
            ("s", "status"),
            ("a", "add task"),
            ("t", "today"),
            ("?", "all keys"),
            ("q", "quit"),
        ],
    };
    let line = match &app.message {
        Some(message) => Line::styled(format!(" {message}"), fg(*ACCENT)),
        None => key_hints(hints),
    };
    frame.buffer_mut().set_style(area, Style::new().bg(*PANEL));
    frame.render_widget(Paragraph::new(line), area);
}

fn key_hints(hints: &[(&str, &str)]) -> Line<'static> {
    let spans = hints.iter().flat_map(|(key, action)| {
        [
            Span::styled(format!(" {key}"), fg(*ACCENT)),
            Span::styled(format!(" {action}  "), fg(*MUTED)),
        ]
    });
    Line::from(spans.collect::<Vec<_>>())
}

// Dialogs

/// Draws an empty dialog and returns the area inside it.
fn dialog(frame: &mut Frame, title: &str, width: u16, height: u16) -> Rect {
    let area = frame.area().centered(Constraint::Length(width), Constraint::Length(height));
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(fg(*ACCENT))
        .title(Span::styled(format!(" {title} "), fg(*TEXT).bold()))
        .style(Style::new().fg(*TEXT).bg(*PANEL));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    Rect { x: inner.x + 1, width: inner.width - 2, ..inner }
}

/// A one-line text field that scrolls sideways to keep the cursor in view.
fn draw_input(frame: &mut Frame, editor: &Editor, area: Rect, focused: bool, placeholder: &str) {
    let background = if focused { *EDITING } else { *BACKGROUND };
    let buf = frame.buffer_mut();
    buf.set_style(area, Style::new().bg(background));
    let text = editor.text();
    let (_, column) = editor.position(usize::MAX);
    let width = usize::from(area.width.saturating_sub(2));
    if text.is_empty() {
        buf.set_stringn(area.x + 1, area.y, placeholder, width, fg(*MUTED));
    }
    let shift = column.saturating_sub(width.saturating_sub(1)) as u16;
    let inner = Rect { x: area.x + 1, width: width as u16, ..area };
    if !text.is_empty() {
        frame.render_widget(Paragraph::new(text).scroll((0, shift)), inner);
    }
    if focused {
        frame.set_cursor_position(Position::new(inner.x + column as u16 - shift, area.y));
    }
}

fn draw_form(frame: &mut Frame, form: &Form) {
    let area = dialog(frame, form.title, 66, 20);
    let line = |offset: u16| Rect { y: area.y + offset, height: 1, ..area };
    let label = |focused: bool| if focused { fg(*ACCENT).bold() } else { Style::new().bold() };

    let focused = form.focus == Field::Name;
    frame.buffer_mut().set_string(area.x, area.y, "Name", label(focused));
    let name = Rect { x: area.x + 6, width: area.width - 6, ..line(0) };
    draw_input(frame, &form.name, name, focused, "");

    for (index, (field, title, editor)) in [
        (Field::Start, "Start date", &form.start),
        (Field::End, "End date", &form.end),
        (Field::Deadline, "Deadline", &form.deadline),
    ]
    .into_iter()
    .enumerate()
    {
        let x = area.x + index as u16 * 21;
        let focused = form.focus == field;
        frame.buffer_mut().set_string(x, area.y + 2, title, label(focused));
        draw_input(frame, editor, Rect { x, width: 18, ..line(3) }, focused, "YYYY-MM-DD");
    }
    let hint = "Set the deadline after the end date to leave buffer days.";
    frame.buffer_mut().set_string(area.x, area.y + 4, hint, fg(*MUTED));

    for (x, field, title, cursor, days, (color, tint)) in [
        (
            area.x,
            Field::Vacation,
            "Vacation days",
            form.vacation_cursor,
            &form.vacation,
            (*VACATION, *VACATION_TINT),
        ),
        (
            area.x + 33,
            Field::OnCall,
            "On-call dates",
            form.on_call_cursor,
            &form.on_call,
            (*ON_CALL, *ON_CALL_TINT),
        ),
    ] {
        let focused = form.focus == field;
        let count = days.iter().filter(|day| form.in_bounds(**day)).count();
        let title = if count > 0 { format!("{title} ({count})") } else { title.to_string() };
        let buf = frame.buffer_mut();
        buf.set_string(x, area.y + 6, title, label(focused));
        buf.set_string(x, area.y + 7, cursor.format("%B %Y").to_string(), Style::new());
        buf.set_string(x, area.y + 8, "Mo  Tu  We  Th  Fr  Sa  Su", fg(*MUTED));
        let first = cursor.with_day(1).unwrap_or(cursor);
        let lead = first.weekday().num_days_from_monday();
        for day in first.iter_days().take_while(|day| day.month() == cursor.month()) {
            let cell = lead + day.day0();
            let (column, week) = ((cell % 7) as u16, (cell / 7) as u16);
            let mut style = if form.in_bounds(day) { Style::new() } else { fg(*LINE) };
            if form.in_bounds(day) && days.contains(&day) {
                style = fg(color).bg(tint).bold();
            }
            if focused && day == cursor {
                style = Style::new().fg(*BACKGROUND).bg(*ACCENT).bold();
            }
            buf.set_string(x + column * 4, area.y + 9 + week, format!("{:>2}", day.day()), style);
        }
    }

    let help = match form.focus {
        Field::Name => "",
        Field::Start | Field::End | Field::Deadline => {
            "Type a date, or use ↑ ↓ to change it by a day."
        }
        Field::Vacation => "Arrows move, Space marks a day, PgUp/PgDn change month.",
        Field::OnCall if form.range_start.is_some() => "Now press Space on the last day.",
        Field::OnCall => "Space marks the first and last day, or clears a marked range.",
    };
    let buf = frame.buffer_mut();
    buf.set_stringn(area.x, area.y + 15, help, area.width.into(), fg(*MUTED));
    if let Some(error) = &form.error {
        buf.set_stringn(area.x, area.y + 16, error, area.width.into(), fg(*ERROR));
    }
    let save = if form.editing { "save" } else { "create" };
    let hints = key_hints(&[("Tab", "next field"), ("Enter", save), ("Esc", "cancel")]);
    frame.render_widget(Paragraph::new(hints), line(17));
}

fn draw_prompt(frame: &mut Frame, prompt: &Prompt) {
    let (title, label) = match prompt.kind {
        PromptKind::Import => ("Import CSV", "Path of the file, or drop it on this window:"),
        PromptKind::Export => ("Export CSV", "Save as:"),
    };
    let area = dialog(frame, title, 68, 7);
    frame.buffer_mut().set_string(area.x, area.y, label, fg(*MUTED));
    draw_input(frame, &prompt.path, Rect { y: area.y + 1, height: 1, ..area }, true, "");
    if let Some(error) = &prompt.error {
        let lines: Vec<Line> = wrap(error, area.width.into()).into_iter().map(Line::from).collect();
        let area = Rect { y: area.y + 2, height: 2, ..area };
        frame.render_widget(Paragraph::new(lines).style(fg(*ERROR)), area);
    }
    let save = if matches!(prompt.kind, PromptKind::Import) { "import" } else { "export" };
    let hints = key_hints(&[("Enter", save), ("Esc", "cancel")]);
    frame.render_widget(Paragraph::new(hints), Rect { y: area.y + 4, height: 1, ..area });
}

fn draw_confirm(frame: &mut Frame, app: &App) {
    let Some(timeline) = app.current() else { return };
    let area = dialog(frame, "Delete timeline", 56, 5);
    let name = truncate(&timeline.details.name, 24);
    let lines = vec![
        Line::from(format!("Delete \"{name}\" and everything in it?")),
        Line::default(),
        key_hints(&[("y", "delete"), ("any other key", "keep it")]),
    ];
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_help(frame: &mut Frame) {
    const LEFT: &[(&str, &str)] = &[
        ("", "Moving"),
        ("Arrows", "Select a cell"),
        ("Tab", "Next cell"),
        ("j  k", "Next, previous week"),
        ("t", "Today"),
        ("d", "Deadline"),
        ("Home End", "First, last day"),
        ("", ""),
        ("", "Writing"),
        ("Enter", "Edit the cell"),
        ("a", "Add a task"),
        ("w", "This week's tasks"),
        ("l", "Today's log"),
        ("s", "Change a task's status"),
    ];
    const RIGHT: &[(&str, &str)] = &[
        ("", "While editing"),
        ("Esc", "Leave the cell"),
        ("Enter", "Next task or line"),
        ("Tab", "Next cell"),
        ("Ctrl+N", "Next day or week"),
        ("", ""),
        ("", "Timelines"),
        ("[  ]", "Previous, next"),
        ("n  y  e", "New, clone, edit"),
        ("x", "Delete"),
        ("g", "Graph of the work"),
        ("i  o", "Import, export CSV"),
        ("m", "Show or hide menu"),
        ("c", "Light or dark colors"),
        ("q", "Quit"),
    ];
    let area = dialog(frame, "Keys", 68, 19);
    let buf = frame.buffer_mut();
    for (x, entries) in [(area.x, LEFT), (area.x + 34, RIGHT)] {
        for (index, (key, action)) in entries.iter().enumerate() {
            let y = area.y + index as u16;
            if key.is_empty() {
                buf.set_string(x, y, action, Modifier::BOLD);
            } else {
                buf.set_string(x, y, key, fg(*ACCENT));
                buf.set_string(x + 10, y, action, fg(*TEXT));
            }
        }
    }
    let hint = Rect { y: area.y + 16, height: 1, ..area };
    frame.render_widget(Paragraph::new(key_hints(&[("Esc", "close")])), hint);
}

/// Lines of the hours planned and completed so far, week by week.
fn draw_graph(frame: &mut Frame, app: &App) {
    let Some(timeline) = app.current() else { return };
    let weeks = timeline.progress(app.today);
    let planned: Vec<usize> = weeks.iter().map(|week| week.planned).collect();
    let completed: Vec<usize> = weeks.iter().map_while(|week| week.completed).collect();
    let total = planned.last().copied().unwrap_or(0);
    let done = completed.last().copied().unwrap_or(0);

    let window = frame.area();
    let (width, height) = ((window.width - 4).min(120), (window.height - 2).min(28));
    let area = dialog(frame, "Planned and completed work", width, height);
    let hint = Rect { y: area.bottom() - 1, height: 1, ..area };
    frame.render_widget(Paragraph::new(key_hints(&[("Esc", "close")])), hint);
    let note = Line::from(Span::styled("Running total, 1 hour per task", fg(*MUTED)));
    frame.render_widget(note.alignment(Alignment::Right), hint);
    if total == 0 {
        let text = "No tasks yet. Press a in the table to add one.";
        let middle = Rect { y: area.y + area.height / 2, height: 1, ..area };
        frame.render_widget(Paragraph::new(text).alignment(Alignment::Center), middle);
        return;
    }
    // Their marks differ too, for those who can't tell the colors apart.
    let lines = [("●", *PLANNED, &planned), ("◆", *DONE, &completed)];
    let legend = Line::from(vec![
        Span::styled(lines[0].0, fg(lines[0].1)),
        Span::raw(format!(" Planned {}     ", plural(total as i64, "hour"))),
        Span::styled(lines[1].0, fg(lines[1].1)),
        Span::raw(format!(" Completed {}", plural(done as i64, "hour"))),
    ]);
    frame.render_widget(legend, Rect { height: 1, ..area });

    // The scale's numbers are on the left, the weeks below. The rows above and below the
    // plot have room for the values of the highest and lowest points.
    let left = 6;
    let plot = Rect {
        x: area.x + left,
        y: area.y + 3,
        width: area.width - left - 2,
        height: area.height - 7,
    };
    let step = tick_step(total);
    let top = total.next_multiple_of(step);
    let row = |hours: usize| {
        let from_bottom = (hours * usize::from(plot.height - 1) + top / 2) / top;
        plot.bottom() - 1 - from_bottom as u16
    };
    let buf = frame.buffer_mut();
    buf.set_string(area.x, plot.y - 1, "Hours", fg(*MUTED));
    for tick in (0..=top).step_by(step) {
        let y = row(tick);
        buf.set_string(area.x, y, format!("{tick:>4}"), fg(*MUTED));
        buf.set_string(plot.x, y, "─".repeat(plot.width.into()), fg(*LINE));
    }

    let spacing = f64::from(plot.width - 1) / (weeks.len().max(2) - 1) as f64;
    let column = |index: usize| {
        let offset = if weeks.len() == 1 { spacing / 2.0 } else { index as f64 * spacing };
        plot.x + offset.round() as u16
    };
    buf.set_string(area.x, plot.bottom() + 1, "WW", fg(*MUTED));
    let this_week = weeks.iter().position(|week| week.week == week_start(app.today));
    if let Some(index) = this_week {
        for y in plot.y..plot.bottom() {
            buf.set_string(column(index), y, "┊", fg(*ACCENT));
        }
    }
    // As many week numbers as fit with a space between them.
    let every = (4.0 / spacing).ceil().max(1.0) as usize;
    for (index, week) in weeks.iter().enumerate() {
        // This week's number always shows, in place of any too close to it.
        let is_now = this_week == Some(index);
        let near_now = this_week.is_some_and(|now| now.abs_diff(index) < every);
        if is_now || (index % every == 0 && !near_now) {
            let style = if is_now { fg(*ACCENT).bold() } else { fg(*MUTED) };
            let number = week.week.iso_week().week();
            let x = column(index) - u16::from(number > 9);
            buf.set_string(x, plot.bottom() + 1, number.to_string(), style);
        }
    }

    // Long timelines have no room for more than the lines.
    let has_points = spacing >= 2.0 || weeks.len() == 1;
    // One unit is one cell. A line meets the middle of each point's cell, or without
    // points runs exactly, which is smoother.
    let point = |(index, hours): (usize, &usize)| {
        let (x, y) = if has_points {
            (f64::from(column(index) - plot.x), f64::from(plot.bottom() - 1 - row(*hours)))
        } else {
            let height = f64::from(plot.height - 1);
            (index as f64 * spacing, *hours as f64 * height / top as f64)
        };
        (x + 0.5, y + 0.5)
    };
    for (mark, color, hours) in lines {
        let points: Vec<_> = hours.iter().enumerate().map(point).collect();
        let line = Plot::default()
            .background_color(*PANEL)
            .marker(Marker::Braille)
            .x_bounds([0.0, plot.width.into()])
            .y_bounds([0.0, plot.height.into()])
            .paint(|context| {
                for pair in points.windows(2) {
                    let ((x1, y1), (x2, y2)) = (pair[0], pair[1]);
                    context.draw(&PlotLine { x1, y1, x2, y2, color });
                }
            });
        frame.render_widget(line, plot);
        if has_points {
            for (index, hours) in hours.iter().enumerate() {
                frame.buffer_mut().set_string(column(index), row(*hours), mark, fg(color));
            }
        }
    }

    if spacing < 4.0 && weeks.len() > 1 {
        return;
    }
    // The higher value is above its point and the lower one below. Equal ones show once.
    let buf = frame.buffer_mut();
    let mut label = |index: usize, hours: usize, is_above: bool, color: Color| {
        let text = hours.to_string();
        let y = if is_above { row(hours) - 1 } else { row(hours) + 1 };
        buf.set_string(column(index) - text.len() as u16 / 2, y, text, fg(color).bold());
    };
    for (index, planned) in planned.iter().enumerate() {
        let completed = completed.get(index).filter(|completed| *completed != planned);
        let is_ahead = completed.is_some_and(|completed| completed > planned);
        label(index, *planned, !is_ahead, *PLANNED);
        if let Some(completed) = completed {
            label(index, *completed, is_ahead, *DONE);
        }
    }
}

/// A round distance between the lines of a scale up to `most`, for at most five of them above zero.
fn tick_step(most: usize) -> usize {
    let mut unit = 1;
    loop {
        for step in [unit, 2 * unit, 5 * unit] {
            if most.div_ceil(step) <= 5 {
                return step;
            }
        }
        unit *= 10;
    }
}

fn truncate(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_string();
    }
    let mut result = String::new();
    for c in text.chars() {
        if result.width() + c.to_string().width() + 1 > width {
            break;
        }
        result.push(c);
    }
    result + "…"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_emoji_in_one_piece() {
        let area = Rect::new(0, 0, 4, 1);
        let old = Buffer::with_lines(["abcd"]);
        let mut new = Buffer::empty(area);
        new.set_string(1, 0, "☀\u{fe0f}", Style::new());
        keep_emoji_whole(&mut new);
        let drawn: Vec<_> = old.diff(&new).iter().map(|(x, ..)| *x).collect();
        assert_eq!(drawn, [0, 1, 3]);
        // Both columns are redrawn once the emoji is gone.
        let drawn: Vec<_> = new.diff(&old).iter().map(|(x, ..)| *x).collect();
        assert_eq!(drawn, [0, 1, 2, 3]);

        // Half covered by something else, it is left out.
        new[(2, 0)].set_symbol("│");
        new[(1, 0)].diff_option = CellDiffOption::None;
        keep_emoji_whole(&mut new);
        assert_eq!(new[(1, 0)].symbol(), " ");
    }
}

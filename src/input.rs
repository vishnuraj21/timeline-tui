//! Evens out how terminals report input, so the app sees the same on every system.

use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// Tidies a batch of events that were all waiting at the same moment.
pub fn normalize(events: Vec<Event>) -> Vec<Event> {
    // Windows also reports when keys are let go.
    let is_release =
        |event: &Event| matches!(event, Event::Key(key) if key.kind == KeyEventKind::Release);
    let events = events.into_iter().filter(|event| !is_release(event)).collect();
    if cfg!(windows) { join_pastes(alt_gr_as_text(events)) } else { events }
}

/// Windows reports AltGr as Ctrl+Alt, but it types characters such as `@` and `[`.
fn alt_gr_as_text(mut events: Vec<Event>) -> Vec<Event> {
    let alt_gr = KeyModifiers::CONTROL | KeyModifiers::ALT;
    for event in &mut events {
        if let Event::Key(key) = event
            && matches!(key.code, KeyCode::Char(_))
            && key.modifiers.contains(alt_gr)
        {
            key.modifiers -= alt_gr;
        }
    }
    events
}

fn typed_char(event: &Event) -> Option<char> {
    let Event::Key(KeyEvent { code, modifiers, .. }) = event else { return None };
    if !(*modifiers - KeyModifiers::SHIFT).is_empty() {
        return None;
    }
    match code {
        KeyCode::Char(c) => Some(*c),
        KeyCode::Enter => Some('\n'),
        KeyCode::Tab => Some('\t'),
        _ => None,
    }
}

/// Windows delivers pasted text as key presses. Nobody types past an Enter within
/// one batch, so text like that is a paste, and its Enter must not submit a form.
fn join_pastes(events: Vec<Event>) -> Vec<Event> {
    let mut result = Vec::new();
    let mut rest = events.as_slice();
    while !rest.is_empty() {
        let text: String = rest.iter().map_while(typed_char).collect();
        let length = text.chars().count();
        if text.trim_end_matches('\n').contains('\n') {
            result.push(Event::Paste(text));
            rest = &rest[length..];
        } else {
            let (keys, others) = rest.split_at(length.max(1));
            result.extend_from_slice(keys);
            rest = others;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(text: &str) -> Vec<Event> {
        let code = |c| if c == '\n' { KeyCode::Enter } else { KeyCode::Char(c) };
        text.chars().map(|c| Event::Key(code(c).into())).collect()
    }

    #[test]
    fn drops_key_releases() {
        let mut release = KeyEvent::from(KeyCode::Char('a'));
        release.kind = KeyEventKind::Release;
        let mut events = keys("a");
        events.push(Event::Key(release));
        assert_eq!(normalize(events), keys("a"));
    }

    #[test]
    fn joins_pasted_lines_but_not_typing() {
        assert_eq!(join_pastes(keys("one\ntwo\n")), [Event::Paste("one\ntwo\n".into())]);
        for typed in ["one", "one\n", "\n", ""] {
            assert_eq!(join_pastes(keys(typed)), keys(typed));
        }
        // Other keys and events stay in order around a paste.
        let (resize, up) = (Event::Resize(80, 24), Event::Key(KeyCode::Up.into()));
        let mut events = vec![up.clone()];
        events.extend(keys("a\nb"));
        events.extend([resize.clone(), up.clone()]);
        assert_eq!(join_pastes(events), [up.clone(), Event::Paste("a\nb".into()), resize, up]);
    }

    #[test]
    fn alt_gr_types_characters() {
        let press = |c, modifiers| vec![Event::Key(KeyEvent::new(KeyCode::Char(c), modifiers))];
        let alt_gr = KeyModifiers::CONTROL | KeyModifiers::ALT;
        assert_eq!(alt_gr_as_text(press('@', alt_gr)), press('@', KeyModifiers::NONE));
        let ctrl = press('n', KeyModifiers::CONTROL);
        assert_eq!(alt_gr_as_text(ctrl.clone()), ctrl);
    }
}

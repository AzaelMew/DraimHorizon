use std::sync::Mutex;

pub const ENTER_KEYS: [&str; 2] = ["key.keyboard.enter", "key.keyboard.keypad.enter"];

#[derive(Clone, Debug, PartialEq)]
struct Typed {
    value: String,
    commands: bool,
    messages: bool,
}

static TYPED: Mutex<Option<Typed>> = Mutex::new(None);

fn typed<T>(f: impl FnOnce(&mut Option<Typed>) -> T) -> T {
    f(&mut TYPED.lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn observe(value: &str, commands: bool, messages: bool) {
    typed(|t| {
        *t = Some(Typed {
            value: value.to_owned(),
            commands,
            messages,
        })
    });
}

pub fn clear() {
    typed(|t| *t = None);
}

pub fn submitted(team: bool) -> Option<String> {
    typed(Option::take).and_then(|t| line(&t.value, t.commands, t.messages, team))
}

fn line(value: &str, commands: bool, messages: bool, team: bool) -> Option<String> {
    let line = normalize(value);
    let allowed = if line.starts_with('/') || team { commands } else { messages };
    (!line.is_empty() && allowed).then_some(line)
}

fn java_whitespace(c: char) -> bool {
    (c.is_whitespace() && !matches!(c, '\u{85}' | '\u{a0}' | '\u{2007}' | '\u{202f}'))
        || ('\u{1c}'..='\u{1f}').contains(&c)
}

pub fn normalize(message: &str) -> String {
    let trimmed = message.trim_matches(|c: char| c <= ' ');
    let mut out = String::with_capacity(trimmed.len());
    let mut space = false;
    for c in trimmed.chars() {
        if java_whitespace(c) {
            space = !out.is_empty();
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(c);
        }
    }
    let mut units = 0;
    for (byte, c) in out.char_indices() {
        units += c.len_utf16();
        if units > 256 {
            out.truncate(byte);
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_trims_collapses_and_cuts_to_the_packet_limit() {
        assert_eq!(normalize("  /msg   Alex \t hi  "), "/msg Alex hi");
        assert_eq!(normalize("a\u{a0}b"), "a\u{a0}b");
        let long = "😀".repeat(129);
        assert_eq!(normalize(&long).encode_utf16().count(), 256);
    }

    #[test]
    fn submitted_follows_chat_abilities_and_is_taken_once() {
        observe(" /tell Alex hi ", true, false);
        assert_eq!(submitted(false).as_deref(), Some("/tell Alex hi"));
        assert_eq!(submitted(false), None);
        observe("/msg Alex hi", false, true);
        assert_eq!(submitted(false), None);
        observe("hello", true, false);
        assert_eq!(submitted(false), None);
        observe("   ", true, true);
        assert_eq!(submitted(false), None);
        observe("hello", true, false);
        assert_eq!(submitted(true).as_deref(), Some("hello"));
        observe("hello", false, true);
        assert_eq!(submitted(true), None);
        observe("/claims", true, true);
        clear();
        assert_eq!(submitted(false), None);
    }
}

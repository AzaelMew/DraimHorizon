pub const PREFIX: &str = "[DHT1] ";
pub const MAX_CHARS: usize = 120;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typing {
    Text(String),
    Stopped,
}
pub fn encode(typing: &Typing) -> String {
    match typing {
        Typing::Text(text) => format!("{PREFIX}1 {text}"),
        Typing::Stopped => format!("{PREFIX}0"),
    }
}
pub fn decode(body: &str) -> Option<Typing> {
    let rest = body.strip_prefix(PREFIX)?;
    if rest == "0" {
        return Some(Typing::Stopped);
    }
    let text = clean(rest.strip_prefix("1 ")?);
    (!text.is_empty()).then_some(Typing::Text(text))
}
pub fn clean(text: &str) -> String {
    let chars: Vec<char> = text
        .chars()
        .filter(|c| !c.is_control() && *c != '§')
        .collect();
    let start = chars.len().saturating_sub(MAX_CHARS);
    chars[start..].iter().collect::<String>().trim().to_owned()
}
fn is_command(draft: &str, prefix: &str) -> bool {
    let line = draft.trim_start_matches(|c: char| {
        c.is_whitespace()
            || c.is_control()
            || matches!(c, '§' | '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}')
    });
    let mut chars = line.chars();
    let first = chars.next();
    matches!(first, Some('/' | '／' | '\\' | '#'))
        || (!prefix.trim().is_empty() && line.starts_with(prefix.trim()))
        || line.to_ascii_lowercase().starts_with("@baritone")
        || (matches!(first, Some('.' | '!' | '$' | '&' | ';' | '%' | '~' | '^'))
            && chars.next().is_some_and(char::is_alphabetic))
}
#[derive(Default)]
pub struct Draft {
    private: bool,
}
impl Draft {
    pub fn share(&mut self, draft: &str, prefix: &str) -> Option<String> {
        if draft.trim().is_empty() {
            self.private = false;
            return None;
        }
        self.private |= is_command(draft, prefix);
        if self.private {
            return None;
        }
        Some(clean(draft)).filter(|text| !text.is_empty())
    }
}
pub fn tail_that_fits(text: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(text) {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    for start in 1..chars.len() {
        let shown = format!("…{}", chars[start..].iter().collect::<String>());
        if fits(&shown) {
            return shown;
        }
    }
    "…".to_owned()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn share(draft: &str, prefix: &str) -> Option<String> {
        Draft::default().share(draft, prefix)
    }
    #[test]
    fn no_kind_of_command_is_shared() {
        for command in [
            "/",
            "/login hunter2",
            "   /msg x",
            "\u{200b}/msg x",
            "\u{7}/msg x",
            "／msg x",
            "\\stop",
            "#goto 100 64 -200",
            "#",
            "@baritone goto 1 2",
            ".friend add Alex",
            "!home",
            "$balance",
        ] {
            assert_eq!(share(command, ""), None, "{command}");
        }
        let long = format!("/msg Alex {}", "x".repeat(400));
        assert_eq!(share(&long, ""), None);
        assert_eq!(share("=goto 1 2", "="), None);
        assert_eq!(share("bot mine", "bot "), None);
    }
    #[test]
    fn ordinary_messages_are_shared() {
        for text in [
            "hej",
            "...what",
            "!!!",
            "$50 for it",
            "~50 blocks",
            "@Alex hi",
            ":D",
            "=goto 1 2",
            "a/b #1",
        ] {
            assert_eq!(share(text, "").as_deref(), Some(text));
        }
        assert_eq!(share("   ", ""), None);
    }
    #[test]
    fn a_command_stays_private_until_the_box_is_empty() {
        let mut draft = Draft::default();
        assert_eq!(draft.share("/login hunter2", ""), None);
        assert_eq!(draft.share("login hunter2", ""), None);
        assert_eq!(draft.share("", ""), None);
        assert_eq!(draft.share("hello", "").as_deref(), Some("hello"));
        assert_eq!(draft.share("/hello", ""), None);
    }
    #[test]
    fn messages_round_trip_and_commands_stay_private() {
        let t = Typing::Text("cześć, co tam?".into());
        assert_eq!(decode(&encode(&t)), Some(t));
        assert_eq!(decode(&encode(&Typing::Stopped)), Some(Typing::Stopped));
        assert_eq!(decode("[DHT1] 1 "), None);
        assert_eq!(decode("[DHP1] [\"s\"]"), None);
        assert_eq!(decode("[DHT1] 1 a\u{7}b"), Some(Typing::Text("ab".into())));
        assert_eq!(clean(&"x".repeat(500)).chars().count(), MAX_CHARS);
        assert!(encode(&Typing::Text(clean(&"ż".repeat(500)))).len() <= 1024);
        assert_eq!(tail_that_fits("abcdef", |t| t.chars().count() <= 4), "…def");
        assert_eq!(tail_that_fits("ab", |t| t.chars().count() <= 4), "ab");
    }
}

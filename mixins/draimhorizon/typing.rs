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
pub fn shareable(draft: &str) -> Option<String> {
    let text = clean(draft);
    (!text.is_empty() && !draft.trim_start().starts_with('/')).then_some(text)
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
    #[test]
    fn messages_round_trip_and_commands_stay_private() {
        let t = Typing::Text("cześć, co tam?".into());
        assert_eq!(decode(&encode(&t)), Some(t));
        assert_eq!(decode(&encode(&Typing::Stopped)), Some(Typing::Stopped));
        assert_eq!(decode("[DHT1] 1 "), None);
        assert_eq!(decode("[DHP1] [\"s\"]"), None);
        assert_eq!(decode("[DHT1] 1 a\u{7}b"), Some(Typing::Text("ab".into())));
        assert_eq!(shareable("/login hunter2"), None);
        assert_eq!(shareable("   /msg x"), None);
        assert_eq!(shareable("   "), None);
        assert_eq!(shareable("hej"), Some("hej".into()));
        assert_eq!(clean(&"x".repeat(500)).chars().count(), MAX_CHARS);
        assert!(encode(&Typing::Text(clean(&"ż".repeat(500)))).len() <= 1024);
        assert_eq!(tail_that_fits("abcdef", |t| t.chars().count() <= 4), "…def");
        assert_eq!(tail_that_fits("ab", |t| t.chars().count() <= 4), "ab");
    }
}

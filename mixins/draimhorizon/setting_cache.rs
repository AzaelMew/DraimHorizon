use std::{
    cell::RefCell,
    collections::HashMap,
    time::{Duration, Instant},
};
const TTL: Duration = Duration::from_secs(1);
const DIRECT: [&str; 2] = ["deepl_api_key", "translation_preferences"];
type Entries = HashMap<(String, String), (Instant, Option<String>)>;
thread_local! {
    static CACHE: RefCell<Entries> = RefCell::new(HashMap::new());
}
pub fn get(owner: &str, key: &str, read: impl FnOnce() -> Option<String>) -> Option<String> {
    get_at(Instant::now(), owner, key, read)
}
fn get_at(
    now: Instant,
    owner: &str,
    key: &str,
    read: impl FnOnce() -> Option<String>,
) -> Option<String> {
    if DIRECT.contains(&key) {
        return read();
    }
    let slot = (owner.to_owned(), key.to_owned());
    if let Some(value) = CACHE.with(|c| {
        c.borrow()
            .get(&slot)
            .filter(|(at, _)| now.saturating_duration_since(*at) < TTL)
            .map(|(_, value)| value.clone())
    }) {
        return value;
    }
    let value = read();
    CACHE.with(|c| c.borrow_mut().insert(slot, (now, value.clone())));
    value
}
pub fn forget(owner: &str, key: &str) {
    CACHE.with(|c| {
        c.borrow_mut().remove(&(owner.to_owned(), key.to_owned()));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_setting_is_read_once_a_second_and_again_after_a_write() {
        let start = Instant::now();
        let read = |now, text: &str| get_at(now, "mod", "key", || Some(text.to_owned()));
        assert_eq!(read(start, "a").as_deref(), Some("a"));
        assert_eq!(read(start + TTL / 2, "b").as_deref(), Some("a"));
        assert_eq!(read(start + TTL, "b").as_deref(), Some("b"));
        forget("mod", "key");
        assert_eq!(read(start + TTL, "c").as_deref(), Some("c"));
    }
    #[test]
    fn secrets_and_files_written_elsewhere_are_never_kept() {
        for key in DIRECT {
            assert_eq!(get("mod", key, || Some("a".into())).as_deref(), Some("a"));
            assert_eq!(get("mod", key, || None), None);
        }
    }
}

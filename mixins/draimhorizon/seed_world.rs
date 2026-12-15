// Explicit, session-local world seed. Never infer a seed from an old built-in value.
use std::sync::Mutex;

pub fn parse(input: &str) -> Result<Option<i64>, &'static str> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(None);
    }
    if input.len() > 20 {
        return Err("Use a signed 64-bit integer.");
    }
    input
        .parse::<i64>()
        .map(Some)
        .map_err(|_| "Use a signed 64-bit integer.")
}

#[derive(Default)]
pub struct Selection {
    scope: String,
    seed: Option<i64>,
}
impl Selection {
    pub fn bind(&mut self, scope: &str) {
        if self.scope != scope {
            self.scope = scope.to_owned();
            self.seed = None;
        }
    }
    pub fn get(&self, scope: &str) -> Option<i64> {
        (self.scope == scope).then_some(self.seed).flatten()
    }
    pub fn apply(&mut self, scope: &str, input: &str) -> Result<(), &'static str> {
        let seed = parse(input)?;
        self.bind(scope);
        self.seed = seed;
        Ok(())
    }
}
static WORLD: Mutex<Selection> = Mutex::new(Selection {
    scope: String::new(),
    seed: None,
});
pub fn bind(scope: &str) {
    WORLD.lock().unwrap_or_else(|e| e.into_inner()).bind(scope);
}
pub fn get(scope: &str) -> Option<i64> {
    WORLD.lock().unwrap_or_else(|e| e.into_inner()).get(scope)
}
pub fn apply(scope: &str, input: &str) -> Result<(), &'static str> {
    WORLD
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .apply(scope, input)
}
pub fn reset() {
    *WORLD.lock().unwrap_or_else(|e| e.into_inner()) = Selection::default();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blank_is_unset_and_zero_and_signed_limits_are_real_seeds() {
        assert_eq!(parse(" \t"), Ok(None));
        for value in [i64::MIN, 0, i64::MAX] {
            assert_eq!(parse(&value.to_string()), Ok(Some(value)));
        }
        assert_eq!(parse(" +42 "), Ok(Some(42)));
        for invalid in [
            "1.5",
            "world",
            "9223372036854775808",
            "-9223372036854775809",
            "1\n2",
            "1e4",
        ] {
            assert!(parse(invalid).is_err());
        }
    }
    #[test]
    fn invalid_edits_do_not_replace_the_seed_and_foreign_scopes_never_read_it() {
        let mut selection = Selection::default();
        selection.bind("server#account");
        assert_eq!(selection.get("server#account"), None);
        selection.apply("server#account", "0").unwrap();
        assert!(selection.apply("server#account", "bad").is_err());
        assert_eq!(selection.get("server#account"), Some(0));
        assert_eq!(selection.get("other#account"), None);
        selection.bind("other#account");
        assert_eq!(selection.get("other#account"), None);
        assert_eq!(selection.get("server#account"), None);
        selection.apply("other#account", "-42").unwrap();
        selection.apply("other#account", "").unwrap();
        assert_eq!(selection.get("other#account"), None);
    }
}

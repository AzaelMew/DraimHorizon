// The world seed the player entered for a server (its scope: server and account). The mod has no
// built-in seed: until one is entered, the seed map and ore prediction show no locations. Seeds
// are kept per scope in `world_seeds.json` in the mod's data folder, so a seed is entered once.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

const FILE: &str = "world_seeds.json";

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

/// The entered seeds by scope.
#[derive(Default)]
pub struct Seeds {
    by_scope: BTreeMap<String, i64>,
}
impl Seeds {
    pub fn get(&self, scope: &str) -> Option<i64> {
        self.by_scope.get(scope).copied()
    }
    /// Sets (or, with a blank input, forgets) the seed of `scope`. An invalid input changes
    /// nothing.
    pub fn apply(&mut self, scope: &str, input: &str) -> Result<(), &'static str> {
        match parse(input)? {
            Some(seed) => self.by_scope.insert(scope.to_owned(), seed),
            None => self.by_scope.remove(scope),
        };
        Ok(())
    }
    pub fn to_json(&self) -> String {
        let map: serde_json::Map<String, serde_json::Value> = self
            .by_scope
            .iter()
            .map(|(scope, seed)| (scope.clone(), serde_json::Value::String(seed.to_string())))
            .collect();
        serde_json::Value::Object(map).to_string()
    }
    /// Reads `to_json`'s text; entries that are not a valid seed are skipped.
    pub fn from_json(text: &str) -> Self {
        let mut seeds = Self::default();
        if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(text)
        {
            for (scope, value) in map {
                let seed = match value {
                    serde_json::Value::String(s) => parse(&s).ok().flatten(),
                    serde_json::Value::Number(n) => n.as_i64(),
                    _ => None,
                };
                if let Some(seed) = seed {
                    seeds.by_scope.insert(scope, seed);
                }
            }
        }
        seeds
    }
}

static ROOT: OnceLock<PathBuf> = OnceLock::new();
static WORLD: Mutex<Option<Seeds>> = Mutex::new(None);

/// The mod's data folder, where the seeds are kept. Set once; later calls are ignored.
pub fn init(root: PathBuf) {
    let _ = ROOT.set(root);
}
fn with<R>(f: impl FnOnce(&mut Seeds) -> R) -> R {
    let mut world = WORLD.lock().unwrap_or_else(|e| e.into_inner());
    let seeds = world.get_or_insert_with(|| {
        ROOT.get()
            .and_then(|root| std::fs::read_to_string(root.join(FILE)).ok())
            .map(|text| Seeds::from_json(&text))
            .unwrap_or_default()
    });
    f(seeds)
}
/// Kept for callers of the session-only version: the seeds stay per scope.
pub fn bind(_scope: &str) {}
pub fn get(scope: &str) -> Option<i64> {
    with(|seeds| seeds.get(scope))
}
/// Sets (or, blank, forgets) the seed of `scope` and saves the seeds.
pub fn apply(scope: &str, input: &str) -> Result<(), &'static str> {
    let json = with(|seeds| seeds.apply(scope, input).map(|()| seeds.to_json()))?;
    if let Some(root) = ROOT.get() {
        let _ = std::fs::create_dir_all(root).and_then(|()| std::fs::write(root.join(FILE), json));
    }
    Ok(())
}
/// Reads the seeds again from disk on next use.
pub fn reset() {
    *WORLD.lock().unwrap_or_else(|e| e.into_inner()) = None;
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
    fn seeds_are_per_scope_survive_a_save_and_bad_input_changes_nothing() {
        let mut seeds = Seeds::default();
        assert_eq!(seeds.get("server#account"), None);
        seeds
            .apply("server#account", "-1732367075472130528")
            .unwrap();
        assert!(seeds.apply("server#account", "bad").is_err());
        assert_eq!(seeds.get("server#account"), Some(-1732367075472130528));
        assert_eq!(seeds.get("other#account"), None);
        let again = Seeds::from_json(&seeds.to_json());
        assert_eq!(again.get("server#account"), Some(-1732367075472130528));
        let mut again = again;
        again.apply("server#account", "  ").unwrap();
        assert_eq!(again.get("server#account"), None);
    }
}

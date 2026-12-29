// Server panel preferences and the coin amounts read from server sale messages.
use claim_borders_relay_client::translation::Language;
use serde_json::{Value, json};
use std::collections::BTreeMap;
pub type Coins = i64; // hundredths of a coin; calculations never use binary floats.
pub const MAX: Coins = 100_000_000_000_000;
pub fn money(raw: &str) -> Option<Coins> {
    let s = raw.trim().trim_start_matches('+').replace(',', "");
    if s.is_empty() || s.len() > 20 {
        return None;
    }
    let (whole, fraction) = s.split_once('.').unwrap_or((&s, ""));
    if whole.is_empty()
        || !whole.bytes().all(|c| c.is_ascii_digit())
        || fraction.len() > 2
        || !fraction.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let w = whole.parse::<i64>().ok()?.checked_mul(100)?;
    let f = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<i64>().ok()? * 10,
        _ => fraction.parse::<i64>().ok()?,
    };
    w.checked_add(f).filter(|v| *v <= MAX)
}
#[derive(Clone, Copy)]
pub struct Setting {
    pub key: &'static str,
    pub label: &'static str,
    pub label_en: &'static str,
    pub group: u8,
    pub min: i64,
    pub max: i64,
    pub step: i64,
    pub default: i64,
}
impl Setting {
    pub fn is_toggle(&self) -> bool {
        self.min == 0 && self.max == 1 && self.step == 1
    }
    pub fn is_choice(&self) -> bool {
        self.key == "sidebar_corner"
    }
    pub fn value_label(&self, value: i64, language: Language) -> String {
        if self.is_toggle() {
            return if value != 0 {
                language.text("вкл.", "on")
            } else {
                language.text("выкл.", "off")
            }
            .into();
        }
        if self.is_choice() {
            return [
                language.text("Сверху слева", "Top left"),
                language.text("Сверху справа", "Top right"),
                language.text("Снизу слева", "Bottom left"),
                language.text("Снизу справа", "Bottom right"),
            ][value.clamp(0, 3) as usize]
                .into();
        }
        let unit = match self.key {
            "tab_opacity" | "sidebar_scale" | "sidebar_opacity" => "%",
            "sidebar_width" => language.text("пкс", "px"),
            _ => "",
        };
        if unit == "%" {
            format!("{value}%")
        } else if unit.is_empty() {
            value.to_string()
        } else {
            format!("{value} {unit}")
        }
    }
}
pub const SETTINGS: &[Setting] = &[
    Setting {
        key: "sidebar_tps",
        label: "Частота тиков сервера в боковой панели",
        label_en: "Server tick rate in sidebar",
        group: 5,
        min: 0,
        max: 1,
        step: 1,
        default: 1,
    },
    Setting {
        key: "tab_tps",
        label: "Частота тиков сервера в списке игроков",
        label_en: "Server tick rate in player list",
        group: 6,
        min: 0,
        max: 1,
        step: 1,
        default: 1,
    },
    Setting {
        key: "tab_opacity",
        label: "Непрозрачность списка игроков",
        label_en: "Player list opacity",
        group: 6,
        min: 10,
        max: 90,
        step: 5,
        default: 42,
    },
    Setting {
        key: "custom_sidebar",
        label: "Оформление боковой панели",
        label_en: "Custom sidebar",
        group: 5,
        min: 0,
        max: 1,
        step: 1,
        default: 1,
    },
    Setting {
        key: "sidebar_width",
        label: "Ширина боковой панели",
        label_en: "Sidebar width",
        group: 5,
        min: 140,
        max: 320,
        step: 20,
        default: 200,
    },
    Setting {
        key: "sidebar_scale",
        label: "Масштаб боковой панели",
        label_en: "Sidebar scale",
        group: 5,
        min: 65,
        max: 125,
        step: 5,
        default: 90,
    },
    Setting {
        key: "sidebar_opacity",
        label: "Непрозрачность боковой панели",
        label_en: "Sidebar opacity",
        group: 5,
        min: 0,
        max: 100,
        step: 10,
        default: 42,
    },
    Setting {
        key: "sidebar_corner",
        label: "Положение боковой панели",
        label_en: "Sidebar position",
        group: 5,
        min: 0,
        max: 3,
        step: 1,
        default: 1,
    },
    Setting {
        key: "custom_tab",
        label: "Оформление списка игроков",
        label_en: "Custom player list",
        group: 6,
        min: 0,
        max: 1,
        step: 1,
        default: 1,
    },
    Setting {
        key: "tab_columns",
        label: "Число колонок",
        label_en: "Column count",
        group: 6,
        min: 1,
        max: 3,
        step: 1,
        default: 3,
    },
    Setting {
        key: "tab_ping",
        label: "Пинг игроков",
        label_en: "Player ping",
        group: 6,
        min: 0,
        max: 1,
        step: 1,
        default: 1,
    },
    Setting {
        key: "tab_friends",
        label: "Друзья первыми",
        label_en: "Friends first",
        group: 6,
        min: 0,
        max: 1,
        step: 1,
        default: 1,
    },
    Setting {
        key: "tab_distance",
        label: "Расстояние до видимых друзей",
        label_en: "Distance to visible friends",
        group: 6,
        min: 0,
        max: 1,
        step: 1,
        default: 1,
    },
    Setting {
        key: "hide_sidebar",
        label: "Скрывать боковую панель сервера",
        label_en: "Hide server sidebar",
        group: 5,
        min: 0,
        max: 1,
        step: 1,
        default: 0,
    },
    Setting {
        key: "quiet",
        label: "Скрывать служебные ответы команд",
        label_en: "Hide routine command replies",
        group: 0,
        min: 0,
        max: 1,
        step: 1,
        default: 1,
    },
];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preferences {
    values: BTreeMap<String, i64>,
}
impl Preferences {
    pub fn get(&self, key: &str) -> i64 {
        self.values.get(key).copied().unwrap_or_else(|| {
            SETTINGS
                .iter()
                .find(|s| s.key == key)
                .map_or(0, |s| s.default)
        })
    }
    pub fn flag(&self, key: &str) -> bool {
        self.get(key) != 0
    }
    pub fn adjust(&mut self, key: &str, dir: i64) {
        if let Some(s) = SETTINGS.iter().find(|s| s.key == key) {
            let n = if s.max == 1 {
                1 - self.get(key)
            } else {
                self.get(key)
                    .saturating_add(dir * s.step)
                    .clamp(s.min, s.max)
            };
            self.values.insert(key.into(), n);
        }
    }
    pub fn encode(&self) -> String {
        json!({"schema":1,"values":self.values}).to_string()
    }
    pub fn decode(raw: &str) -> Result<Self, String> {
        if raw.len() > 8192 {
            return Err("economy settings too large".into());
        }
        let v: Value = serde_json::from_str(raw).map_err(|_| "invalid economy settings")?;
        if v["schema"] != 1 {
            return Err("unknown economy settings".into());
        }
        let mut p = Self::default();
        for s in SETTINGS {
            if let Some(n) = v["values"][s.key].as_i64() {
                p.values.insert(s.key.into(), n.clamp(s.min, s.max));
            }
        }
        Ok(p)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn setting_values_have_localized_states_units_and_corner_names() {
        let setting = |key| SETTINGS.iter().find(|setting| setting.key == key).unwrap();
        for s in SETTINGS {
            assert_eq!(
                s.is_toggle(),
                s.max == 1,
                "boolean metadata changed for {}",
                s.key
            );
            assert!(!s.label.is_empty() && !s.label_en.is_empty());
        }
        assert_eq!(
            setting("custom_tab").value_label(0, Language::Russian),
            "выкл."
        );
        assert_eq!(
            setting("custom_tab").value_label(1, Language::English),
            "on"
        );
        assert_eq!(
            setting("tab_opacity").value_label(42, Language::English),
            "42%"
        );
        assert_eq!(
            setting("sidebar_width").value_label(220, Language::Russian),
            "220 пкс"
        );
        assert_eq!(
            setting("tab_columns").value_label(3, Language::English),
            "3"
        );
        for (value, ru, en) in [
            (0, "Сверху слева", "Top left"),
            (1, "Сверху справа", "Top right"),
            (2, "Снизу слева", "Bottom left"),
            (3, "Снизу справа", "Bottom right"),
        ] {
            assert_eq!(
                setting("sidebar_corner").value_label(value, Language::Russian),
                ru
            );
            assert_eq!(
                setting("sidebar_corner").value_label(value, Language::English),
                en
            );
        }
    }
    #[test]
    fn english_settings_have_no_russian_text() {
        let cyr = |t: &str| t.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c));
        assert!(SETTINGS.iter().all(|s| !cyr(s.label_en)));
    }
    #[test]
    fn decimal_amounts_are_exact() {
        assert_eq!(money("1.99"), Some(199));
        assert_eq!(money("2,000.50"), Some(200050));
        assert_eq!(money("1.999"), None);
    }
    #[test]
    fn saved_trading_keys_are_dropped_and_panel_settings_survive() {
        let old = r#"{"schema":1,"values":{"custom_auction":0,"min_profit":50,"sidebar_width":260,"custom_tab":0,"quiet":0}}"#;
        let p = Preferences::decode(old).unwrap();
        assert_eq!(p.get("sidebar_width"), 260);
        assert!(!p.flag("custom_tab") && !p.flag("quiet"));
        assert!(!p.encode().contains("custom_auction") && !p.encode().contains("min_profit"));
    }
}

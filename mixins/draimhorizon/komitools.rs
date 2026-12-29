#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    Peek,
    Esp,
    Aura,
    Anchors,
    Elytra,
    ShareTyping,
    ShowTyping,
    /// The free camera (Sunrise): the picture leaves the player.
    Freecam,
}
impl Switch {
    pub const ALL: [Self; 8] = [
        Self::Peek,
        Self::Esp,
        Self::Aura,
        Self::Anchors,
        Self::Elytra,
        Self::ShareTyping,
        Self::ShowTyping,
        Self::Freecam,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Self::Peek => "komitools_chest_peek",
            Self::Esp => "komitools_chest_esp",
            Self::Aura => "komitools_crystal_aura",
            Self::Anchors => "komitools_anchor_aura",
            Self::Elytra => "komitools_elytra_no_cape",
            Self::ShareTyping => "komitools_share_typing",
            Self::ShowTyping => "komitools_show_typing",
            Self::Freecam => "komitools_freecam",
        }
    }
    pub fn read(self, value: Option<&str>) -> bool {
        match value.map(str::trim) {
            Some("true") => true,
            Some("false") => false,
            _ => matches!(self, Self::Anchors | Self::ShowTyping),
        }
    }
    pub fn needs_consent(self) -> bool {
        matches!(self, Self::Esp | Self::Aura)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    EspRadius,
    AuraSpeed,
    AuraAggression,
    /// The free camera's speed, in blocks per second.
    FreecamSpeed,
}
impl Level {
    pub fn key(self) -> &'static str {
        match self {
            Self::EspRadius => "komitools_chest_esp_radius",
            Self::AuraSpeed => "komitools_aura_speed",
            Self::AuraAggression => "komitools_aura_aggression",
            Self::FreecamSpeed => "komitools_freecam_speed",
        }
    }
    fn range(self) -> (u8, u8, u8, u8) {
        match self {
            Self::EspRadius => (48, 16, 128, 8),
            Self::AuraSpeed | Self::AuraAggression => (5, 1, 10, 1),
            Self::FreecamSpeed => (10, 1, 50, 1),
        }
    }
    pub fn read(self, value: Option<&str>) -> u8 {
        let (default, min, max, _) = self.range();
        value
            .and_then(|v| v.trim().parse::<u8>().ok())
            .unwrap_or(default)
            .clamp(min, max)
    }
    pub fn step(self, value: u8, direction: i8) -> u8 {
        let (_, min, max, step) = self.range();
        (i16::from(value) + i16::from(direction.signum()) * i16::from(step))
            .clamp(i16::from(min), i16::from(max)) as u8
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bind {
    Esp,
    Aura,
    Freecam,
}
impl Bind {
    pub const UNBOUND: &'static str = "key.keyboard.unknown";
    pub const ALL: [Self; 3] = [Self::Esp, Self::Aura, Self::Freecam];
    pub fn id(self) -> &'static str {
        match self {
            Self::Esp => "chest_esp",
            Self::Aura => "crystal_aura",
            Self::Freecam => "freecam",
        }
    }
    pub fn switch(self) -> Switch {
        match self {
            Self::Esp => Switch::Esp,
            Self::Aura => Switch::Aura,
            Self::Freecam => Switch::Freecam,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Esp => "Chest ESP",
            Self::Aura => "Crystal aura",
            Self::Freecam => "Freecam",
        }
    }
}
pub fn key_name(key: &str) -> String {
    match key.strip_prefix("key.keyboard.") {
        Some("unknown") => String::new(),
        Some(name) => name.replace('.', " ").to_uppercase(),
        None => match key.strip_prefix("key.mouse.") {
            Some(button) => format!("MOUSE {}", button.to_uppercase()),
            None => key.to_owned(),
        },
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub switches: [bool; 8],
    pub esp_radius: u8,
    pub aura_speed: u8,
    pub aura_aggression: u8,
    pub freecam_speed: u8,
    pub binds: [String; 3],
}
impl Default for Snapshot {
    fn default() -> Self {
        Self::read(|_| None, [String::new(), String::new(), String::new()])
    }
}
impl Snapshot {
    pub fn read(setting: impl Fn(&'static str) -> Option<String>, binds: [String; 3]) -> Self {
        let level = |l: Level| l.read(setting(l.key()).as_deref());
        Self {
            switches: Switch::ALL.map(|s| s.read(setting(s.key()).as_deref())),
            esp_radius: level(Level::EspRadius),
            aura_speed: level(Level::AuraSpeed),
            aura_aggression: level(Level::AuraAggression),
            freecam_speed: level(Level::FreecamSpeed),
            binds,
        }
    }
    pub fn on(&self, switch: Switch) -> bool {
        self.switches[switch as usize]
    }
    pub fn level(&self, level: Level) -> u8 {
        match level {
            Level::EspRadius => self.esp_radius,
            Level::AuraSpeed => self.aura_speed,
            Level::AuraAggression => self.aura_aggression,
            Level::FreecamSpeed => self.freecam_speed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn everything_that_acts_is_off_until_switched_on() {
        let fresh = Snapshot::default();
        for switch in Switch::ALL {
            assert_eq!(
                fresh.on(switch),
                matches!(switch, Switch::Anchors | Switch::ShowTyping),
                "{switch:?}"
            );
        }
        assert!(Switch::Aura.needs_consent() && Switch::Esp.needs_consent());
    }
    #[test]
    fn saved_settings_land_on_their_own_switch_and_level() {
        for switch in Switch::ALL {
            let flipped = if switch.read(None) { "false" } else { "true" };
            let saved = Snapshot::read(
                |key| (key == switch.key()).then(|| flipped.to_owned()),
                Default::default(),
            );
            for s in Switch::ALL {
                assert_eq!(saved.on(s) != s.read(None), s == switch);
            }
        }
    }
    #[test]
    fn levels_ignore_junk_and_stop_at_their_limits() {
        let radius = Level::EspRadius;
        assert_eq!(radius.read(Some("junk")), 48);
        assert_eq!(radius.read(Some("255")), 128);
        assert_eq!(radius.read(Some("1")), 16);
        assert_eq!(radius.step(128, 1), 128);
        assert_eq!(radius.step(16, -1), 16);
        assert_eq!(radius.step(48, 1), 56);
    }
    #[test]
    fn key_names_are_readable() {
        assert_eq!(key_name("key.keyboard.left.alt"), "LEFT ALT");
        assert_eq!(key_name("key.mouse.4"), "MOUSE 4");
        assert_eq!(key_name(Bind::UNBOUND), "");
    }
}

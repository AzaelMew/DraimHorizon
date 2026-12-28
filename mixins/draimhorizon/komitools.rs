#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    Reconnect,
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
    pub const ALL: [Self; 9] = [
        Self::Reconnect,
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
            Self::Reconnect => "komitools_auto_reconnect",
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
pub enum Trigger {
    Health,
    Totem,
    Mace,
    Elytra,
    Stranger,
    Fall,
    Explosive,
}
impl Trigger {
    pub const ALL: [Self; 7] = [
        Self::Health,
        Self::Totem,
        Self::Mace,
        Self::Elytra,
        Self::Stranger,
        Self::Fall,
        Self::Explosive,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Self::Health => "komitools_auto_logout",
            Self::Totem => "komitools_logout_totem",
            Self::Mace => "komitools_logout_mace",
            Self::Elytra => "komitools_logout_elytra",
            Self::Stranger => "komitools_logout_stranger",
            Self::Fall => "komitools_logout_fall",
            Self::Explosive => "komitools_logout_explosive",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Trigger(Trigger),
    EspRadius,
    AuraSpeed,
    AuraAggression,
    /// The free camera's speed, in blocks per second.
    FreecamSpeed,
}
impl Level {
    pub fn key(self) -> &'static str {
        match self {
            Self::Trigger(Trigger::Health) => "komitools_auto_logout_hp",
            Self::Trigger(Trigger::Totem) => "komitools_logout_totem_value",
            Self::Trigger(Trigger::Mace) => "komitools_logout_mace_radius",
            Self::Trigger(Trigger::Elytra) => "komitools_logout_elytra_radius",
            Self::Trigger(Trigger::Stranger) => "komitools_logout_stranger_radius",
            Self::Trigger(Trigger::Fall) => "komitools_logout_fall_blocks",
            Self::Trigger(Trigger::Explosive) => "komitools_logout_explosive_radius",
            Self::EspRadius => "komitools_chest_esp_radius",
            Self::AuraSpeed => "komitools_aura_speed",
            Self::AuraAggression => "komitools_aura_aggression",
            Self::FreecamSpeed => "komitools_freecam_speed",
        }
    }
    fn range(self) -> (u8, u8, u8, u8) {
        match self {
            Self::Trigger(Trigger::Health) => (6, 2, 18, 2),
            Self::Trigger(Trigger::Totem) => (0, 0, 0, 0),
            Self::Trigger(Trigger::Mace) => (8, 3, 24, 1),
            Self::Trigger(Trigger::Elytra) => (24, 8, 64, 4),
            Self::Trigger(Trigger::Stranger) => (16, 4, 64, 2),
            Self::Trigger(Trigger::Fall) => (30, 10, 120, 5),
            Self::Trigger(Trigger::Explosive) => (6, 3, 12, 1),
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
    pub switches: [bool; 9],
    pub triggers: [bool; 7],
    pub limits: [u8; 7],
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
            triggers: Trigger::ALL.map(|t| setting(t.key()).as_deref() == Some("true")),
            limits: Trigger::ALL.map(|t| level(Level::Trigger(t))),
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
    pub fn trigger(&self, trigger: Trigger) -> bool {
        self.triggers[trigger as usize]
    }
    pub fn level(&self, level: Level) -> u8 {
        match level {
            Level::Trigger(t) => self.limits[t as usize],
            Level::EspRadius => self.esp_radius,
            Level::AuraSpeed => self.aura_speed,
            Level::AuraAggression => self.aura_aggression,
            Level::FreecamSpeed => self.freecam_speed,
        }
    }
}

pub fn should_log_out(previous: Option<f32>, now: f32, threshold: f32) -> bool {
    now > 0.0 && now <= threshold && previous.is_some_and(|p| now < p)
}
#[derive(Clone, Copy, Debug)]
pub struct Fall {
    pub distance: f64,
    pub velocity: f64,
    pub on_ground: bool,
    pub gliding: bool,
    pub elytra: bool,
}
impl Fall {
    pub fn too_far(self, blocks: f64) -> bool {
        !self.on_ground
            && !self.gliding
            && !self.elytra
            && self.velocity < 0.0
            && self.distance >= blocks
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Other {
    pub position: [f64; 3],
    pub motion: [f64; 3],
    pub mace: bool,
    pub gliding: bool,
}
fn length(v: [f64; 3]) -> f64 {
    v.iter().map(|c| c * c).sum::<f64>().sqrt()
}
impl Other {
    fn offset(&self, me: [f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|k| me[k] - self.position[k])
    }
    pub fn mace_threat(&self, me: [f64; 3], radius: f64) -> bool {
        let to_me = self.offset(me);
        self.mace
            && to_me[0].hypot(to_me[2]) <= radius
            && -to_me[1] >= 1.5
            && self.motion[1] <= -0.3
    }
    pub fn elytra_threat(&self, me: [f64; 3], radius: f64) -> bool {
        let to_me = self.offset(me);
        let (distance, speed) = (length(to_me), length(self.motion));
        if !self.gliding || distance > radius || speed < 1.0 || distance < 1e-6 {
            return false;
        }
        let toward: f64 = (0..3).map(|k| to_me[k] * self.motion[k]).sum();
        toward / (distance * speed) >= 0.7
    }
    pub fn near(&self, me: [f64; 3], radius: f64) -> bool {
        length(self.offset(me)) <= radius
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn other(position: [f64; 3], motion: [f64; 3], mace: bool, gliding: bool) -> Other {
        Other {
            position,
            motion,
            mace,
            gliding,
        }
    }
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
        assert!(Trigger::ALL.iter().all(|t| !fresh.trigger(*t)));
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
        for trigger in Trigger::ALL {
            let saved = Snapshot::read(
                |key| (key == trigger.key()).then(|| "true".to_owned()),
                Default::default(),
            );
            for t in Trigger::ALL {
                assert_eq!(saved.trigger(t), t == trigger);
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
        assert_eq!(Level::Trigger(Trigger::Health).step(6, -1), 4);
    }
    #[test]
    fn key_names_are_readable() {
        assert_eq!(key_name("key.keyboard.left.alt"), "LEFT ALT");
        assert_eq!(key_name("key.mouse.4"), "MOUSE 4");
        assert_eq!(key_name(Bind::UNBOUND), "");
    }
    #[test]
    fn threats_seen_from_the_player() {
        let me = [0.0, 64.0, 0.0];
        assert!(other([2.0, 72.0, 1.0], [0.0, -1.2, 0.0], true, false).mace_threat(me, 8.0));
        assert!(!other([2.0, 72.0, 1.0], [0.0; 3], true, false).mace_threat(me, 8.0));
        assert!(!other([2.0, 72.0, 1.0], [0.0, -1.2, 0.0], false, false).mace_threat(me, 8.0));
        assert!(!other([20.0, 72.0, 0.0], [0.0, -1.2, 0.0], true, false).mace_threat(me, 8.0));
        let at = [15.0, 70.0, 0.0];
        assert!(other(at, [-1.8, -0.5, 0.0], false, true).elytra_threat(me, 24.0));
        assert!(!other(at, [1.8, 0.0, 0.0], false, true).elytra_threat(me, 24.0));
        assert!(!other(at, [-0.3, 0.0, 0.0], false, true).elytra_threat(me, 24.0));
        assert!(other([3.0, 64.0, 4.0], [0.0; 3], false, false).near(me, 5.0));
        assert!(!other([30.0, 64.0, 4.0], [0.0; 3], false, false).near(me, 16.0));
    }
    #[test]
    fn falls_count_only_without_an_elytra() {
        let fall = Fall {
            distance: 31.0,
            velocity: -1.5,
            on_ground: false,
            gliding: false,
            elytra: false,
        };
        assert!(fall.too_far(30.0));
        for safe in [
            Fall {
                distance: 29.0,
                ..fall
            },
            Fall {
                gliding: true,
                ..fall
            },
            Fall {
                elytra: true,
                ..fall
            },
            Fall {
                on_ground: true,
                ..fall
            },
            Fall {
                velocity: 0.4,
                ..fall
            },
        ] {
            assert!(!safe.too_far(30.0), "{safe:?}");
        }
    }
    #[test]
    fn auto_logout_needs_a_drop_to_the_threshold() {
        assert!(should_log_out(Some(10.0), 6.0, 6.0));
        assert!(!should_log_out(Some(10.0), 7.0, 6.0));
        assert!(!should_log_out(None, 4.0, 6.0));
        assert!(!should_log_out(Some(4.0), 4.0, 6.0));
        assert!(!should_log_out(Some(4.0), 5.0, 6.0));
        assert!(!should_log_out(Some(4.0), 0.0, 6.0));
    }
}

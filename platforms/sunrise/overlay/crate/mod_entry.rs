//! Client command names, Controls rows and the settings button of Options > Mods.
use mod_api::{ClientCommandRegistration, Command, KeyRegistration, Registrar, SettingSpec};

static RELAY_AUTO: std::sync::Mutex<Option<mod_api::SettingKey>> = std::sync::Mutex::new(None);

pub fn relay_autoconnect(host: &mut dyn mod_api::ClientHost) -> Option<bool> {
    let key = (*RELAY_AUTO.lock().unwrap_or_else(|e| e.into_inner()))?;
    // Pinned Dev's mod_data_root is instance/sunrise-mods/.sunrise-mod-data.
    // Use the existing migration resolver before trusting the pre-migration typed snapshot.
    let data = crate::data_storage::settings_data_dir(|| {
        host.instance_dir()
            .join("sunrise-mods")
            .join(".sunrise-mod-data")
            .join("draimhorizon")
    });
    let live = host.setting_bool(key).ok()?;
    let saved = crate::data_storage::saved_relay_autoconnect(&data).ok()?;
    let value = saved.unwrap_or(live);
    if value != live {
        host.set_setting(key, mod_api::SettingValue::Toggle(value))
            .ok()?;
    }
    Some(value)
}

/// One usage per client command, as `mod_api::Command` spells it. Every handler takes the words after
/// the name itself, so each ends in optional text (`r` and `reply` take the whole line as the message);
/// the game's chat tree rejects an argument a usage does not declare.
pub const USAGES: [&str; 9] = [
    "claimborders [action:word]",
    "horizonmenu",
    "party [args:text]",
    "friend [args:text]",
    "wp [args:text]",
    "waypoint [args:text]",
    "r [message:text]",
    "reply [message:text]",
    "dfarm [args:text]",
];

/// (id, default key, label).
const KEYS: [(&str, &str, &str); 22] = [
    (
        "ore_experiment",
        "key.keyboard.o",
        "Experiments: ore highlight",
    ),
    ("trades", "key.keyboard.b", "DraimHorizons: Trades"),
    (
        "waypoint",
        "key.keyboard.x",
        "DraimHorizon: waypoint / coordinates",
    ),
    ("map", "key.keyboard.m", "Seed Map · three dimensions"),
    ("menu", "key.keyboard.j", "DraimHorizons: open menu"),
    ("pat", "key.keyboard.k", "DraimHorizons: pat player"),
    (
        "autoclick",
        "key.keyboard.unknown",
        "DraimHorizons: auto click",
    ),
    (
        "zoom",
        crate::camera_zoom::DEFAULT_KEY,
        "DraimHorizons: camera zoom",
    ),
    (
        "navigation_preview",
        "key.keyboard.keypad.1",
        "Baritone: preview",
    ),
    (
        "navigation_start",
        "key.keyboard.keypad.2",
        "Baritone: start / resume",
    ),
    (
        "navigation_pause",
        "key.keyboard.keypad.3",
        "Baritone: pause",
    ),
    ("navigation_stop", "key.keyboard.keypad.4", "Baritone: stop"),
    (
        "schematic_toggle",
        "key.keyboard.insert",
        "DraimHorizons: Schematic: show/hide",
    ),
    (
        "schematic_remove",
        "key.keyboard.delete",
        "DraimHorizons: Schematic: remove preview",
    ),
    (
        "schematic_rotate",
        "key.keyboard.home",
        "DraimHorizons: Schematic: rotate",
    ),
    (
        "schematic_here",
        "key.keyboard.end",
        "DraimHorizons: Schematic: move to me",
    ),
    (
        "schematic_forward",
        "key.keyboard.up",
        "DraimHorizons: Schematic: forward",
    ),
    (
        "schematic_back",
        "key.keyboard.down",
        "DraimHorizons: Schematic: back",
    ),
    (
        "schematic_left",
        "key.keyboard.left",
        "DraimHorizons: Schematic: left",
    ),
    (
        "schematic_right",
        "key.keyboard.right",
        "DraimHorizons: Schematic: right",
    ),
    (
        "schematic_up_down",
        "key.keyboard.page.up",
        "DraimHorizons: Schematic: up (Shift: down)",
    ),
    (
        "schematic_down",
        "key.keyboard.page.down",
        "DraimHorizons: Schematic: down",
    ),
];

pub fn register(registrar: &mut dyn Registrar) {
    let relay_auto = registrar
        .register_setting(SettingSpec::toggle(
            "relay_autoconnect",
            "Connect to the DraimHorizon relay automatically",
            true,
        ))
        .ok();
    *RELAY_AUTO.lock().unwrap_or_else(|e| e.into_inner()) = relay_auto;
    for (id, key, label) in KEYS {
        registrar.register_key_mapping(KeyRegistration::new(id, key).label(label));
    }
    // A button in effect: the game-side hook turns it back off and opens the menu.
    let _ = registrar.register_setting(SettingSpec::toggle(
        "open_menu",
        "DraimHorizons settings (in world)",
        false,
    ));
}

pub fn commands(out: &mut Vec<ClientCommandRegistration>) {
    // Game-side handlers consume these before the dispatcher. Fail locally if
    // a declared command ever reaches its executor instead of forwarding it.
    out.extend(USAGES.iter().map(|usage| {
        let command = Command::new(usage);
        // The public chat answers /r itself: no game-side handler can take it on this build.
        if usage.starts_with("r ") || usage.starts_with("reply ") {
            command.executes_client(crate::public_chat::reply_command)
        } else if let Some(name) = ["party", "friend", "wp", "waypoint"]
            .into_iter()
            .find(|name| usage.starts_with(&format!("{name} ")))
        {
            // Relay, friends and waypoints run the shared controller on the public path.
            command.executes_client(crate::public_relay::executor(name))
        } else {
            command.executes_client(|_, _| None)
        }
    }));
}

#[cfg(test)]
#[path = "../mixins/draimhorizon/brand_policy.rs"]
mod brand_policy;

#[path = "../mixins/draimhorizon/block_protection.rs"]
pub mod block_protection;
#[path = "../mixins/draimhorizon/runtime.rs"]
pub mod claims;
#[path = "../mixins/draimhorizon/overlay.rs"]
pub mod overlay;
#[path = "../mixins/draimhorizon/party.rs"]
pub mod party;
#[path = "../mixins/draimhorizon/pat_arms.rs"]
pub mod pat_arms;
#[path = "../mixins/draimhorizon/visibility.rs"]
pub mod visibility;
#[path = "../mixins/draimhorizon/waypoints.rs"]
pub mod waypoints;
pub use waypoints as claim_borders_waypoints;

#[path = "../mixins/draimhorizon/visualization.rs"]
pub mod visualization;

#[path = "../mixins/draimhorizon/menu.rs"]
pub mod menu;
#[path = "../mixins/draimhorizon/navigation.rs"]
pub mod navigation;
pub use navigation as claim_borders_navigation;
#[path = "../mixins/draimhorizon/mining.rs"]
pub mod mining;
pub use mining as claim_borders_mining;
#[path = "../mixins/draimhorizon/construction.rs"]
pub mod construction;
pub use construction as claim_borders_construction;
#[path = "../mixins/draimhorizon/schematic.rs"]
pub mod schematic;
pub use schematic as claim_borders_schematic;
#[path = "../mixins/draimhorizon/farming.rs"]
pub mod farming;
pub use farming as claim_borders_farming;
#[path = "../mixins/draimhorizon/farm_plots.rs"]
pub mod farm_plots;
pub use farm_plots as claim_borders_farm_plots;
#[path = "../mixins/draimhorizon/draining.rs"]
pub mod draining;
pub use draining as claim_borders_draining;
#[path = "../mixins/draimhorizon/autoclick.rs"]
pub mod autoclick;
pub use autoclick as claim_borders_autoclick;
#[path = "../mixins/draimhorizon/schematic_share.rs"]
pub mod schematic_share;
pub use schematic_share as claim_borders_schematic_share;
// Litematica ports (LGPL-3.0, see mixins/draimhorizon/litematica/NOTICE.md).
#[path = "../mixins/draimhorizon/litematica/materials.rs"]
pub mod litematica_materials;
#[path = "../mixins/draimhorizon/litematica/selection.rs"]
pub mod litematica_selection;
#[path = "../mixins/draimhorizon/litematica/verifier.rs"]
pub mod litematica_verifier;
#[path = "../mixins/draimhorizon/litematica/writer.rs"]
pub mod litematica_writer;
#[path = "../mixins/draimhorizon/schematic_places.rs"]
pub mod schematic_places;
pub use schematic_places as claim_borders_schematic_places;
#[path = "../mixins/draimhorizon/shulker_peek.rs"]
pub mod shulker_peek;
pub use shulker_peek as claim_borders_shulker_peek;
#[path = "../mixins/draimhorizon/auto_eat.rs"]
pub mod auto_eat;
pub use auto_eat as claim_borders_auto_eat;
#[path = "../mixins/draimhorizon/auto_tools.rs"]
pub mod auto_tools;
pub use auto_tools as claim_borders_auto_tools;
#[path = "../mixins/draimhorizon/farm_storage.rs"]
pub mod farm_storage;
pub use farm_storage as claim_borders_farm_storage;
#[path = "../mixins/draimhorizon/sorter.rs"]
pub mod sorter;
pub use sorter as claim_borders_sorter;

#[path = "../mixins/draimhorizon/relay_settings.rs"]
pub mod relay_settings;

#[path = "../mixins/draimhorizon/chat_feed.rs"]
pub mod chat_feed;

#[path = "../mixins/draimhorizon/chat_preferences.rs"]
pub mod chat_preferences;
pub use chat_preferences as claim_borders_chat_preferences;

#[path = "../mixins/draimhorizon/claim_map.rs"]
pub mod claim_map;
pub use claim_map as claim_borders_map;
#[path = "../mixins/draimhorizon/claim_search.rs"]
pub mod claim_search;

#[path = "../mixins/draimhorizon/inventory_sort.rs"]
pub mod inventory_sort;

#[path = "../mixins/draimhorizon/map_history.rs"]
pub mod map_history;
pub use map_history as claim_borders_map_history;
#[path = "../mixins/draimhorizon/map_worker.rs"]
pub mod map_worker;

pub use claims as claim_borders;
#[path = "../mixins/draimhorizon/claim_directory.rs"]
pub mod claim_directory;
#[path = "../mixins/draimhorizon/outgoing.rs"]
pub mod outgoing;
#[path = "../mixins/draimhorizon/teleport.rs"]
pub mod teleport;

#[path = "../mixins/draimhorizon/auto_trust.rs"]
pub mod auto_trust;
#[path = "../mixins/draimhorizon/economy.rs"]
pub mod economy;
#[path = "../mixins/draimhorizon/economy_persistence.rs"]
pub mod economy_persistence;
#[path = "../mixins/draimhorizon/economy_scan.rs"]
pub mod economy_scan;

#[path = "../mixins/draimhorizon/chat_priority.rs"]
pub mod chat_priority;
pub use chat_priority as claim_borders_chat_priority;

pub use economy as claim_borders_economy;
#[path = "../mixins/draimhorizon/economy_requests.rs"]
pub mod economy_requests;
pub use economy_requests as claim_borders_economy_requests;
#[path = "../mixins/draimhorizon/claim_replies.rs"]
pub mod claim_replies;
#[path = "../mixins/draimhorizon/economy_ui.rs"]
pub mod economy_ui;

#[path = "../mixins/draimhorizon/claim_observations.rs"]
pub mod claim_observations;

#[path = "../mixins/draimhorizon/server_tps.rs"]
pub mod server_tps;

pub use inventory_sort as claim_borders_inventory_sort;
#[path = "../mixins/draimhorizon/clickthrough.rs"]
pub mod clickthrough;
#[path = "../mixins/draimhorizon/inventory_preferences.rs"]
pub mod inventory_preferences;

#[path = "../mixins/draimhorizon/card_layout.rs"]
pub mod card_layout;
pub use card_layout as claim_borders_card_layout;
#[path = "../mixins/draimhorizon/shape_cache.rs"]
pub mod shape_cache;
#[path = "../mixins/draimhorizon/text_layout.rs"]
pub mod text_layout;
pub use shape_cache as claim_borders_shape_cache;
pub use text_layout as claim_borders_text_layout;
#[path = "../mixins/draimhorizon/translation_plan.rs"]
pub mod translation_plan;
#[path = "../mixins/draimhorizon/ui_style.rs"]
pub mod ui_style;
pub use ui_style as claim_borders_ui_style;

#[path = "../mixins/draimhorizon/input.rs"]
pub mod input;

#[path = "../mixins/draimhorizon/seed_map.rs"]
pub mod seed_map;
#[path = "../mixins/draimhorizon/seed_world.rs"]
pub mod seed_world;
pub use seed_map as claim_borders_seed_map;
#[path = "../mixins/draimhorizon/seed_poi.rs"]
pub mod seed_poi;

#[path = "../mixins/draimhorizon/experimental.rs"]
pub mod experimental;
pub use experimental as claim_borders_experimental;

pub use chat_feed as claim_borders_chat_feed;
#[path = "../mixins/draimhorizon/chat_archive.rs"]
pub mod chat_archive;
pub use chat_archive as claim_borders_chat_archive;

#[path = "../mixins/draimhorizon/komitools.rs"]
pub mod komitools;
#[path = "../mixins/draimhorizon/reconnect.rs"]
pub mod reconnect;
#[path = "../mixins/draimhorizon/setting_cache.rs"]
pub mod setting_cache;
pub use komitools as claim_borders_komitools;
#[path = "../mixins/draimhorizon/chest_peek.rs"]
pub mod chest_peek;
#[path = "../mixins/draimhorizon/crystal_aura.rs"]
pub mod crystal_aura;
#[path = "../mixins/draimhorizon/typing.rs"]
pub mod typing;

#[path = "../mixins/draimhorizon/patting.rs"]
pub mod patting;
pub use patting as claim_borders_patting;

#[path = "../mixins/draimhorizon/walk_settings.rs"]
pub mod walk_settings;
pub use walk_settings as claim_borders_walk_settings;

#[path = "../mixins/draimhorizon/frame_profile.rs"]
pub mod frame_profile;
pub use frame_profile as claim_borders_frame_profile;

#[path = "../mixins/draimhorizon/mine_picker.rs"]
pub mod mine_picker;
pub use mine_picker as claim_borders_mine_picker;

#[path = "../mixins/draimhorizon/map_art.rs"]
pub mod map_art;
pub use litematica_writer as claim_borders_litematica_writer;
pub use map_art as claim_borders_map_art;

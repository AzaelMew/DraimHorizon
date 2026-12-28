fn claim_borders_menu_char(game: &crate::game::Game<'_>, c: char, canceled: &mut bool) {
    if crate::game::claim_borders_outgoing_view::editing(game) {
        *canceled = true;
        return;
    }
    if crate::game::claim_borders_ui_view::editing() {
        *canceled = true;
        return;
    }
    if crate::game::claim_borders_commerce_view::character(game, c, canceled) {
        return;
    }
    if crate::game::claim_borders_waypoint_view::character(game, c, canceled) {
        return;
    }
    if crate::game::claim_borders_inventory_search_view::character(game, c, canceled) {
        return;
    }
    if crate::game::claim_borders_inventory_sort_view::editing() {
        *canceled = true;
        return;
    }
    if crate::game::claim_borders_economy_view::character(game, c, canceled) {
        return;
    }
    if crate::game::claim_borders_map_view::visible() {
        if !crate::game::claim_borders_claim_search_view::character(c) {
            crate::game::claim_borders_seed_view::character(c);
        }
        *canceled = true;
        return;
    }
    crate::game::claim_borders_menu_view::character(game, c, canceled);
}

fn frame_bridge(game: &mut crate::game::ClientGame<'_>, elapsed: ::std::time::Duration) {
    crate::game::native_hooks::render_frame_post::fbs_bridge::frame(game, elapsed);
}

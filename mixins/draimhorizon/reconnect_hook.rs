fn draim_reconnect(
    game: &mut crate::game::Game<'_>,
    reason: &str,
    key: Option<&str>,
) -> core::ops::ControlFlow<Option<Retry>> {
    if !game.native_on(crate::game::claim_borders::ID) {
        return core::ops::ControlFlow::Continue(());
    }
    if crate::game::claim_borders_komitools_view::on(
        game,
        crate::game::claim_borders_komitools::Switch::Reconnect,
    ) && crate::game::claim_borders_reconnect::persistent(reason, key)
    {
        static LAST: std::sync::Mutex<Option<Retry>> = std::sync::Mutex::new(None);
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let now = std::time::Instant::now();
        let tracker = &mut game.extras.reconnect;
        let known = last
            .take()
            .filter(|retry| tracker.address() == Some(retry.address.as_str()));
        let mut retry = tracker.ended("Connection lost", None, false, now);
        if retry.is_none()
            && let Some(known) = known
        {
            tracker.connecting(&known.address, &known.name, known.lan);
            retry = tracker.ended("Connection lost", None, false, now);
        }
        if let Some(retry) = retry.as_mut() {
            retry.at = now + crate::game::claim_borders_komitools_view::INTERVAL;
            crate::game::claim_borders_komitools_view::scheduled();
        }
        last.clone_from(&retry);
        return core::ops::ControlFlow::Break(retry);
    }
    if !game.settings.extras.auto_reconnect
        || !crate::game::claim_borders_reconnect::allowed(reason, key)
    {
        game.extras.reconnect.reset();
        return core::ops::ControlFlow::Break(None);
    }
    // Keep Horizon's address/account, cancel button, stability reset, backoff and attempt cap.
    core::ops::ControlFlow::Break(game.extras.reconnect.ended(
        "Connection lost",
        None,
        false,
        std::time::Instant::now(),
    ))
}

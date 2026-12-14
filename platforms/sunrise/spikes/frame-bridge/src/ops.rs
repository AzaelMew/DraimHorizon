// Mounted in `game::client_side`, so it reaches items private to that module, such as
// `send_unattended_command` (`pub(in crate::game::client_side)`), which a module beside the
// native_hooks target cannot call.
pub fn unattended(game: &mut crate::game::ClientGame<'_>, command: &str) -> bool {
    game.send_unattended_command(command)
}

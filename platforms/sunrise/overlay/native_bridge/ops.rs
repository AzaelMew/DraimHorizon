// Mounted in client_side to reach its existing signed command dispatch.
pub fn command(game: &mut crate::game::ClientGame<'_>, command: &str) -> bool {
    game.send_unattended_command(command)
}

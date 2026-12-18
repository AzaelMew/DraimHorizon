// Asynchronous catalogue for manual schematic previews; never executes a build.
use crate::game::{Game, claim_borders_schematic_files as files};
use std::{
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};
struct Listing {
    files: Vec<String>,
    rx: Option<std::sync::mpsc::Receiver<Result<files::Response, String>>>,
    last: Option<Instant>,
}
static LISTING: Mutex<Listing> = Mutex::new(Listing {
    files: Vec::new(),
    rx: None,
    last: None,
});

pub(super) fn folder(game: &Game<'_>) -> PathBuf {
    game.draim_data_dir().join("schematics")
}

fn listing_start(listing: &mut Listing, game: &Game<'_>) -> Result<(), String> {
    listing.rx = Some(files::spawn(folder(game), None, [0; 3], 0)?);
    listing.last = Some(Instant::now());
    Ok(())
}

fn listing_poll(listing: &mut Listing) {
    let Some(rx) = &listing.rx else {
        return;
    };
    match rx.try_recv() {
        Ok(Ok(files::Response::Files(names))) => {
            listing.files = names;
            listing.rx = None;
        }
        Ok(_) | Err(std::sync::mpsc::TryRecvError::Disconnected) => listing.rx = None,
        Err(std::sync::mpsc::TryRecvError::Empty) => {}
    }
}

/// The files of the schematics folder, read again every few seconds while they are asked for
/// (the menu is open).
pub(super) fn filenames_read(game: &Game<'_>) -> Vec<String> {
    let mut listing = LISTING.lock().unwrap_or_else(|e| e.into_inner());
    listing_poll(&mut listing);
    if listing.rx.is_none()
        && listing
            .last
            .is_none_or(|t| t.elapsed() > Duration::from_secs(4))
    {
        let _ = listing_start(&mut listing, game);
    }
    listing.files.clone()
}

pub(super) fn refresh(game: &Game<'_>) -> Result<(), String> {
    let mut listing = LISTING.lock().unwrap_or_else(|e| e.into_inner());
    listing_start(&mut listing, game)
}

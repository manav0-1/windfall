//! Verify the release with exactly the code the installed application uses.
use std::{env, fs};
use windfall_core::update::{parse_feed, verify_download};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let installer = env::args_os().nth(1).ok_or("expected installer path")?;
    let feed = parse_feed(&fs::read_to_string("windfall-update.json")?)?;
    let key = env::var("WINDFALL_UPDATER_PUBKEY")?;
    verify_download(&feed, &fs::read(installer)?, &key)?;
    Ok(())
}

//! Headless OJ sync and handle-configuration workflows shared across CLI and desktop.

use std::path::Path;

use xcpc_sync::{SyncConfig, SyncEngine, SyncError, SyncOptions, SyncReport};

/// Returns the configured OJ handle for `platform` (normalized lowercase), if any.
pub fn get_handle(data_dir: &Path, platform: &str) -> Result<Option<String>, SyncError> {
    let config = SyncConfig::load(data_dir)?;
    Ok(config.handle_for(platform).map(str::to_owned))
}

/// Saves a handle for `platform` and returns the normalized stored value (or `None` if empty).
pub fn set_handle(
    data_dir: &Path,
    platform: &str,
    handle: &str,
) -> Result<Option<String>, SyncError> {
    let mut config = SyncConfig::load(data_dir)?;
    config.set_handle(platform, handle);
    config.save(data_dir)?;
    Ok(config.handle_for(platform).map(str::to_owned))
}

/// Clears the configured handle for `platform`.
pub fn clear_handle(data_dir: &Path, platform: &str) -> Result<(), SyncError> {
    let mut config = SyncConfig::load(data_dir)?;
    config.set_handle(platform, "");
    config.save(data_dir)?;
    Ok(())
}

/// Runs OJ submission, contest, and rating sync.
pub fn run_sync(data_dir: &Path, opts: &SyncOptions) -> Result<SyncReport, SyncError> {
    let engine = SyncEngine::default_for_data_dir(data_dir.to_path_buf());
    engine.sync(opts)
}

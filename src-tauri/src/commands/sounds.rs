//! The SoundPicker's "Test" button (DESIGN.md §14.4). Importing, listing and
//! deleting the files is the host's; playing one is this computer's.

use std::path::PathBuf;

use host_core::sound_assets::local_sound_path;
use tauri::State;

use super::{CommandError, CommandResult};
use crate::audio::AudioPlayer;

/// Where the imported sounds are, resolved once. A type of its own, as Tauri
/// finds its states by their type.
#[derive(Clone)]
pub struct SoundsDir(pub PathBuf);

/// Play a sound once. Only
/// `Custom` sources do anything here — System/Silent are the OS's job
/// (or the absence of one) and there's nothing for us to play.
#[tauri::command]
pub async fn preview_sound(
    audio: State<'_, AudioPlayer>,
    sounds_dir: State<'_, SoundsDir>,
    config: cal_core::SoundConfig,
) -> CommandResult<()> {
    if let cal_core::SoundSource::Custom { sha256 } = &config.source {
        let Some(file) = local_sound_path(&sounds_dir.0, sha256) else {
            return Err(CommandError::new(
                "not_found",
                "custom sound file not found",
            ));
        };
        audio.play_file(file);
    }
    Ok(())
}

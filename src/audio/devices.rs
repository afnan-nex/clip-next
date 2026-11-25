use std::sync::Arc;

use anyhow::Context;
use wasapi::{Device, DeviceEnumerator, DeviceEventRegistration, Direction, Role};

use crate::utils::AudioDeviceInfo;

/// Initialize COM in Multi-Threaded Apartment (MTA) mode for WASAPI calls on the current thread.
pub fn ensure_mta() {
    let hr = wasapi::initialize_mta();
    if hr.is_err() {
        tracing::debug!(?hr, "wasapi::initialize_mta returned non-S_OK (likely already initialized)");
    }
}

/// Enumerate all active Windows playback (render) endpoints for WASAPI loopback capture (`AUD-01`).
pub fn enumerate_playback_devices() -> anyhow::Result<Vec<AudioDeviceInfo>> {
    enumerate_devices_for_direction(Direction::Render, true)
}

/// Enumerate all active Windows microphone (capture) endpoints (`AUD-02`).
pub fn enumerate_microphone_devices() -> anyhow::Result<Vec<AudioDeviceInfo>> {
    enumerate_devices_for_direction(Direction::Capture, false)
}

fn enumerate_devices_for_direction(
    direction: Direction,
    is_playback: bool,
) -> anyhow::Result<Vec<AudioDeviceInfo>> {
    ensure_mta();
    let enumerator = DeviceEnumerator::new().context("create WASAPI DeviceEnumerator")?;
    let default_id = enumerator
        .get_default_device_for_role(direction, Role::Console)
        .ok()
        .and_then(|dev| dev.get_id().ok());

    let collection = enumerator
        .get_device_collection(direction)
        .context("query WASAPI device collection")?;
    let count = collection
        .get_nbr_devices()
        .context("count WASAPI devices")?;

    let mut devices = Vec::with_capacity(count as usize);
    for idx in 0..count {
        let Ok(dev) = collection.get_device_at_index(idx) else {
            continue;
        };
        let Ok(id) = dev.get_id() else {
            continue;
        };
        let friendly_name = dev
            .get_friendlyname()
            .unwrap_or_else(|_| format!("Audio Device {}", idx + 1));
        let is_default = default_id.as_deref() == Some(id.as_str());
        devices.push(AudioDeviceInfo {
            id,
            friendly_name,
            is_default,
            is_playback,
        });
    }

    // Put the default device first, then sort remaining devices alphabetically.
    devices.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.friendly_name.to_lowercase().cmp(&b.friendly_name.to_lowercase()))
    });

    Ok(devices)
}

/// Resolve a configured endpoint ID (`"default"` or specific WASAPI endpoint ID) into a `wasapi::Device`.
///
/// Returns `(device, fell_back_to_default)`. If `configured_id` is `"default"` (or empty), resolves
/// the console default endpoint with `fell_back_to_default = false`. If a specific ID is missing,
/// falls back to the console default endpoint with `fell_back_to_default = true`.
pub fn resolve_endpoint(
    direction: Direction,
    configured_id: &str,
) -> anyhow::Result<(Device, bool)> {
    ensure_mta();
    let enumerator = DeviceEnumerator::new().context("create WASAPI DeviceEnumerator")?;

    let trimmed = configured_id.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("default") {
        let dev = enumerator
            .get_default_device_for_role(direction, Role::Console)
            .context("resolve default WASAPI endpoint")?;
        return Ok((dev, false));
    }

    let collection = enumerator
        .get_device_collection(direction)
        .context("query WASAPI device collection")?;
    let count = collection
        .get_nbr_devices()
        .context("count WASAPI devices")?;

    for idx in 0..count {
        if let Ok(dev) = collection.get_device_at_index(idx)
            && let Ok(id) = dev.get_id()
            && id == trimmed
        {
            return Ok((dev, false));
        }
    }

    tracing::warn!(
        configured_id = trimmed,
        ?direction,
        "Configured audio device not found; falling back to default endpoint"
    );
    let fallback = enumerator
        .get_default_device_for_role(direction, Role::Console)
        .context("resolve fallback default WASAPI endpoint")?;
    Ok((fallback, true))
}

/// Handle keeping the WASAPI endpoint notification callback registered until dropped.
pub struct DeviceWatcherHandle {
    _enumerator: DeviceEnumerator,
    _registration: DeviceEventRegistration,
}

/// Register a `wasapi::DeviceEventCallbacks` watcher on a COM MTA context to receive
/// hot-plug, removal, and default-device change events (`AUD-01`, `AUD-02`, `AUD-04`).
pub fn start_device_watcher<F>(on_change: F) -> anyhow::Result<DeviceWatcherHandle>
where
    F: Fn(&str) + Send + Sync + 'static,
{
    ensure_mta();
    let enumerator = DeviceEnumerator::new().context("create WASAPI DeviceEnumerator")?;
    let callback = Arc::new(on_change);

    let mut callbacks = wasapi::DeviceEventCallbacks::default();
    let cb_added = Arc::clone(&callback);
    callbacks.set_device_added_callback(move |device_id| {
        cb_added(&device_id);
    });
    let cb_removed = Arc::clone(&callback);
    callbacks.set_device_removed_callback(move |device_id| {
        cb_removed(&device_id);
    });
    let cb_state = Arc::clone(&callback);
    callbacks.set_device_state_callback(move |device_id, _state| {
        cb_state(&device_id);
    });
    let cb_default = Arc::clone(&callback);
    callbacks.set_default_device_callback(move |_direction, _role, device_id| {
        cb_default(device_id.as_deref().unwrap_or(""));
    });

    let registration = enumerator
        .register_notification_callback(callbacks)
        .context("register WASAPI endpoint notification callback")?;

    Ok(DeviceWatcherHandle {
        _enumerator: enumerator,
        _registration: registration,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::AudioSettings;
    use crate::utils::AudioOutputMode;

    #[test]
    fn audio_output_mode_helpers() {
        assert_eq!(AudioOutputMode::default(), AudioOutputMode::SeparateTracks);
        assert_eq!(AudioOutputMode::ALL.len(), 5);

        assert!(AudioOutputMode::Combined.uses_system());
        assert!(AudioOutputMode::Combined.uses_mic());

        assert!(AudioOutputMode::SeparateTracks.uses_system());
        assert!(AudioOutputMode::SeparateTracks.uses_mic());

        assert!(AudioOutputMode::SystemOnly.uses_system());
        assert!(!AudioOutputMode::SystemOnly.uses_mic());

        assert!(!AudioOutputMode::MicOnly.uses_system());
        assert!(AudioOutputMode::MicOnly.uses_mic());

        assert!(!AudioOutputMode::None.uses_system());
        assert!(!AudioOutputMode::None.uses_mic());

        for mode in AudioOutputMode::ALL {
            assert!(!mode.label().is_empty());
        }
    }

    #[test]
    fn audio_settings_roundtrip_and_clamping() {
        let mut settings = AudioSettings {
            audio_output_mode: AudioOutputMode::Combined,
            system_audio_muted: true,
            microphone_muted: false,
            microphone_gain_percent: 500,
            sample_rate: 12345,
            ..Default::default()
        };
        settings.clamp_validated();
        assert_eq!(settings.microphone_gain_percent, 200);
        assert_eq!(settings.sample_rate, 48000);

        let json = serde_json::to_string(&settings).expect("serialize AudioSettings");
        let parsed: AudioSettings = serde_json::from_str(&json).expect("deserialize AudioSettings");
        assert_eq!(parsed, settings);
    }

    #[test]
    fn enumerate_endpoints_smoke() {
        let playback = enumerate_playback_devices().expect("enumerate playback devices");
        for dev in &playback {
            assert!(dev.is_playback);
            assert!(!dev.id.is_empty());
        }

        let mics = enumerate_microphone_devices().expect("enumerate microphone devices");
        for dev in &mics {
            assert!(!dev.is_playback);
            assert!(!dev.id.is_empty());
        }
    }
}

use std::process::Command;

use crate::traits::{PasteSimulationOutcome, PasteSimulator, PlatformResult};

/// Linux paste simulator supporting Wayland (`wtype`) and X11 (`xdotool`), with graceful fallback.
#[derive(Debug, Default)]
pub struct NativePasteSimulator;

impl PasteSimulator for NativePasteSimulator {
    fn simulate_paste(&self) -> PlatformResult<PasteSimulationOutcome> {
        let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();

        if is_wayland {
            match Command::new("wtype")
                .args(["-M", "ctrl", "-k", "v", "-m", "ctrl"])
                .status()
            {
                Ok(status) if status.success() => return Ok(PasteSimulationOutcome::Simulated),
                _ => {
                    return Ok(PasteSimulationOutcome::Unavailable(
                        "Copied to clipboard. Install `wtype` on Wayland for automatic Ctrl+V paste."
                            .to_string(),
                    ));
                }
            }
        }

        match Command::new("xdotool")
            .args(["key", "--clearmodifiers", "ctrl+v"])
            .status()
        {
            Ok(status) if status.success() => Ok(PasteSimulationOutcome::Simulated),
            _ => Ok(PasteSimulationOutcome::Unavailable(
                "Copied to clipboard. Install `xdotool` on X11 for automatic Ctrl+V paste."
                    .to_string(),
            )),
        }
    }
}

use std::process::Command;

use crate::traits::{PasteSimulationOutcome, PasteSimulator, PlatformResult};

/// macOS paste simulator using `osascript` (`Cmd+V`) when Accessibility permissions are granted.
#[derive(Debug, Default)]
pub struct NativePasteSimulator;

impl PasteSimulator for NativePasteSimulator {
    fn simulate_paste(&self) -> PlatformResult<PasteSimulationOutcome> {
        let output = Command::new("osascript")
            .args([
                "-e",
                r#"tell application "System Events" to keystroke "v" using command down"#,
            ])
            .output();

        match output {
            Ok(res) if res.status.success() => Ok(PasteSimulationOutcome::Simulated),
            Ok(_) => Ok(PasteSimulationOutcome::Unavailable(
                "Copied to clipboard. Grant Accessibility permission to ClipNext for automatic Cmd+V paste."
                    .to_string(),
            )),
            Err(err) => Ok(PasteSimulationOutcome::Unavailable(format!(
                "Copied to clipboard (osascript unavailable: {err})"
            ))),
        }
    }
}

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Canonical 9-state recording lifecycle (`REC-01`, D-01, D-04).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum RecordingState {
    #[default]
    Idle,
    Initializing,
    Recording,
    Paused,
    Stopping,
    Finalizing,
    Completed,
    Failed,
    Recovering,
}

impl RecordingState {
    /// All 9 lifecycle states in canonical order.
    pub const ALL: [RecordingState; 9] = [
        RecordingState::Idle,
        RecordingState::Initializing,
        RecordingState::Recording,
        RecordingState::Paused,
        RecordingState::Stopping,
        RecordingState::Finalizing,
        RecordingState::Completed,
        RecordingState::Failed,
        RecordingState::Recovering,
    ];

    /// Human-readable badge label for UI views.
    pub fn label(&self) -> &'static str {
        match self {
            RecordingState::Idle => "Idle",
            RecordingState::Initializing => "Initializing",
            RecordingState::Recording => "Recording",
            RecordingState::Paused => "Paused",
            RecordingState::Stopping => "Stopping",
            RecordingState::Finalizing => "Finalizing",
            RecordingState::Completed => "Completed",
            RecordingState::Failed => "Failed",
            RecordingState::Recovering => "Recovering",
        }
    }

    /// Returns `true` when a recording session is actively running, transitioning, or recovering.
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            RecordingState::Initializing
                | RecordingState::Recording
                | RecordingState::Paused
                | RecordingState::Stopping
                | RecordingState::Finalizing
                | RecordingState::Recovering
        )
    }

    /// Validates whether transitioning from `self` to `next` is permitted by the 9-state machine.
    pub fn can_transition_to(&self, next: RecordingState) -> bool {
        if *self == next {
            return false;
        }
        match self {
            RecordingState::Idle => matches!(next, RecordingState::Initializing),
            RecordingState::Initializing => matches!(
                next,
                RecordingState::Recording | RecordingState::Stopping | RecordingState::Failed
            ),
            RecordingState::Recording => matches!(
                next,
                RecordingState::Paused
                    | RecordingState::Stopping
                    | RecordingState::Recovering
                    | RecordingState::Failed
            ),
            RecordingState::Paused => matches!(
                next,
                RecordingState::Recording
                    | RecordingState::Stopping
                    | RecordingState::Recovering
                    | RecordingState::Failed
            ),
            RecordingState::Stopping => matches!(
                next,
                RecordingState::Finalizing | RecordingState::Recovering | RecordingState::Failed
            ),
            RecordingState::Finalizing => matches!(
                next,
                RecordingState::Completed | RecordingState::Recovering | RecordingState::Failed
            ),
            RecordingState::Recovering => {
                matches!(next, RecordingState::Completed | RecordingState::Failed)
            }
            RecordingState::Completed | RecordingState::Failed => {
                matches!(next, RecordingState::Idle | RecordingState::Initializing)
            }
        }
    }

    /// Attempts to transition `self` to `next`, returning an error message if invalid.
    pub fn transition_to(&mut self, next: RecordingState) -> Result<(), String> {
        if self.can_transition_to(next) {
            *self = next;
            Ok(())
        } else {
            Err(format!(
                "Invalid recording state transition: {} -> {}",
                self.label(),
                next.label()
            ))
        }
    }
}

/// Six-tier recording quality preset (`REC-03`, D-02).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityPreset {
    VeryLow,
    Low,
    #[default]
    Balanced,
    High,
    VeryHigh,
    Custom,
}

impl QualityPreset {
    /// All 6 quality presets in UI display order.
    pub const ALL: [QualityPreset; 6] = [
        QualityPreset::VeryLow,
        QualityPreset::Low,
        QualityPreset::Balanced,
        QualityPreset::High,
        QualityPreset::VeryHigh,
        QualityPreset::Custom,
    ];

    /// Canonical settings string identifier.
    pub fn as_str(&self) -> &'static str {
        match self {
            QualityPreset::VeryLow => "very_low",
            QualityPreset::Low => "low",
            QualityPreset::Balanced => "balanced",
            QualityPreset::High => "high",
            QualityPreset::VeryHigh => "very_high",
            QualityPreset::Custom => "custom",
        }
    }

    /// Human-readable display label.
    pub fn label(&self) -> &'static str {
        match self {
            QualityPreset::VeryLow => "Very low",
            QualityPreset::Low => "Low",
            QualityPreset::Balanced => "Balanced",
            QualityPreset::High => "High",
            QualityPreset::VeryHigh => "Very high",
            QualityPreset::Custom => "Custom",
        }
    }

    /// Parse a persisted settings string, defaulting to `Balanced` if unrecognized.
    pub fn from_setting(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "very_low" | "verylow" | "very low" => QualityPreset::VeryLow,
            "low" => QualityPreset::Low,
            "balanced" => QualityPreset::Balanced,
            "high" => QualityPreset::High,
            "very_high" | "veryhigh" | "very high" => QualityPreset::VeryHigh,
            "custom" => QualityPreset::Custom,
            _ => QualityPreset::Balanced,
        }
    }
}

/// Live recording session telemetry published to `AppSnapshot`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RecordingTelemetry {
    pub state: RecordingState,
    pub elapsed_ms: u64,
    pub encoded_fps: f32,
    pub dropped_frames: u64,
    pub bytes_written: u64,
    pub file_size_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub active_encoder: Option<String>,
    pub output_path: Option<PathBuf>,
    pub notice: Option<String>,
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_nine_state_lifecycle_transitions_succeed() {
        let mut state = RecordingState::Idle;
        assert!(!state.is_active());

        let happy_path = [
            RecordingState::Initializing,
            RecordingState::Recording,
            RecordingState::Paused,
            RecordingState::Recording,
            RecordingState::Stopping,
            RecordingState::Finalizing,
            RecordingState::Completed,
            RecordingState::Idle,
        ];
        for next in happy_path {
            state
                .transition_to(next)
                .unwrap_or_else(|e| panic!("expected transition to {next:?} to succeed: {e}"));
        }
        assert_eq!(state, RecordingState::Idle);

        // Recovery path -> Completed and Recovery path -> Failed
        state.transition_to(RecordingState::Initializing).unwrap();
        state.transition_to(RecordingState::Recording).unwrap();
        state.transition_to(RecordingState::Recovering).unwrap();
        assert!(state.is_active());
        state.transition_to(RecordingState::Completed).unwrap();
        assert!(!state.is_active());

        state.transition_to(RecordingState::Initializing).unwrap();
        state.transition_to(RecordingState::Recording).unwrap();
        state.transition_to(RecordingState::Recovering).unwrap();
        state.transition_to(RecordingState::Failed).unwrap();
        assert!(!state.is_active());
    }

    #[test]
    fn invalid_state_transitions_are_rejected() {
        assert!(!RecordingState::Idle.can_transition_to(RecordingState::Completed));
        assert!(!RecordingState::Idle.can_transition_to(RecordingState::Recording));
        assert!(!RecordingState::Idle.can_transition_to(RecordingState::Paused));
        assert!(!RecordingState::Paused.can_transition_to(RecordingState::Completed));
        assert!(!RecordingState::Recovering.can_transition_to(RecordingState::Recording));
        assert!(!RecordingState::Completed.can_transition_to(RecordingState::Paused));

        let mut state = RecordingState::Idle;
        let err = state.transition_to(RecordingState::Completed).unwrap_err();
        assert!(err.contains("Idle -> Completed"));
        assert_eq!(state, RecordingState::Idle);
    }

    #[test]
    fn quality_preset_roundtrip() {
        for preset in QualityPreset::ALL {
            assert_eq!(QualityPreset::from_setting(preset.as_str()), preset);
            assert!(!preset.label().is_empty());
        }
        assert_eq!(QualityPreset::from_setting("unknown"), QualityPreset::Balanced);
    }

    #[test]
    fn recording_telemetry_default_initializes_zero_dimensions_and_size() {
        let telemetry = RecordingTelemetry::default();
        assert_eq!(telemetry.width, 0);
        assert_eq!(telemetry.height, 0);
        assert_eq!(telemetry.file_size_bytes, 0);
    }
}

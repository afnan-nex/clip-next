use std::mem::size_of;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL, VK_V,
};

use crate::traits::{PasteSimulationOutcome, PasteSimulator, PlatformError, PlatformResult};

/// Windows paste simulator using Win32 `SendInput` (`Ctrl+V`).
#[derive(Debug, Default)]
pub struct NativePasteSimulator;

impl PasteSimulator for NativePasteSimulator {
    fn simulate_paste(&self) -> PlatformResult<PasteSimulationOutcome> {
        let make_key = |vk: u16, flags: u32| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };

        let inputs = [
            make_key(VK_CONTROL, 0),
            make_key(VK_V, 0),
            make_key(VK_V, KEYEVENTF_KEYUP),
            make_key(VK_CONTROL, KEYEVENTF_KEYUP),
        ];

        // SAFETY: `inputs` is a valid contiguous array of 4 `INPUT` structs.
        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            )
        };

        if sent == inputs.len() as u32 {
            Ok(PasteSimulationOutcome::Simulated)
        } else {
            Err(PlatformError::PasteFailed(
                "SendInput did not dispatch all key events".to_string(),
            ))
        }
    }
}

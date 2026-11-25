use std::marker::PhantomData;

use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

/// RAII guard enforcing COM Multi-Threaded Apartment (`COINIT_MULTITHREADED`) on worker threads.
///
/// Balances `S_OK` and `S_FALSE` 1:1 with `CoUninitialize()` on drop, and rejects STA threads
/// with `RPC_E_CHANGED_MODE` without calling `CoUninitialize()`.
pub struct ComMtaGuard {
    should_uninitialize: bool,
    _not_send_sync: PhantomData<*const ()>,
}

impl ComMtaGuard {
    /// Initializes COM in `COINIT_MULTITHREADED` mode on the current thread.
    pub fn enter_mta() -> windows::core::Result<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == RPC_E_CHANGED_MODE {
            return Err(windows::core::Error::from(hr));
        }
        hr.ok()?;
        Ok(Self {
            should_uninitialize: true,
            _not_send_sync: PhantomData,
        })
    }
}

impl Drop for ComMtaGuard {
    fn drop(&mut self) {
        if self.should_uninitialize {
            unsafe { CoUninitialize() };
        }
    }
}

/// RAII guard enforcing WinRT Multi-Threaded Apartment (`RO_INIT_MULTITHREADED`) on worker threads.
///
/// Balances successful `RoInitialize` calls 1:1 with `RoUninitialize()` on drop, and rejects STA
/// threads with `RPC_E_CHANGED_MODE` without calling `RoUninitialize()`.
pub struct WinrtMtaGuard {
    should_uninitialize: bool,
    _not_send_sync: PhantomData<*const ()>,
}

impl WinrtMtaGuard {
    /// Initializes WinRT in `RO_INIT_MULTITHREADED` mode on the current thread.
    pub fn enter_mta() -> windows::core::Result<Self> {
        match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
            Ok(()) => Ok(Self {
                should_uninitialize: true,
                _not_send_sync: PhantomData,
            }),
            Err(err) => Err(err),
        }
    }
}

impl Drop for WinrtMtaGuard {
    fn drop(&mut self) {
        if self.should_uninitialize {
            unsafe { RoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::COINIT_APARTMENTTHREADED;

    #[test]
    fn mta_guard_succeeds_on_fresh_worker_thread() {
        let handle = std::thread::spawn(|| {
            let guard1 = ComMtaGuard::enter_mta().expect("first MTA init should succeed");
            let guard2 = ComMtaGuard::enter_mta().expect("nested S_FALSE MTA init should succeed");
            let winrt_guard =
                WinrtMtaGuard::enter_mta().expect("WinRT MTA init on MTA thread should succeed");
            drop(winrt_guard);
            drop(guard2);
            drop(guard1);
        });
        handle.join().expect("worker thread should not panic");
    }

    #[test]
    fn mta_guard_rejects_sta_thread() {
        let handle = std::thread::spawn(|| {
            let sta_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            sta_hr.ok().expect("STA initialization should succeed");

            let res = ComMtaGuard::enter_mta();
            match res {
                Err(err) => assert_eq!(err.code(), RPC_E_CHANGED_MODE),
                Ok(_) => panic!("ComMtaGuard::enter_mta must fail on an STA thread"),
            }

            let winrt_res = WinrtMtaGuard::enter_mta();
            match winrt_res {
                Err(err) => assert_eq!(err.code(), RPC_E_CHANGED_MODE),
                Ok(_) => panic!("WinrtMtaGuard::enter_mta must fail on an STA thread"),
            }

            unsafe { CoUninitialize() };
        });
        handle.join().expect("STA test thread should not panic");
    }
}

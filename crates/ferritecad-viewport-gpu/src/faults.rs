// SPDX-License-Identifier: MIT
//! Never call back into wgpu while one of its locks may be held.
use ferritecad_types::{CadError, Result};
use std::sync::{Arc, Mutex};

#[derive(Debug, Default)]
pub(crate) struct Faults {
    first: Mutex<Option<String>>,
    lost: Mutex<Option<String>>,
}

impl Faults {
    pub(crate) fn watch(
        device: &wgpu::Device,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Arc<Self> {
        let faults = Arc::new(Self::default());
        let errors = Arc::downgrade(&faults);
        let wake = Arc::new(wake);
        let signal = wake.clone();
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            if let Some(errors) = errors.upgrade() {
                let mut slot = errors.first.lock().unwrap_or_else(|e| e.into_inner());
                if slot.is_none() {
                    *slot = Some(format!("{error:?}"));
                    drop(slot);
                    signal();
                }
            }
        }));
        let lost = Arc::downgrade(&faults);
        device.set_device_lost_callback(move |reason, message| {
            if let Some(errors) = lost.upgrade() {
                *errors.lost.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some(format!("device lost ({reason:?}): {message}"));
                wake();
            }
        });
        faults
    }

    pub(crate) fn check(&self) -> Result<()> {
        if let Some(message) = self.lost.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            return Err(CadError::rendering(message.clone()));
        }
        if let Some(message) = self.first.lock().unwrap_or_else(|e| e.into_inner()).take() {
            return Err(CadError::rendering(message));
        }
        Ok(())
    }
}

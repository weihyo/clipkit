use crate::{
    Backend, ClipboardAccess, ClipboardBatch, Result, WatchEvent, WatchOptions, WatcherShutdown,
    WriteError,
};

#[cfg(any(target_os = "linux", test))]
mod incr;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(any(windows, test))]
mod windows_batch;

pub(super) type WriteCheck = Box<dyn FnOnce() -> bool + Send>;

fn check_write(current: WriteCheck) -> Result<()> {
    if current() {
        Ok(())
    } else {
        Err(crate::ClipboardError::Cancelled)
    }
}

pub(super) struct Platform {
    pub(super) limits: crate::Limits,
    #[cfg(target_os = "linux")]
    backend: Backend,
    #[cfg(target_os = "linux")]
    owner: Option<linux::Owner>,
    #[cfg(target_os = "linux")]
    reader: Option<Box<linux::Display>>,
}

pub(super) trait Driver: Sized {
    fn detect() -> Result<Backend> {
        #[cfg(not(target_os = "linux"))]
        {
            Ok(Backend::Native)
        }
        #[cfg(target_os = "linux")]
        {
            linux::detect()
        }
    }
    fn new(backend: Backend) -> Result<Self>;
    fn read<T>(&mut self, read: impl FnOnce(&mut ClipboardAccess<'_>) -> Result<T>) -> Result<T>;
    fn clear(&mut self) -> std::result::Result<(), WriteError>;
    fn write(
        &mut self,
        batch: &ClipboardBatch,
        current: WriteCheck,
    ) -> std::result::Result<(), WriteError>;
    fn watch(
        backend: &Backend,
        options: WatchOptions,
        shutdown: &WatcherShutdown,
        on_event: &mut dyn FnMut(WatchEvent<'_>),
    ) -> Result<()>;
}

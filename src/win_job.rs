//! Tying the core's lifetime to the daemon on Windows.
//!
//! Task Scheduler stops a task with `TerminateProcess`, and terminating a process
//! does nothing to its children: the core would survive as an orphan, keep the
//! mixed port bound, and leave a stale `runtime/core.json` behind — so the next
//! login would find the port taken and refuse to start.
//!
//! A job object closes that hole at the kernel level. The core becomes a member
//! of a job whose only handle belongs to this process, and the job is armed with
//! `KILL_ON_JOB_CLOSE`: however this process dies — normal exit, `End task`,
//! Task Manager, a crash — the handle closes and the core goes with it.
//!
//! Only the daemon arms this. The interface must not: a core started by the TUI
//! is meant to outlive it (that is what `stop core on exit` is for).

use std::os::windows::io::RawHandle;

use anyhow::{Context, Result, bail};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};

/// An anonymous job object that kills its members when the last handle closes.
pub struct CoreJob {
    handle: HANDLE,
}

impl CoreJob {
    /// Create the job and arm it. Nothing is assigned until [`assign`](Self::assign).
    pub fn new() -> Result<Self> {
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            bail!(
                "CreateJobObject failed: {}",
                std::io::Error::last_os_error()
            );
        }
        let job = Self { handle };
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
        let ok = unsafe {
            SetInformationJobObject(
                job.handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                size,
            )
        };
        if ok == 0 {
            bail!(
                "SetInformationJobObject failed: {}",
                std::io::Error::last_os_error()
            );
        }
        Ok(job)
    }

    /// Put an already-running process into the job.
    pub fn assign(&self, process: RawHandle) -> Result<()> {
        let ok = unsafe { AssignProcessToJobObject(self.handle, process as HANDLE) };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            return Err(err).context("AssignProcessToJobObject failed");
        }
        Ok(())
    }
}

impl Drop for CoreJob {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.handle);
        }
    }
}

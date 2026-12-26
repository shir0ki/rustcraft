//! Host RAM detection, OS-level sidecar anti-orphan guard, and file manager opener.

use std::path::Path;

// =============================================================================
// N55/N56/N57 (v224-v226): Host RAM detection, OS-level Sidecar anti-orphan guard,
// and native file-manager opener.
// =============================================================================

/// N55 (v224): Detect total host physical RAM in MiB (falls back to 8192 MiB if unavailable).
#[cfg(feature = "offline-sandbox")]
pub fn detect_host_memory_mb() -> u64 {
    #[cfg(target_os = "linux")]
    {
        if let Ok(raw) = std::fs::read_to_string("/proc/meminfo") {
            for line in raw.lines() {
                if let Some(rest) = line.strip_prefix("MemTotal:") {
                    if let Some(kb) = rest
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<u64>().ok())
                    {
                        return kb / 1024;
                    }
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .output()
        {
            if out.status.success() {
                if let Ok(bytes) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>() {
                    return bytes / (1024 * 1024);
                }
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        #[repr(C)]
        struct MemoryStatusEx {
            dw_length: u32,
            dw_memory_load: u32,
            ull_total_phys: u64,
            ull_avail_phys: u64,
            ull_total_page_file: u64,
            ull_avail_page_file: u64,
            ull_total_virtual: u64,
            ull_avail_virtual: u64,
            ull_avail_extended_virtual: u64,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
        }
        let mut st = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        // SAFETY: `st.dw_length` is initialized to exact struct size per Win32 API contract.
        if unsafe { GlobalMemoryStatusEx(&mut st) } != 0 && st.ull_total_phys > 0 {
            return st.ull_total_phys / (1024 * 1024);
        }
    }
    8192
}

/// N56 (v225): Kernel-level anti-orphan guard binding the Java Sidecar child process lifetime
/// to the parent RustCraft process (Win32 Job Object `KILL_ON_JOB_CLOSE` on Windows;
/// lightweight parent-PID watchdog on macOS).
#[cfg(feature = "offline-sandbox")]
pub struct SidecarJobGuard {
    #[cfg(target_os = "windows")]
    handle: *mut core::ffi::c_void,
    #[cfg(target_os = "macos")]
    watchdog: Option<std::process::Child>,
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    _phantom: (),
}

#[cfg(all(target_os = "windows", feature = "offline-sandbox"))]
unsafe impl Send for SidecarJobGuard {}

#[cfg(feature = "offline-sandbox")]
impl SidecarJobGuard {
    /// Attach a spawned child process to a Win32 Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE (0x2000)`.
    #[cfg(target_os = "windows")]
    pub fn attach_child(child: &std::process::Child) -> Option<Self> {
        use std::os::windows::io::AsRawHandle;
        const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: u32 = 9;
        const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;

        #[repr(C)]
        struct JobObjectBasicLimitInformation {
            per_process_user_time_limit: i64,
            per_job_user_time_limit: i64,
            limit_flags: u32,
            minimum_working_set_size: usize,
            maximum_working_set_size: usize,
            active_process_limit: u32,
            affinity: usize,
            priority_class: u32,
            scheduling_class: u32,
        }
        #[repr(C)]
        struct IoCounters {
            read_operation_count: u64,
            write_operation_count: u64,
            other_operation_count: u64,
            read_transfer_count: u64,
            write_transfer_count: u64,
            other_transfer_count: u64,
        }
        #[repr(C)]
        struct JobObjectExtendedLimitInformation {
            basic_limit_information: JobObjectBasicLimitInformation,
            io_info: IoCounters,
            process_memory_limit: usize,
            job_memory_limit: usize,
            peak_process_memory_used: usize,
            peak_job_memory_used: usize,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn CreateJobObjectW(
                lp_job_attributes: *mut core::ffi::c_void,
                lp_name: *const u16,
            ) -> *mut core::ffi::c_void;
            fn SetInformationJobObject(
                h_job: *mut core::ffi::c_void,
                job_object_information_class: u32,
                lp_job_object_information: *const core::ffi::c_void,
                cb_job_object_information_length: u32,
            ) -> i32;
            fn AssignProcessToJobObject(
                h_job: *mut core::ffi::c_void,
                h_process: *mut core::ffi::c_void,
            ) -> i32;
            fn CloseHandle(h_object: *mut core::ffi::c_void) -> i32;
        }

        // SAFETY: Standard Win32 Job Object lifecycle with zeroed POD structs.
        unsafe {
            let job = CreateJobObjectW(core::ptr::null_mut(), core::ptr::null());
            if job.is_null() {
                return None;
            }
            let mut info: JobObjectExtendedLimitInformation = core::mem::zeroed();
            info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok_set = SetInformationJobObject(
                job,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                (&info as *const JobObjectExtendedLimitInformation).cast(),
                core::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
            );
            let proc_handle = child.as_raw_handle().cast();
            if ok_set == 0 || AssignProcessToJobObject(job, proc_handle) == 0 {
                CloseHandle(job);
                return None;
            }
            Some(Self { handle: job })
        }
    }

    #[cfg(target_os = "macos")]
    pub fn attach_child(child: &std::process::Child) -> Option<Self> {
        let ppid = std::process::id();
        let cpid = child.id();
        let watchdog = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                "while kill -0 \"$1\" 2>/dev/null; do sleep 1; done; kill -TERM \"$2\" 2>/dev/null || true",
                "rc-sidecar-watch",
                &ppid.to_string(),
                &cpid.to_string(),
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok();
        Some(Self { watchdog })
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    pub fn attach_child(_child: &std::process::Child) -> Option<Self> {
        Some(Self { _phantom: () })
    }
}

#[cfg(target_os = "macos")]
#[cfg(feature = "offline-sandbox")]
impl Drop for SidecarJobGuard {
    fn drop(&mut self) {
        if let Some(mut wd) = self.watchdog.take() {
            let _ = wd.kill();
            let _ = wd.wait();
        }
    }
}

#[cfg(target_os = "windows")]
#[cfg(feature = "offline-sandbox")]
impl Drop for SidecarJobGuard {
    fn drop(&mut self) {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn CloseHandle(h_object: *mut core::ffi::c_void) -> i32;
        }
        if !self.handle.is_null() {
            // SAFETY: Valid handle created by `CreateJobObjectW`.
            unsafe {
                CloseHandle(self.handle);
            }
            self.handle = core::ptr::null_mut();
        }
    }
}

/// N56 (v225): On Linux, configure `prctl(PR_SET_PDEATHSIG, SIGTERM)` in `pre_exec` with a
/// `getppid()` re-check so the child Java server receives `SIGTERM` (or exits immediately if the
/// parent died between `fork` and `prctl`). On macOS, `SidecarJobGuard` provides a parent-PID
/// watchdog complementing stdin-pipe EOF on parent death.
#[cfg(feature = "offline-sandbox")]
pub fn configure_sidecar_parent_death_signal(cmd: &mut std::process::Command) {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        const PR_SET_PDEATHSIG: i32 = 1;
        const SIGTERM: usize = 15;
        unsafe extern "C" {
            fn prctl(option: i32, arg2: usize, arg3: usize, arg4: usize, arg5: usize) -> i32;
            fn getpid() -> i32;
            fn getppid() -> i32;
            fn _exit(status: i32) -> !;
        }
        // SAFETY: Captured before fork; `prctl`, `getppid`, and `_exit` are async-signal-safe.
        let expected_ppid = unsafe { getpid() };
        // SAFETY: The closure runs in the forked child before `exec` and only invokes
        // async-signal-safe syscalls (`prctl`, `getppid`, `_exit`) with no heap allocation.
        unsafe {
            cmd.pre_exec(move || {
                let _ = prctl(PR_SET_PDEATHSIG, SIGTERM, 0, 0, 0);
                if getppid() != expected_ppid {
                    _exit(0);
                }
                Ok(())
            });
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = cmd;
    }
}

/// N57 (v226): Open a local directory in the OS file manager (`explorer` / `open` / `xdg-open`).
pub fn open_directory_in_file_manager(dir: &Path) -> Result<(), String> {
    if !dir.exists() {
        let _ = std::fs::create_dir_all(dir);
    }
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("explorer");
        c.arg(dir);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(dir);
        c
    };
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(dir);
        c
    };
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("无法打开目录 {}: {e}", dir.display()))
}

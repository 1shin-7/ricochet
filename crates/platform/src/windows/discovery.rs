//! Match visible top-level windows with process-list metadata. Window titles are display text.
use crate::Target;

fn identity(id: u64) -> Option<(usize, u32)> {
    let hwnd = id as u32;
    let pid = (id >> 32) as u32;
    (hwnd != 0 && pid != 0).then_some((hwnd as usize, pid))
}

fn handle_for(target: &Target, pids: &[u32]) -> Option<usize> {
    let (hwnd, pid) = identity(target.id)?;
    (pid == target.pid && pids.contains(&pid)).then_some(hwnd)
}

pub(crate) struct Candidate {
    hwnd: usize,
    pid: u32,
    title: String,
    client: (u32, u32),
    minimized: bool,
}

impl Candidate {
    // A window handle uses 32 significant bits on both Win32 and Win64.
    fn id(&self) -> u64 {
        (self.pid as u64) << 32 | (self.hwnd as u32 as u64)
    }

    #[cfg(test)]
    pub(crate) fn test(hwnd: usize, pid: u32, title: &str) -> Self {
        Self {
            hwnd,
            pid,
            title: title.to_owned(),
            client: (800, 600),
            minimized: false,
        }
    }
}

pub(crate) fn catalog(processes: &[u32], windows: &[Candidate]) -> Vec<Target> {
    let mut items: Vec<_> = windows
        .iter()
        .filter(|c| c.hwnd != 0 && c.pid != 0 && processes.contains(&c.pid))
        .filter(|c| c.minimized || (c.client.0 > 0 && c.client.1 > 0))
        .map(|c| Target {
            id: c.id(),
            pid: c.pid,
            title: c.title.clone(),
            width: c.client.0,
            height: c.client.1,
            minimized: c.minimized,
        })
        .collect();
    items.sort_unstable_by_key(|t| t.id);
    items.dedup_by_key(|t| t.id);
    items
}

#[cfg(windows)]
pub(crate) use native::{
    DpiScope, checked_bounds, client_bounds, cloaked, discover, identity_matches, locate, monitor,
    placement, processes,
};

fn matches_exe(name: &[u16], requested: &str) -> bool {
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    !requested.is_empty()
        && String::from_utf16(&name[..end]).is_ok_and(|n| n.eq_ignore_ascii_case(requested))
}

#[test]
fn revalidation_requires_original_pid_and_nonzero_hwnd() {
    let mut selected = catalog(&[17], &[Candidate::test(0xff00_1234, 17, "A")])
        .pop()
        .unwrap();
    assert_eq!(handle_for(&selected, &[17, 45]), Some(0xff00_1234));
    assert_eq!(handle_for(&selected, &[45]), None);
    selected.pid = 45;
    assert_eq!(handle_for(&selected, &[17, 45]), None);
    selected.id = 45 << 32;
    assert_eq!(handle_for(&selected, &[45]), None);
}

#[test]
fn executable_matching_is_exact() {
    let wide: Vec<_> = "demo.EXE\0unused".encode_utf16().collect();
    assert!(matches_exe(&wide, "DEMO.exe"));
    assert!(!matches_exe(&wide, "demo"));
    assert!(!matches_exe(&wide, "launcher.exe"));
    let wide: Vec<_> = "demo.exe.backup".encode_utf16().collect();
    assert!(!matches_exe(&wide, "demo.exe"));
}

#[cfg(windows)]
mod native {
    use super::*;
    use crate::{Monitor, Placement};
    use std::io;
    use windows_capture::window::Window;
    use windows_sys::Win32::{
        Foundation::{
            CloseHandle, ERROR_NO_MORE_FILES, GetLastError, HANDLE, HWND, INVALID_HANDLE_VALUE,
            POINT, RECT,
        },
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            Gdi::{
                ClientToScreen, DISPLAY_DEVICEW, EnumDisplayDevicesW, GetMonitorInfoW,
                MONITOR_DEFAULTTONULL, MONITORINFOEXW, MonitorFromWindow,
            },
        },
        System::Diagnostics::ToolHelp::*,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    };

    // ClientToScreen and GetWindowRect must use the same physical pixels as WGC.
    pub(crate) struct DpiScope(DPI_AWARENESS_CONTEXT);

    impl DpiScope {
        pub(crate) fn enter() -> Self {
            // SAFETY: change just this thread, then restore its original DPI context.
            Self(unsafe {
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            })
        }
    }
    impl Drop for DpiScope {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    SetThreadDpiAwarenessContext(self.0);
                }
            }
        }
    }

    struct Snapshot(HANDLE);
    impl Drop for Snapshot {
        fn drop(&mut self) {
            // SAFETY: a successfully created snapshot is owned solely by this guard.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    fn matching_pids(exe: &str) -> io::Result<Vec<u32>> {
        // SAFETY: request only system process metadata. The Win32 iterator writes
        // into a sized, initialized record and the guard closes on every exit.
        unsafe {
            let handle = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if handle == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            let list = Snapshot(handle);
            let mut entry = PROCESSENTRY32W {
                dwSize: size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut more = Process32FirstW(list.0, &mut entry);
            let mut ids = vec![];
            while more != 0 {
                if matches_exe(&entry.szExeFile, exe) {
                    ids.push(entry.th32ProcessID)
                }
                more = Process32NextW(list.0, &mut entry);
            }
            let last = GetLastError();
            if last != ERROR_NO_MORE_FILES {
                return Err(io::Error::from_raw_os_error(last as i32));
            }
            Ok(ids)
        }
    }
    pub(crate) fn identity_matches(hwnd: HWND, pid: u32) -> bool {
        let mut actual = 0;
        // SAFETY: user32 validates the handle and fills one PID.
        unsafe { GetWindowThreadProcessId(hwnd, &mut actual) != 0 && actual == pid }
    }

    fn client_rect(hwnd: HWND) -> Option<RECT> {
        let mut rect = RECT::default();
        let mut origin = POINT::default();
        // SAFETY: both outputs point to correctly sized local structures.
        if unsafe { GetClientRect(hwnd, &mut rect) == 0 || ClientToScreen(hwnd, &mut origin) == 0 }
        {
            return None;
        }
        Some(RECT {
            left: origin.x,
            top: origin.y,
            right: origin.x.checked_add(rect.right)?,
            bottom: origin.y.checked_add(rect.bottom)?,
        })
    }

    pub(crate) fn checked_bounds(rect: RECT, dpi: u32) -> Option<Placement> {
        let width = u32::try_from(rect.right.checked_sub(rect.left)?).ok()?;
        let height = u32::try_from(rect.bottom.checked_sub(rect.top)?).ok()?;
        (width > 0 && height > 0 && dpi > 0).then_some(Placement {
            left: rect.left,
            top: rect.top,
            width,
            height,
            dpi,
        })
    }

    pub(crate) fn client_bounds(hwnd: HWND) -> Option<Placement> {
        let rect = client_rect(hwnd)?;
        checked_bounds(rect, unsafe { GetDpiForWindow(hwnd) })
    }

    #[test]
    fn physical_client_extent_preserves_negative_monitor_origin_and_rejects_overflow() {
        let rect = RECT {
            left: -2050,
            top: -32,
            right: -34,
            bottom: 1070,
        };
        let client = checked_bounds(rect, 144).unwrap();
        assert_eq!((client.left, client.top), (-2050, -32));
        assert_eq!((client.width, client.height), (2016, 1102));
        assert!(checked_bounds(rect, 0).is_none());
        assert!(
            checked_bounds(
                RECT {
                    right: rect.left,
                    ..rect
                },
                144
            )
            .is_none()
        );
        assert!(
            checked_bounds(
                RECT {
                    bottom: i32::MAX,
                    ..rect
                },
                144
            )
            .is_none()
        );
    }

    pub(crate) fn cloaked(hwnd: HWND) -> bool {
        let mut flag = 0u32;
        // SAFETY: DWMWA_CLOAKED returns a DWORD.
        unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&mut flag as *mut u32).cast(),
                size_of::<u32>() as u32,
            ) >= 0
                && flag != 0
        }
    }

    fn monitor_info(info: &MONITORINFOEXW, interface: Option<&DISPLAY_DEVICEW>) -> Option<Monitor> {
        let rect = info.monitorInfo.rcMonitor;
        if rect.left >= rect.right || rect.top >= rect.bottom {
            return None;
        }
        let name = match interface {
            Some(device) if device.DeviceID[0] != 0 => &device.DeviceID[..],
            _ => &info.szDevice[..],
        };
        let end = name.iter().position(|&u| u == 0).unwrap_or(name.len());
        (end != 0).then(|| Monitor {
            name: String::from_utf16_lossy(&name[..end]),
            left: rect.left,
            top: rect.top,
        })
    }

    pub(crate) fn monitor(id: u64) -> Option<Monitor> {
        let (raw, pid) = identity(id)?;
        let hwnd = raw as HWND;
        if !identity_matches(hwnd, pid) {
            return None;
        }
        let _dpi = DpiScope::enter();
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let mut device = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        // SAFETY: both output structures declare their full sizes. The
        // extended monitor data provides a null-terminated device name.
        let found = unsafe {
            let display = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
            if display.is_null()
                || GetMonitorInfoW(display, (&raw mut info).cast()) == 0
                || !info.szDevice.contains(&0)
            {
                return None;
            }
            EnumDisplayDevicesW(
                info.szDevice.as_ptr(),
                0,
                &mut device,
                EDD_GET_DEVICE_INTERFACE_NAME,
            ) != 0
        };
        if !identity_matches(hwnd, pid) {
            return None;
        }
        monitor_info(&info, found.then_some(&device))
    }

    #[test]
    fn monitor_geometry_prefers_interface_path_and_keeps_the_full_display_origin() {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.rcMonitor = RECT {
            left: -1920,
            top: 120,
            right: 0,
            bottom: 1200,
        };
        info.monitorInfo.rcWork = RECT {
            left: -1890,
            top: 140,
            right: 0,
            bottom: 1150,
        };
        let mut device = DISPLAY_DEVICEW::default();
        for (out, ch) in info.szDevice.iter_mut().zip(r"\\.\DISPLAY2".encode_utf16()) {
            *out = ch;
        }
        let fallback = monitor_info(&info, None).unwrap();
        assert_eq!((fallback.left, fallback.top), (-1920, 120));
        assert_eq!(monitor_info(&info, Some(&device)), Some(fallback.clone()));
        for (out, ch) in device
            .DeviceID
            .iter_mut()
            .zip("monitor-2\0unused".encode_utf16())
        {
            *out = ch;
        }
        let stable = monitor_info(&info, Some(&device)).unwrap();
        assert_eq!(stable.name, "monitor-2");
        assert_ne!(stable.name, fallback.name);
        info.monitorInfo.rcMonitor.right = -1920;
        assert!(monitor_info(&info, Some(&device)).is_none());
    }

    pub(crate) fn placement(id: u64) -> Result<Placement, &'static str> {
        let (raw, pid) = identity(id).ok_or(i18n::invalid_window())?;
        let hwnd = raw as HWND;
        if !identity_matches(hwnd, pid) {
            return Err(i18n::window_closed());
        }
        // SAFETY: Win32 only reads the window state. Recheck the owning
        // process after sampling the bounds in case the handle was recycled.
        if unsafe { IsIconic(hwnd) != 0 } {
            return Err(i18n::window_minimized());
        }
        if unsafe { GetForegroundWindow() != hwnd || IsWindowVisible(hwnd) == 0 } || cloaked(hwnd) {
            return Err(i18n::waiting_for_focus());
        }
        let _dpi = DpiScope::enter();
        let client = client_bounds(hwnd).ok_or(i18n::waiting_for_a_frame())?;
        if !identity_matches(hwnd, pid) {
            return Err(i18n::window_closed());
        }
        Ok(client)
    }

    /// Pollable process metadata only. No window API is called on this path.
    pub fn processes(exe: &str) -> Result<Vec<u32>, String> {
        matching_pids(exe).map_err(|e| i18n::process_list_failed(e))
    }

    /// Enumerate candidate windows once per explicit scan request.
    pub fn discover(exe: &str, pids: &[u32]) -> Result<Vec<Target>, String> {
        let _dpi = DpiScope::enter();
        let mut candidates = Vec::new();
        if !pids.is_empty() {
            for window in Window::enumerate().map_err(|e| i18n::window_list_failed(e))? {
                let Ok(pid) = window.process_id() else {
                    continue;
                };
                if !pids.contains(&pid) {
                    continue;
                }
                let hwnd = window.as_raw_hwnd();
                // SAFETY: enumeration filters tool windows, children and hidden windows.
                if unsafe { !GetWindow(hwnd, GW_OWNER).is_null() } || cloaked(hwnd) {
                    continue;
                }
                let Some(client) = client_rect(hwnd) else {
                    continue;
                };
                let minimized = unsafe { IsIconic(hwnd) != 0 };
                let title = window
                    .title()
                    .ok()
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| exe.to_owned());
                if !identity_matches(hwnd, pid) {
                    continue;
                }
                candidates.push(Candidate {
                    hwnd: hwnd as usize,
                    pid,
                    title,
                    client: (
                        client.left.abs_diff(client.right),
                        client.top.abs_diff(client.bottom),
                    ),
                    minimized,
                });
            }
        }
        Ok(catalog(pids, &candidates))
    }

    pub(crate) fn locate(target: &Target, exe: &str) -> Result<Window, String> {
        // A previous scan binds a PID and HWND. Check that exact pair against
        // fresh process metadata and the current window, without a second scan.
        let raw = handle_for(target, &processes(exe)?).ok_or(i18n::process_ended_scan_again())?;
        let _dpi = DpiScope::enter();
        let hwnd = raw as HWND;
        let window = Window::from_raw_hwnd(hwnd);
        if !identity_matches(hwnd, target.pid)
            || !window.is_valid()
            || unsafe { !GetWindow(hwnd, GW_OWNER).is_null() }
            || cloaked(hwnd)
        {
            return Err(i18n::window_changed_scan_again().into());
        }
        if unsafe { IsIconic(hwnd) != 0 } {
            return Err(i18n::restore_the_game_window_first().into());
        }
        if !client_rect(hwnd).is_some_and(|r| r.right > r.left && r.bottom > r.top)
            || !identity_matches(hwnd, target.pid)
        {
            return Err(i18n::invalid_window().into());
        }
        Ok(window)
    }
}

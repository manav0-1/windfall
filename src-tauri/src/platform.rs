// Windows system probes: WebView2 runtime, microphone privacy consent and the
// active window's UI Automation tree. Non-Windows builds get inert fallbacks.

#[cfg(windows)]
mod imp {
    #![allow(clippy::upper_case_acronyms)]
    use std::ffi::c_void;
    use std::ptr;
    use windfall_core::display::{
        DisplayLayout, DisplayProbe, Monitor as DisplayMonitor, Rect as DisplayRect,
    };

    #[repr(C)]
    struct GUID {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct RECT {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    const CLSID_CUIAUTOMATION: GUID = GUID {
        data1: 0xff48dba4,
        data2: 0x60ef,
        data3: 0x4201,
        data4: [0xaa, 0x87, 0x54, 0x10, 0x3e, 0xef, 0x3e, 0xe4],
    };
    const IID_IUIAUTOMATION: GUID = GUID {
        data1: 0x30cbe57d,
        data2: 0xd9d0,
        data3: 0x452a,
        data4: [0xab, 0x13, 0x7a, 0xc5, 0xac, 0x48, 0x25, 0xee],
    };
    const HKEY_CURRENT_USER: isize = -2147483647;
    const HKEY_LOCAL_MACHINE: isize = -2147483646;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            hkey: isize,
            subkey: *const u16,
            value: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut c_void,
            size: *mut u32,
        ) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, mode: u32) -> i32;
        fn CoUninitialize();
        fn CoCreateInstance(
            clsid: *const GUID,
            outer: *mut c_void,
            context: u32,
            iid: *const GUID,
            out: *mut *mut c_void,
        ) -> i32;
    }

    #[link(name = "oleaut32")]
    extern "system" {
        fn SysFreeString(bstr: *mut u16);
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn reg_sz(root: isize, subkey: &str, value: &str) -> Option<String> {
        let subkey_w = wide(subkey);
        let value_w = wide(value);
        let mut size: u32 = 0;
        let status = unsafe {
            RegGetValueW(
                root,
                subkey_w.as_ptr(),
                value_w.as_ptr(),
                0x2, // RRF_RT_REG_SZ
                ptr::null_mut(),
                ptr::null_mut(),
                &mut size,
            )
        };
        if status != 0 || size == 0 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize / 2) + 1];
        let mut size_bytes = (buf.len() * 2) as u32;
        let status = unsafe {
            RegGetValueW(
                root,
                subkey_w.as_ptr(),
                value_w.as_ptr(),
                0x2,
                ptr::null_mut(),
                buf.as_mut_ptr() as *mut c_void,
                &mut size_bytes,
            )
        };
        if status != 0 {
            return None;
        }
        let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }

    #[link(name = "user32")]
    extern "system" {
        fn SetProcessDpiAwarenessContext(ctx: isize) -> i32;
        fn SetProcessDPIAware() -> i32;
    }

    pub fn enable_dpi_awareness() {
        unsafe {
            // Per-monitor v2 on Windows 10 1703+, plain DPI aware on older builds.
            if SetProcessDpiAwarenessContext(-4) == 0 {
                SetProcessDPIAware();
            }
        }
    }

    #[repr(C)]
    #[allow(non_snake_case)]
    struct MONITORINFOEXW {
        cbSize: u32,
        rcMonitor: RECT,
        rcWork: RECT,
        dwFlags: u32,
        szDevice: [u16; 32],
    }

    #[link(name = "user32")]
    extern "system" {
        fn EnumDisplayMonitors(
            hdc: isize,
            clip: *const RECT,
            callback: extern "system" fn(isize, isize, *mut RECT, isize) -> i32,
            data: isize,
        ) -> i32;
        fn GetMonitorInfoW(monitor: isize, info: *mut MONITORINFOEXW) -> i32;
        fn GetThreadDpiAwarenessContext() -> isize;
        fn AreDpiAwarenessContextsEqual(a: isize, b: isize) -> i32;
    }

    #[link(name = "shcore")]
    extern "system" {
        fn GetDpiForMonitor(monitor: isize, dpi_type: i32, dpi_x: *mut u32, dpi_y: *mut u32)
            -> i32;
        fn GetProcessDpiAwareness(process: isize, awareness: *mut i32) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
    }

    const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
    const MONITORINFOF_PRIMARY: u32 = 1;

    extern "system" fn collect_monitor(
        hmon: isize,
        _hdc: isize,
        _clip: *mut RECT,
        data: isize,
    ) -> i32 {
        let monitors = unsafe { &mut *(data as *mut Vec<DisplayMonitor>) };
        let mut info = MONITORINFOEXW {
            cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
            rcMonitor: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            rcWork: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            dwFlags: 0,
            szDevice: [0; 32],
        };
        let ok = unsafe { GetMonitorInfoW(hmon, &mut info) };
        if ok == 0 {
            return 1;
        }
        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        let dpi_ok = unsafe { GetDpiForMonitor(hmon, 0, &mut dpi_x, &mut dpi_y) };
        let scale_percent = if dpi_ok == 0 && dpi_x > 0 {
            ((dpi_x as f64) * 100.0 / 96.0).round() as u32
        } else {
            100
        };
        let name_len = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        let mut name = String::from_utf16_lossy(&info.szDevice[..name_len]);
        if name.is_empty() {
            name = format!("DISPLAY{}", monitors.len() + 1);
        }
        let bounds = DisplayRect::new(
            info.rcMonitor.left,
            info.rcMonitor.top,
            info.rcMonitor.right - info.rcMonitor.left,
            info.rcMonitor.bottom - info.rcMonitor.top,
        );
        let work_area = DisplayRect::new(
            info.rcWork.left,
            info.rcWork.top,
            info.rcWork.right - info.rcWork.left,
            info.rcWork.bottom - info.rcWork.top,
        );
        monitors.push(DisplayMonitor {
            name,
            bounds,
            work_area,
            scale_percent,
            primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
        });
        1
    }

    fn dpi_awareness_label() -> String {
        unsafe {
            let ctx = GetThreadDpiAwarenessContext();
            if AreDpiAwarenessContextsEqual(ctx, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) != 0 {
                return "per-monitor-v2".into();
            }
            let mut level: i32 = -1;
            if GetProcessDpiAwareness(GetCurrentProcess(), &mut level) == 0 {
                return match level {
                    0 => "unaware",
                    1 => "system",
                    2 => "per-monitor",
                    _ => "unknown",
                }
                .into();
            }
        }
        "unknown".into()
    }

    pub fn display_probe() -> Option<DisplayProbe> {
        let mut monitors: Vec<DisplayMonitor> = Vec::new();
        unsafe {
            EnumDisplayMonitors(
                0,
                ptr::null(),
                collect_monitor,
                &mut monitors as *mut _ as isize,
            );
        }
        let layout = DisplayLayout::from_monitors(monitors).ok()?;
        let os_build = reg_sz(
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
            "CurrentBuildNumber",
        )
        .and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(0);
        Some(DisplayProbe {
            os_build,
            dpi_awareness: dpi_awareness_label(),
            layout,
        })
    }

    pub fn webview2_available() -> bool {
        let key = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
        let paths = [
            (
                HKEY_LOCAL_MACHINE,
                format!("SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{key}"),
            ),
            (
                HKEY_LOCAL_MACHINE,
                format!("SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\{key}"),
            ),
            (
                HKEY_CURRENT_USER,
                format!("Software\\Microsoft\\EdgeUpdate\\Clients\\{key}"),
            ),
        ];
        paths.iter().any(|(root, subkey)| {
            reg_sz(*root, subkey, "pv")
                .map(|pv| !pv.trim().is_empty() && pv.trim() != "0.0.0.0")
                .unwrap_or(false)
        })
    }

    pub fn microphone_permission_ok() -> bool {
        let subkey = "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone";
        let machine = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone";
        let setting = reg_sz(HKEY_CURRENT_USER, subkey, "Value")
            .or_else(|| reg_sz(HKEY_LOCAL_MACHINE, machine, "Value"));
        match setting {
            // No explicit privacy toggle means the Windows default (allowed) applies.
            None => true,
            Some(value) => value.trim().eq_ignore_ascii_case("Allow"),
        }
    }

    unsafe fn release(obj: *mut c_void) {
        if obj.is_null() {
            return;
        }
        let vtable = *(obj as *mut *const *const c_void);
        let f: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtable.add(2));
        f(obj);
    }

    unsafe fn vtable_fn<F: Copy>(obj: *mut c_void, slot: usize) -> F {
        let vtable = *(obj as *mut *const *const c_void);
        std::mem::transmute_copy::<*const c_void, F>(&*vtable.add(slot))
    }

    unsafe fn element_name(el: *mut c_void) -> String {
        let get: extern "system" fn(*mut c_void, *mut *mut u16) -> i32 = vtable_fn(el, 23);
        let mut raw: *mut u16 = ptr::null_mut();
        if get(el, &mut raw) != 0 || raw.is_null() {
            return String::new();
        }
        let bytes = *(raw.sub(2) as *const u32);
        let len = (bytes / 2) as usize;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(raw, len));
        SysFreeString(raw);
        text
    }

    unsafe fn element_kind(el: *mut c_void) -> String {
        let get: extern "system" fn(*mut c_void, *mut *mut u16) -> i32 = vtable_fn(el, 22);
        let mut raw: *mut u16 = ptr::null_mut();
        if get(el, &mut raw) != 0 || raw.is_null() {
            return String::new();
        }
        let bytes = *(raw.sub(2) as *const u32);
        let len = (bytes / 2) as usize;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(raw, len));
        SysFreeString(raw);
        text
    }

    unsafe fn element_rect(el: *mut c_void) -> RECT {
        let get: extern "system" fn(*mut c_void, *mut RECT) -> i32 = vtable_fn(el, 43);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if get(el, &mut rect) != 0 {
            rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
        }
        rect
    }

    struct UiaSession {
        uia: *mut c_void,
        walker: *mut c_void,
        root: *mut c_void,
    }

    impl UiaSession {
        unsafe fn open(hwnd: isize) -> Option<Self> {
            let init = CoInitializeEx(ptr::null_mut(), 0x2);
            let should_uninit = init == 0 || init == 1;
            let mut uia: *mut c_void = ptr::null_mut();
            let hr = CoCreateInstance(
                &CLSID_CUIAUTOMATION,
                ptr::null_mut(),
                1, // CLSCTX_INPROC_SERVER
                &IID_IUIAUTOMATION,
                &mut uia,
            );
            if hr != 0 || uia.is_null() {
                if should_uninit {
                    CoUninitialize();
                }
                return None;
            }
            let get_root: extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
                vtable_fn(uia, 14);
            let mut walker: *mut c_void = ptr::null_mut();
            let mut root: *mut c_void = ptr::null_mut();
            if get_root(uia, &mut walker) != 0 || walker.is_null() {
                release(uia);
                if should_uninit {
                    CoUninitialize();
                }
                return None;
            }
            let from_handle: extern "system" fn(*mut c_void, isize, *mut *mut c_void) -> i32 =
                vtable_fn(uia, 6);
            if hwnd != 0 && from_handle(uia, hwnd, &mut root) != 0 {
                root = ptr::null_mut();
            }
            if root.is_null() {
                let get_root_el: extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
                    vtable_fn(uia, 5);
                get_root_el(uia, &mut root);
            }
            if root.is_null() {
                release(walker);
                release(uia);
                if should_uninit {
                    CoUninitialize();
                }
                return None;
            }
            Some(UiaSession { uia, walker, root })
        }

        unsafe fn first_child(&self, parent: *mut c_void) -> *mut c_void {
            let f: extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> i32 =
                vtable_fn(self.walker, 3);
            let mut child: *mut c_void = ptr::null_mut();
            if f(self.walker, parent, &mut child) != 0 {
                return ptr::null_mut();
            }
            child
        }

        unsafe fn next_sibling(&self, node: *mut c_void) -> *mut c_void {
            let f: extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> i32 =
                vtable_fn(self.walker, 5);
            let mut sibling: *mut c_void = ptr::null_mut();
            if f(self.walker, node, &mut sibling) != 0 {
                return ptr::null_mut();
            }
            sibling
        }

        unsafe fn walk(
            &self,
            node: *mut c_void,
            depth: usize,
            out: &mut Vec<(String, String, RECT)>,
            limit: usize,
        ) {
            if node.is_null() || out.len() >= limit || depth > 7 {
                return;
            }
            let name = element_name(node);
            let kind = element_kind(node);
            let rect = element_rect(node);
            if !name.trim().is_empty() {
                out.push((kind, name.trim().to_string(), rect));
                if out.len() >= limit {
                    return;
                }
            }
            let mut child = self.first_child(node);
            while !child.is_null() && out.len() < limit {
                self.walk(child, depth + 1, out, limit);
                let sibling = self.next_sibling(child);
                release(child);
                child = sibling;
            }
        }
    }

    impl Drop for UiaSession {
        fn drop(&mut self) {
            unsafe {
                release(self.root);
                release(self.walker);
                release(self.uia);
                CoUninitialize();
            }
        }
    }

    pub fn uia_tree(hwnd: isize, limit: usize) -> Vec<String> {
        unsafe {
            let Some(session) = UiaSession::open(hwnd) else {
                return Vec::new();
            };
            let mut nodes = Vec::new();
            session.walk(session.root, 0, &mut nodes, limit);
            nodes
                .into_iter()
                .map(|(kind, name, rect)| {
                    let label: String = name.chars().take(80).collect();
                    format!(
                        "{kind}: \"{label}\" @{},{} {}x{}",
                        rect.left,
                        rect.top,
                        (rect.right - rect.left).max(0),
                        (rect.bottom - rect.top).max(0)
                    )
                })
                .collect()
        }
    }

    /// Finds an element by accessible name and returns the center of its bounds,
    /// so a Click can target it through UI Automation instead of guessed coordinates.
    pub fn uia_find_target(hwnd: isize, wanted: &str) -> Option<(i32, i32)> {
        let wanted = wanted.trim().to_lowercase();
        if wanted.is_empty() {
            return None;
        }
        unsafe {
            let session = UiaSession::open(hwnd)?;
            let mut nodes = Vec::new();
            session.walk(session.root, 0, &mut nodes, 400);
            nodes.into_iter().find_map(|(_, name, rect)| {
                let width = rect.right - rect.left;
                let height = rect.bottom - rect.top;
                if name.to_lowercase() == wanted && width > 0 && height > 0 {
                    Some((rect.left + width / 2, rect.top + height / 2))
                } else {
                    None
                }
            })
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn enable_dpi_awareness() {}
    pub fn webview2_available() -> bool {
        false
    }
    pub fn microphone_permission_ok() -> bool {
        false
    }
    pub fn uia_tree(_hwnd: isize, _limit: usize) -> Vec<String> {
        Vec::new()
    }
    pub fn uia_find_target(_hwnd: isize, _wanted: &str) -> Option<(i32, i32)> {
        None
    }
    pub fn display_probe() -> Option<windfall_core::display::DisplayProbe> {
        None
    }
}

pub use imp::{
    display_probe, enable_dpi_awareness, microphone_permission_ok, uia_find_target, uia_tree,
    webview2_available,
};

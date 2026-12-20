use serde::{Deserialize, Serialize};

pub const SUPPORTED_SCALES_PERCENT: [u32; 8] = [100, 125, 150, 175, 200, 225, 250, 300];
pub const MIN_WINDOWS_BUILD: u32 = 17763;
pub const WINDOWS_11_BUILD: u32 = 22000;
pub const MIN_VISIBLE_WIDTH: i32 = 160;
pub const MIN_VISIBLE_HEIGHT: i32 = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    pub fn is_valid(&self) -> bool {
        self.width > 0 && self.height > 0
    }

    pub fn right(&self) -> i32 {
        self.x.saturating_add(self.width)
    }

    pub fn bottom(&self) -> i32 {
        self.y.saturating_add(self.height)
    }

    pub fn intersection(&self, other: &Rect) -> Option<Rect> {
        let left = self.x.max(other.x);
        let top = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        if right > left && bottom > top {
            Some(Rect::new(left, top, right - left, bottom - top))
        } else {
            None
        }
    }

    pub fn union(&self, other: &Rect) -> Rect {
        let left = self.x.min(other.x);
        let top = self.y.min(other.y);
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Rect::new(left, top, right - left, bottom - top)
    }

    pub fn contains(&self, other: &Rect) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Monitor {
    pub name: String,
    pub bounds: Rect,
    pub work_area: Rect,
    pub scale_percent: u32,
    pub primary: bool,
}

impl Monitor {
    pub fn logical_width(&self) -> i32 {
        scale_to_logical(self.bounds.width, self.scale_percent)
    }

    pub fn logical_height(&self) -> i32 {
        scale_to_logical(self.bounds.height, self.scale_percent)
    }
}

pub fn scale_to_logical(physical: i32, scale_percent: u32) -> i32 {
    if scale_percent == 0 {
        return physical;
    }
    ((physical as f64) * 100.0 / (scale_percent as f64)).round() as i32
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayLayout {
    pub monitors: Vec<Monitor>,
    pub virtual_desktop: Rect,
}

impl DisplayLayout {
    pub fn from_monitors(monitors: Vec<Monitor>) -> Result<Self, String> {
        if monitors.is_empty() {
            return Err("no monitors were detected".into());
        }
        for monitor in &monitors {
            if !monitor.bounds.is_valid() {
                return Err(format!("{} has an invalid size", monitor.name));
            }
            if !monitor.work_area.is_valid() {
                return Err(format!("{} has an invalid work area", monitor.name));
            }
            if monitor.scale_percent == 0 {
                return Err(format!("{} has an unknown scale factor", monitor.name));
            }
        }
        let mut virtual_desktop = monitors[0].bounds;
        for monitor in &monitors[1..] {
            virtual_desktop = virtual_desktop.union(&monitor.bounds);
        }
        Ok(DisplayLayout {
            monitors,
            virtual_desktop,
        })
    }

    pub fn primary(&self) -> Option<&Monitor> {
        self.monitors
            .iter()
            .find(|m| m.primary)
            .or_else(|| self.monitors.first())
    }

    pub fn monitor_count(&self) -> usize {
        self.monitors.len()
    }

    pub fn monitor_label(&self) -> String {
        self.monitors
            .iter()
            .map(|m| format!("{} {}%", m.name, m.scale_percent))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayObservation {
    pub os_build: u32,
    #[serde(default)]
    pub dpi_awareness: String,
    #[serde(default)]
    pub capture: Option<Rect>,
    #[serde(default)]
    pub window: Option<Rect>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmokeExpectation {
    pub expected_monitors: Option<usize>,
    pub expected_primary_scale_percent: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmokeCheck {
    pub id: String,
    pub label: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmokeReport {
    pub checks: Vec<SmokeCheck>,
    pub passed: bool,
}

pub fn windows_release(build: u32) -> &'static str {
    if build >= WINDOWS_11_BUILD {
        "Windows 11"
    } else if build >= MIN_WINDOWS_BUILD {
        "Windows 10"
    } else {
        "Unsupported Windows"
    }
}

pub fn is_per_monitor_aware(label: &str) -> bool {
    matches!(
        label.trim().to_ascii_lowercase().as_str(),
        "per-monitor" | "per-monitor-v2"
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayProbe {
    pub os_build: u32,
    pub dpi_awareness: String,
    pub layout: DisplayLayout,
}

impl DisplayProbe {
    pub fn summary_lines(&self) -> Vec<String> {
        let vd = self.layout.virtual_desktop;
        vec![
            format!(
                "os: {} (build {})",
                windows_release(self.os_build),
                self.os_build
            ),
            format!("dpi: {}", self.dpi_awareness),
            format!("displays: {}", self.layout.monitor_label()),
            format!(
                "virtual-desktop: {}x{} at ({}, {})",
                vd.width, vd.height, vd.x, vd.y
            ),
        ]
    }
}

pub fn capture_covers_desktop(
    layout: &DisplayLayout,
    capture_width: i32,
    capture_height: i32,
) -> bool {
    let vd = layout.virtual_desktop;
    vd.is_valid() && capture_width == vd.width && capture_height == vd.height
}

pub fn window_visible_on(monitors: &[Monitor], window: &Rect) -> bool {
    if !window.is_valid() {
        return false;
    }
    monitors.iter().any(|monitor| {
        monitor
            .work_area
            .intersection(window)
            .map(|visible| {
                visible.width >= MIN_VISIBLE_WIDTH && visible.height >= MIN_VISIBLE_HEIGHT
            })
            .unwrap_or(false)
    })
}

pub fn smoke_report(
    layout: &DisplayLayout,
    observation: &DisplayObservation,
    expectation: &SmokeExpectation,
) -> SmokeReport {
    let mut checks = Vec::new();

    let os_ok = observation.os_build >= MIN_WINDOWS_BUILD;
    checks.push(SmokeCheck {
        id: "os-version".into(),
        label: "Windows 10 or 11".into(),
        ok: os_ok,
        detail: format!(
            "{} (build {})",
            windows_release(observation.os_build),
            observation.os_build
        ),
    });

    let awareness = observation.dpi_awareness.trim().to_ascii_lowercase();
    let aware_ok = is_per_monitor_aware(&awareness);
    checks.push(SmokeCheck {
        id: "dpi-awareness".into(),
        label: "Process is per-monitor DPI aware".into(),
        ok: aware_ok,
        detail: if awareness.is_empty() {
            "DPI awareness was not reported".into()
        } else {
            awareness
        },
    });

    let scales_supported = layout
        .monitors
        .iter()
        .all(|m| SUPPORTED_SCALES_PERCENT.contains(&m.scale_percent));
    checks.push(SmokeCheck {
        id: "scaling-supported".into(),
        label: "Display scaling is a Windows standard step".into(),
        ok: scales_supported,
        detail: layout.monitor_label(),
    });

    if let Some(expected) = expectation.expected_primary_scale_percent {
        let primary_scale = layout.primary().map(|m| m.scale_percent).unwrap_or(0);
        checks.push(SmokeCheck {
            id: "scaling-expected".into(),
            label: "Primary display scaling matches the test run".into(),
            ok: primary_scale == expected,
            detail: format!("primary at {}% (expected {}%)", primary_scale, expected),
        });
    }

    if let Some(expected) = expectation.expected_monitors {
        let actual = layout.monitor_count();
        checks.push(SmokeCheck {
            id: "monitor-count".into(),
            label: "Monitor count matches the test run".into(),
            ok: actual == expected,
            detail: format!("{} monitor(s) detected (expected {})", actual, expected),
        });
    }

    let work_areas_ok = layout
        .monitors
        .iter()
        .all(|m| m.work_area.intersection(&m.bounds).is_some());
    checks.push(SmokeCheck {
        id: "work-areas".into(),
        label: "Every work area lies on its monitor".into(),
        ok: work_areas_ok,
        detail: layout
            .monitors
            .iter()
            .map(|m| {
                format!(
                    "{} work area {}x{} on {}x{}",
                    m.name, m.work_area.width, m.work_area.height, m.bounds.width, m.bounds.height
                )
            })
            .collect::<Vec<_>>()
            .join("; "),
    });

    let vd = layout.virtual_desktop;
    let (capture_ok, capture_detail) = match observation.capture {
        Some(capture) => {
            let ok = capture == vd;
            let detail = format!(
                "capture {}x{} at ({}, {}) vs virtual desktop {}x{} at ({}, {})",
                capture.width,
                capture.height,
                capture.x,
                capture.y,
                vd.width,
                vd.height,
                vd.x,
                vd.y
            );
            (ok, detail)
        }
        None => (false, "no capture dimensions were reported".into()),
    };
    checks.push(SmokeCheck {
        id: "virtual-desktop-capture".into(),
        label: "Capture covers the whole virtual desktop at physical pixels".into(),
        ok: capture_ok,
        detail: capture_detail,
    });

    let (window_ok, window_detail) = match observation.window {
        Some(window) => (
            window_visible_on(&layout.monitors, &window),
            format!(
                "window {}x{} at ({}, {})",
                window.width, window.height, window.x, window.y
            ),
        ),
        None => (false, "no application window was reported".into()),
    };
    checks.push(SmokeCheck {
        id: "window-placement".into(),
        label: "Application window is reachable on a monitor".into(),
        ok: window_ok,
        detail: window_detail,
    });

    let passed = checks.iter().all(|c| c.ok);
    SmokeReport { checks, passed }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(name: &str, x: i32, y: i32, w: i32, h: i32, scale: u32, primary: bool) -> Monitor {
        Monitor {
            name: name.into(),
            bounds: Rect::new(x, y, w, h),
            work_area: Rect::new(x, y, w, h - if primary { 48 } else { 40 }),
            scale_percent: scale,
            primary,
        }
    }

    fn dual_layout() -> DisplayLayout {
        DisplayLayout::from_monitors(vec![
            monitor("DISPLAY1", 0, 0, 2880, 1620, 150, true),
            monitor("DISPLAY2", -2560, 0, 2560, 1440, 100, false),
        ])
        .unwrap()
    }

    #[test]
    fn recognises_windows_10_and_11_builds() {
        assert_eq!(windows_release(17134), "Unsupported Windows");
        assert_eq!(windows_release(17763), "Windows 10");
        assert_eq!(windows_release(19045), "Windows 10");
        assert_eq!(windows_release(22000), "Windows 11");
        assert_eq!(windows_release(26100), "Windows 11");
    }

    #[test]
    fn keeps_virtual_desktop_in_physical_pixels_across_scales() {
        let single =
            DisplayLayout::from_monitors(vec![monitor("DISPLAY1", 0, 0, 2880, 1620, 150, true)])
                .unwrap();
        assert_eq!(single.virtual_desktop, Rect::new(0, 0, 2880, 1620));
        assert_eq!(single.monitors[0].logical_width(), 1920);
        assert_eq!(single.monitors[0].logical_height(), 1080);

        let at_100 =
            DisplayLayout::from_monitors(vec![monitor("DISPLAY1", 0, 0, 1920, 1080, 100, true)])
                .unwrap();
        assert_eq!(at_100.virtual_desktop, Rect::new(0, 0, 1920, 1080));
        assert_eq!(at_100.monitors[0].logical_width(), 1920);
    }

    #[test]
    fn unions_monitors_with_negative_origins() {
        let layout = dual_layout();
        assert_eq!(layout.monitor_count(), 2);
        assert_eq!(layout.virtual_desktop, Rect::new(-2560, 0, 5440, 1620));
        assert_eq!(layout.primary().unwrap().name, "DISPLAY1");
        assert_eq!(layout.monitor_label(), "DISPLAY1 150%, DISPLAY2 100%");
    }

    #[test]
    fn rejects_empty_or_invalid_monitors() {
        assert!(DisplayLayout::from_monitors(Vec::new()).is_err());
        let bad = Monitor {
            name: "DISPLAY1".into(),
            bounds: Rect::new(0, 0, 0, 1080),
            work_area: Rect::new(0, 0, 1920, 1040),
            scale_percent: 100,
            primary: true,
        };
        assert!(DisplayLayout::from_monitors(vec![bad]).is_err());
        let mut zero_scale = monitor("DISPLAY1", 0, 0, 1920, 1080, 100, true);
        zero_scale.scale_percent = 0;
        assert!(DisplayLayout::from_monitors(vec![zero_scale]).is_err());
    }

    #[test]
    fn dual_monitor_150_percent_run_passes() {
        let layout = dual_layout();
        let observation = DisplayObservation {
            os_build: 22631,
            dpi_awareness: "per-monitor-v2".into(),
            capture: Some(Rect::new(-2560, 0, 5440, 1620)),
            window: Some(Rect::new(100, 80, 1100, 800)),
        };
        let expectation = SmokeExpectation {
            expected_monitors: Some(2),
            expected_primary_scale_percent: Some(150),
        };
        let report = smoke_report(&layout, &observation, &expectation);
        assert!(report.passed, "{:?}", report.checks);
        assert_eq!(report.checks.len(), 8);
    }

    #[test]
    fn single_monitor_100_percent_run_passes() {
        let layout =
            DisplayLayout::from_monitors(vec![monitor("DISPLAY1", 0, 0, 1920, 1080, 100, true)])
                .unwrap();
        let observation = DisplayObservation {
            os_build: 19045,
            dpi_awareness: "per-monitor-v2".into(),
            capture: Some(Rect::new(0, 0, 1920, 1080)),
            window: Some(Rect::new(0, 420, 1100, 800)),
        };
        let expectation = SmokeExpectation {
            expected_monitors: Some(1),
            expected_primary_scale_percent: Some(100),
        };
        let report = smoke_report(&layout, &observation, &expectation);
        assert!(report.passed, "{:?}", report.checks);
    }

    #[test]
    fn fails_when_capture_was_scaled_down_by_dpi_or_cropped_to_primary() {
        let layout = dual_layout();
        let observation = DisplayObservation {
            os_build: 22631,
            dpi_awareness: "system".into(),
            capture: Some(Rect::new(0, 0, 1920, 1080)),
            window: Some(Rect::new(100, 80, 1100, 800)),
        };
        let expectation = SmokeExpectation {
            expected_monitors: Some(2),
            expected_primary_scale_percent: Some(150),
        };
        let report = smoke_report(&layout, &observation, &expectation);
        assert!(!report.passed);
        let failed: Vec<&str> = report
            .checks
            .iter()
            .filter(|c| !c.ok)
            .map(|c| c.id.as_str())
            .collect();
        assert!(failed.contains(&"dpi-awareness"));
        assert!(failed.contains(&"virtual-desktop-capture"));
    }

    #[test]
    fn fails_when_expectations_do_not_match_the_machine() {
        let layout =
            DisplayLayout::from_monitors(vec![monitor("DISPLAY1", 0, 0, 1920, 1080, 100, true)])
                .unwrap();
        let observation = DisplayObservation {
            os_build: 17134,
            dpi_awareness: "unaware".into(),
            capture: Some(Rect::new(0, 0, 1920, 1080)),
            window: Some(Rect::new(0, 0, 1100, 800)),
        };
        let expectation = SmokeExpectation {
            expected_monitors: Some(2),
            expected_primary_scale_percent: Some(150),
        };
        let report = smoke_report(&layout, &observation, &expectation);
        assert!(!report.passed);
        let failed: Vec<&str> = report
            .checks
            .iter()
            .filter(|c| !c.ok)
            .map(|c| c.id.as_str())
            .collect();
        assert!(failed.contains(&"os-version"));
        assert!(failed.contains(&"scaling-expected"));
        assert!(failed.contains(&"monitor-count"));
    }

    #[test]
    fn detects_window_off_screen_and_accepts_partial_titlebar() {
        let layout = dual_layout();
        let window = Rect::new(100, 80, 1100, 800);
        assert!(window_visible_on(&layout.monitors, &window));
        let partially_visible = Rect::new(-2300, 80, 1100, 800);
        assert!(window_visible_on(&layout.monitors, &partially_visible));
        let off_screen = Rect::new(6000, 80, 1100, 800);
        assert!(!window_visible_on(&layout.monitors, &off_screen));
        let sliver = Rect::new(2800, 80, 1100, 800);
        assert!(!window_visible_on(&layout.monitors, &sliver));
    }

    #[test]
    fn rejects_missing_observations() {
        let layout = dual_layout();
        let observation = DisplayObservation {
            os_build: 22631,
            dpi_awareness: "per-monitor-v2".into(),
            capture: None,
            window: None,
        };
        let report = smoke_report(&layout, &observation, &SmokeExpectation::default());
        assert!(!report.passed);
        let failed: Vec<&str> = report
            .checks
            .iter()
            .filter(|c| !c.ok)
            .map(|c| c.id.as_str())
            .collect();
        assert_eq!(failed, vec!["virtual-desktop-capture", "window-placement"]);
    }

    #[test]
    fn capture_covers_desktop_requires_physical_virtual_desktop_size() {
        let layout = dual_layout();
        assert!(capture_covers_desktop(&layout, 5440, 1620));
        assert!(!capture_covers_desktop(&layout, 2880, 1620));
        assert!(!capture_covers_desktop(&layout, 1920, 1080));
        assert!(!capture_covers_desktop(&layout, 0, 0));
    }

    #[test]
    fn probe_summary_lists_build_scales_and_virtual_desktop() {
        let probe = DisplayProbe {
            os_build: 22631,
            dpi_awareness: "per-monitor-v2".into(),
            layout: dual_layout(),
        };
        let lines = probe.summary_lines();
        assert_eq!(
            lines,
            vec![
                "os: Windows 11 (build 22631)".to_string(),
                "dpi: per-monitor-v2".to_string(),
                "displays: DISPLAY1 150%, DISPLAY2 100%".to_string(),
                "virtual-desktop: 5440x1620 at (-2560, 0)".to_string(),
            ]
        );
        let value = serde_json::to_value(&probe).unwrap();
        assert!(value.get("osBuild").is_some());
        assert!(value.get("dpiAwareness").is_some());
        assert_eq!(value["layout"]["virtualDesktop"]["width"], 5440);
        assert_eq!(value["layout"]["monitors"][0]["scalePercent"], 150);
    }

    #[test]
    fn rect_intersection_and_contains() {
        let a = Rect::new(0, 0, 100, 100);
        let b = Rect::new(50, 50, 100, 100);
        assert_eq!(a.intersection(&b), Some(Rect::new(50, 50, 50, 50)));
        assert_eq!(a.intersection(&Rect::new(200, 0, 10, 10)), None);
        assert!(a.contains(&Rect::new(10, 10, 50, 50)));
        assert!(!a.contains(&b));
        assert_eq!(a.union(&b), Rect::new(0, 0, 150, 150));
    }
}

#requires -Version 5.1
<#
.SYNOPSIS
  Windows 10/11, display scaling and multi-monitor smoke test for Windfall.

.DESCRIPTION
  Measures the real display layout, captures the full virtual desktop, launches
  Windfall.exe and moves its window onto every monitor to confirm per-monitor DPI
  changes. Writes a JSON report and exits non-zero when any check fails.

  Expected runs on a Windows laptop:
    * Windows 10 or 11 at 100% scaling, single display
    * Windows 11 (or 10) at 150% scaling, single display
    * Two or more displays (extended), mixed scaling such as 150% + 100%

.PARAMETER Exe
  Path to Windfall.exe. Defaults to src-tauri\target\release\windfall.exe in the repo.

.PARAMETER Scaling
  Expected primary display scaling percent, or Any to only require a standard step.

.PARAMETER Monitors
  Expected monitor count, or 0 to skip the count check.

.PARAMETER SkipApp
  Only probe the display environment; do not launch Windfall.exe.

.PARAMETER ReportPath
  Where to write the JSON report. Defaults to %TEMP%\windfall-smoke-report.json.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\smoke-windows.ps1 -Scaling 100 -Monitors 1

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\smoke-windows.ps1 -Scaling 150 -Monitors 1

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\smoke-windows.ps1 -Scaling 150 -Monitors 2
#>
[CmdletBinding()]
param(
    [string]$Exe = "",
    [ValidateSet("Any", "100", "125", "150", "175", "200", "225", "250", "300")]
    [string]$Scaling = "Any",
    [int]$Monitors = 0,
    [switch]$SkipApp,
    [string]$ReportPath = "",
    [int]$TimeoutSeconds = 25
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $Exe) {
    $Exe = Join-Path $repoRoot "src-tauri\target\release\windfall.exe"
}
if (-not $ReportPath) {
    $ReportPath = Join-Path $env:TEMP "windfall-smoke-report.json"
}

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

public static class WindfallNative
{
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct MONITORINFOEX
    {
        public int cbSize;
        public RECT rcMonitor;
        public RECT rcWork;
        public uint dwFlags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)]
        public string szDevice;
    }

    public delegate bool MonitorEnumProc(IntPtr hMonitor, IntPtr hdc, ref RECT lprcMonitor, IntPtr dwData);

    [DllImport("user32.dll")]
    public static extern bool EnumDisplayMonitors(IntPtr hdc, IntPtr clip, MonitorEnumProc callback, IntPtr data);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern bool GetMonitorInfo(IntPtr hMonitor, ref MONITORINFOEX info);

    [DllImport("shcore.dll")]
    public static extern int GetDpiForMonitor(IntPtr monitor, int dpiType, out uint dpiX, out uint dpiY);

    [DllImport("shcore.dll")]
    public static extern int GetProcessDpiAwareness(IntPtr process, out int awareness);

    [DllImport("shcore.dll")]
    public static extern int SetProcessDpiAwareness(int awareness);

    [DllImport("user32.dll")]
    public static extern IntPtr GetThreadDpiAwarenessContext();

    [DllImport("user32.dll")]
    public static extern bool AreDpiAwarenessContextsEqual(IntPtr a, IntPtr b);

    [DllImport("user32.dll")]
    public static extern bool SetProcessDpiAwarenessContext(IntPtr value);

    [DllImport("user32.dll")]
    public static extern int GetSystemMetrics(int index);

    [DllImport("user32.dll")]
    public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);

    [DllImport("user32.dll")]
    public static extern bool MoveWindow(IntPtr hwnd, int x, int y, int width, int height, bool repaint);

    [DllImport("user32.dll")]
    public static extern bool ShowWindow(IntPtr hwnd, int command);

    [DllImport("user32.dll")]
    public static extern uint GetDpiForWindow(IntPtr hwnd);

    [DllImport("user32.dll")]
    public static extern bool IsWindowVisible(IntPtr hwnd);

    [DllImport("kernel32.dll")]
    public static extern IntPtr GetCurrentProcess();

    public class MonitorInfo
    {
        public string Name;
        public int X, Y, Width, Height;
        public int WorkX, WorkY, WorkWidth, WorkHeight;
        public uint Dpi;
        public int ScalePercent;
        public bool Primary;
    }

    public static List<MonitorInfo> GetMonitors()
    {
        var list = new List<MonitorInfo>();
        EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, delegate(IntPtr h, IntPtr hdc, ref RECT r, IntPtr d)
        {
            var info = new MONITORINFOEX();
            info.cbSize = Marshal.SizeOf(typeof(MONITORINFOEX));
            if (GetMonitorInfo(h, ref info))
            {
                uint dx, dy;
                int hr = GetDpiForMonitor(h, 0, out dx, out dy);
                uint dpi = (hr == 0 && dx > 0) ? dx : 96;
                list.Add(new MonitorInfo
                {
                    Name = info.szDevice,
                    X = info.rcMonitor.Left,
                    Y = info.rcMonitor.Top,
                    Width = info.rcMonitor.Right - info.rcMonitor.Left,
                    Height = info.rcMonitor.Bottom - info.rcMonitor.Top,
                    WorkX = info.rcWork.Left,
                    WorkY = info.rcWork.Top,
                    WorkWidth = info.rcWork.Right - info.rcWork.Left,
                    WorkHeight = info.rcWork.Bottom - info.rcWork.Top,
                    Dpi = dpi,
                    ScalePercent = (int)Math.Round(dpi * 100.0 / 96.0),
                    Primary = (info.dwFlags & 1) != 0
                });
            }
            return true;
        }, IntPtr.Zero);
        return list;
    }

    public static bool BecomePerMonitorAware()
    {
        if (AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(), new IntPtr(-4))) return true;
        if (SetProcessDpiAwarenessContext(new IntPtr(-4))) return true;
        try
        {
            if (SetProcessDpiAwareness(2) == 0) return true;
        }
        catch { }
        return AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(), new IntPtr(-4));
    }

    public static string GetDpiAwarenessLabel()
    {
        if (AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(), new IntPtr(-4))) return "per-monitor-v2";
        int awareness;
        if (GetProcessDpiAwareness(GetCurrentProcess(), out awareness) == 0)
        {
            if (awareness == 0) return "unaware";
            if (awareness == 1) return "system";
            if (awareness == 2) return "per-monitor";
        }
        return "unknown";
    }

    public static string GetProcessDpiAwarenessLabel(IntPtr processHandle)
    {
        int awareness;
        if (GetProcessDpiAwareness(processHandle, out awareness) == 0)
        {
            if (awareness == 0) return "unaware";
            if (awareness == 1) return "system";
            if (awareness == 2) return "per-monitor";
        }
        return "unknown";
    }

    public static int[] GetWindowRectArray(IntPtr hwnd)
    {
        RECT r;
        if (!GetWindowRect(hwnd, out r)) return null;
        return new int[] { r.Left, r.Top, r.Right - r.Left, r.Bottom - r.Top };
    }

    public static bool MoveWindowRect(IntPtr hwnd, int x, int y, int width, int height)
    {
        return MoveWindow(hwnd, x, y, width, height, true);
    }
}
'@

$checks = New-Object System.Collections.Generic.List[object]
function Add-Check([string]$id, [string]$label, [bool]$ok, [string]$detail) {
    $checks.Add([pscustomobject]@{ id = $id; label = $label; ok = $ok; detail = $detail })
}

$supportedScales = @(100, 125, 150, 175, 200, 225, 250, 300)

$awarenessSet = [WindfallNative]::BecomePerMonitorAware()
$hostAwareness = [WindfallNative]::GetDpiAwarenessLabel()

$monitorList = @()
foreach ($m in [WindfallNative]::GetMonitors()) {
    $monitorList += [pscustomobject]@{
        name = $m.Name
        bounds = [pscustomobject]@{ x = $m.X; y = $m.Y; width = $m.Width; height = $m.Height }
        workArea = [pscustomobject]@{ x = $m.WorkX; y = $m.WorkY; width = $m.WorkWidth; height = $m.WorkHeight }
        scalePercent = $m.ScalePercent
        dpi = $m.Dpi
        primary = [bool]$m.Primary
    }
}

$vd = [pscustomobject]@{
    x = [WindfallNative]::GetSystemMetrics(76)
    y = [WindfallNative]::GetSystemMetrics(77)
    width = [WindfallNative]::GetSystemMetrics(78)
    height = [WindfallNative]::GetSystemMetrics(79)
}

$capture = $null
$captureError = ""
try {
    Add-Type -AssemblyName System.Drawing
    if ($vd.width -gt 0 -and $vd.height -gt 0) {
        $bitmap = New-Object System.Drawing.Bitmap($vd.width, $vd.height)
        try {
            $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
            try {
                $graphics.CopyFromScreen($vd.x, $vd.y, 0, 0, $bitmap.Size)
            } finally {
                $graphics.Dispose()
            }
            $capture = [pscustomobject]@{
                x = $vd.x
                y = $vd.y
                width = $bitmap.Width
                height = $bitmap.Height
            }
        } finally {
            $bitmap.Dispose()
        }
    } else {
        $captureError = "virtual desktop has no size"
    }
} catch {
    $captureError = $_.Exception.Message
}

$osKey = "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion"
$osBuild = 0
$productName = ""
$displayVersion = ""
try {
    $cv = Get-ItemProperty -Path $osKey -ErrorAction Stop
    $osBuild = [int]$cv.CurrentBuildNumber
    $productName = [string]$cv.ProductName
    $displayVersion = [string]$cv.DisplayVersion
} catch {
    $osBuild = [Environment]::OSVersion.Version.Build
}
$release = if ($osBuild -ge 22000) { "Windows 11" } elseif ($osBuild -ge 17763) { "Windows 10" } else { "Unsupported Windows" }
$edition = $productName.Replace("Windows 10", "").Replace("Windows 11", "").Trim()
$osLabel = ("{0} {1} - build {2} {3}" -f $release, $edition, $osBuild, $displayVersion).Trim()

Add-Check "os-version" "Windows 10 or 11" ($osBuild -ge 17763) $osLabel

$scalesOk = $monitorList.Count -gt 0
foreach ($m in $monitorList) {
    if ($supportedScales -notcontains $m.scalePercent) { $scalesOk = $false }
}
$scaleLabels = ($monitorList | ForEach-Object { "{0} {1}%" -f $_.name, $_.scalePercent }) -join ", "
Add-Check "scaling-supported" "Display scaling is a Windows standard step" $scalesOk $scaleLabels

if ($Scaling -ne "Any") {
    $primary = $monitorList | Where-Object { $_.primary } | Select-Object -First 1
    if (-not $primary) { $primary = $monitorList | Select-Object -First 1 }
    $primaryScale = if ($primary) { [int]$primary.scalePercent } else { 0 }
    Add-Check "scaling-expected" "Primary display scaling matches the test run" ($primaryScale -eq [int]$Scaling) ("primary at {0}% (expected {1}%)" -f $primaryScale, $Scaling)
}

if ($Monitors -gt 0) {
    Add-Check "monitor-count" "Monitor count matches the test run" ($monitorList.Count -eq $Monitors) ("{0} monitor(s) detected (expected {1})" -f $monitorList.Count, $Monitors)
}

$workAreasOk = $monitorList.Count -gt 0
foreach ($m in $monitorList) {
    $overlapW = [Math]::Min($m.bounds.x + $m.bounds.width, $m.workArea.x + $m.workArea.width) - [Math]::Max($m.bounds.x, $m.workArea.x)
    $overlapH = [Math]::Min($m.bounds.y + $m.bounds.height, $m.workArea.y + $m.workArea.height) - [Math]::Max($m.bounds.y, $m.workArea.y)
    if ($overlapW -le 0 -or $overlapH -le 0) { $workAreasOk = $false }
}
$workDetail = ($monitorList | ForEach-Object { "{0} work area {1}x{2} on {3}x{4}" -f $_.name, $_.workArea.width, $_.workArea.height, $_.bounds.width, $_.bounds.height }) -join "; "
Add-Check "work-areas" "Every work area lies on its monitor" $workAreasOk $workDetail

$unionOk = $monitorList.Count -gt 0
$left = 0; $top = 0; $right = 0; $bottom = 0
if ($monitorList.Count -gt 0) {
    $left = ($monitorList | ForEach-Object { $_.bounds.x } | Measure-Object -Minimum).Minimum
    $top = ($monitorList | ForEach-Object { $_.bounds.y } | Measure-Object -Minimum).Minimum
    $right = ($monitorList | ForEach-Object { $_.bounds.x + $_.bounds.width } | Measure-Object -Maximum).Maximum
    $bottom = ($monitorList | ForEach-Object { $_.bounds.y + $_.bounds.height } | Measure-Object -Maximum).Maximum
    $unionOk = ($left -eq $vd.x -and $top -eq $vd.y -and ($right - $left) -eq $vd.width -and ($bottom - $top) -eq $vd.height)
}
Add-Check "virtual-desktop-union" "Monitor bounds union equals the virtual desktop" $unionOk ("monitors union {0}x{1} at ({2}, {3}) vs virtual desktop {4}x{5} at ({6}, {7})" -f ($right - $left), ($bottom - $top), $left, $top, $vd.width, $vd.height, $vd.x, $vd.y)

$captureOk = $false
$captureDetail = $captureError
if ($capture) {
    $captureOk = ($capture.x -eq $vd.x -and $capture.y -eq $vd.y -and $capture.width -eq $vd.width -and $capture.height -eq $vd.height)
    $captureDetail = "capture {0}x{1} at ({2}, {3}) vs virtual desktop {4}x{5} at ({6}, {7})" -f $capture.width, $capture.height, $capture.x, $capture.y, $vd.width, $vd.height, $vd.x, $vd.y
}
Add-Check "virtual-desktop-capture" "Capture covers the whole virtual desktop at physical pixels" $captureOk $captureDetail

$app = $null
$observedAwareness = $hostAwareness
$process = $null

try {
    if (-not $SkipApp) {
        $exeExists = Test-Path -LiteralPath $Exe
        Add-Check "app-binary" "Windfall executable exists" $exeExists $Exe
        if ($exeExists) {
            $process = Start-Process -FilePath $Exe -PassThru
            $hwnd = [IntPtr]::Zero
            $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
            while ((Get-Date) -lt $deadline) {
                if ($process.HasExited) { break }
                $process.Refresh()
                if ($process.MainWindowHandle -ne [IntPtr]::Zero -and [WindfallNative]::IsWindowVisible($process.MainWindowHandle)) {
                    $hwnd = $process.MainWindowHandle
                    break
                }
                Start-Sleep -Milliseconds 250
            }

            $observedAwareness = "unknown"
            if (-not $process.HasExited) {
                try {
                    $observedAwareness = [WindfallNative]::GetProcessDpiAwarenessLabel($process.Handle)
                } catch {
                    $observedAwareness = "unknown"
                }
            }

            $windowRect = $null
            $monitorDpiTests = @()
            if ($hwnd -ne [IntPtr]::Zero) {
                $rectArr = [WindfallNative]::GetWindowRectArray($hwnd)
                if ($rectArr) {
                    $windowRect = [pscustomobject]@{ x = $rectArr[0]; y = $rectArr[1]; width = $rectArr[2]; height = $rectArr[3] }
                }
                [void][WindfallNative]::ShowWindow($hwnd, 9)
                foreach ($m in $monitorList) {
                    $targetW = [Math]::Max(400, [Math]::Min($(if ($windowRect) { $windowRect.width } else { 1000 }), $m.workArea.width - 80))
                    $targetH = [Math]::Max(300, [Math]::Min($(if ($windowRect) { $windowRect.height } else { 700 }), $m.workArea.height - 80))
                    $targetX = $m.workArea.x + 40
                    $targetY = $m.workArea.y + 40
                    $moved = [WindfallNative]::MoveWindowRect($hwnd, $targetX, $targetY, $targetW, $targetH)
                    $seenDpi = 0
                    $waitUntil = (Get-Date).AddMilliseconds(1500)
                    while ((Get-Date) -lt $waitUntil) {
                        $seenDpi = [WindfallNative]::GetDpiForWindow($hwnd)
                        if ($seenDpi -eq $m.dpi) { break }
                        Start-Sleep -Milliseconds 100
                    }
                    Start-Sleep -Milliseconds 150
                    $afterArr = [WindfallNative]::GetWindowRectArray($hwnd)
                    $onMonitor = $false
                    if ($afterArr) {
                        $visW = [Math]::Min($afterArr[0] + $afterArr[2], $m.workArea.x + $m.workArea.width) - [Math]::Max($afterArr[0], $m.workArea.x)
                        $visH = [Math]::Min($afterArr[1] + $afterArr[3], $m.workArea.y + $m.workArea.height) - [Math]::Max($afterArr[1], $m.workArea.y)
                        $onMonitor = ($visW -ge 160 -and $visH -ge 48)
                    }
                    $monitorDpiTests += [pscustomobject]@{
                        monitor = $m.name
                        expectedDpi = $m.dpi
                        observedDpi = $seenDpi
                        moved = [bool]$moved
                        onMonitor = [bool]$onMonitor
                        ok = ([bool]$moved -and $onMonitor -and ($seenDpi -eq $m.dpi))
                    }
                }
                if ($rectArr) {
                    [void][WindfallNative]::MoveWindowRect($hwnd, $rectArr[0], $rectArr[1], $rectArr[2], $rectArr[3])
                }
            }

            $windowAppeared = ($hwnd -ne [IntPtr]::Zero)
            $windowDetail = if ($windowAppeared -and $windowRect) {
                "window {0}x{1} at ({2}, {3})" -f $windowRect.width, $windowRect.height, $windowRect.x, $windowRect.y
            } elseif ($process.HasExited) {
                "process exited with code {0} before showing a window" -f $process.ExitCode
            } else {
                "no visible window after {0} s" -f $TimeoutSeconds
            }
            Add-Check "app-window" "Windfall launches and shows its window" $windowAppeared $windowDetail

            $placementOk = $false
            if ($windowRect) {
                foreach ($m in $monitorList) {
                    $visW = [Math]::Min($windowRect.x + $windowRect.width, $m.workArea.x + $m.workArea.width) - [Math]::Max($windowRect.x, $m.workArea.x)
                    $visH = [Math]::Min($windowRect.y + $windowRect.height, $m.workArea.y + $m.workArea.height) - [Math]::Max($windowRect.y, $m.workArea.y)
                    if ($visW -ge 160 -and $visH -ge 48) { $placementOk = $true }
                }
            }
            Add-Check "window-placement" "Application window is reachable on a monitor" $placementOk $windowDetail

            $dpiTestOk = ($monitorDpiTests.Count -gt 0)
            $dpiTestDetail = @()
            foreach ($t in $monitorDpiTests) {
                if (-not $t.ok) { $dpiTestOk = $false }
                $dpiTestDetail += ("{0}: {1} dpi (expected {2}){3}" -f $t.monitor, $t.observedDpi, $t.expectedDpi, $(if ($t.ok) { "" } else { " FAILED" }))
            }
            Add-Check "app-per-monitor-dpi" "Window follows DPI when moved to each monitor" $dpiTestOk ($dpiTestDetail -join "; ")

            $app = [pscustomobject]@{
                path = $Exe
                started = $true
                windowShown = $windowAppeared
                window = $windowRect
                dpiAwareness = $observedAwareness
                monitorDpiTests = $monitorDpiTests
            }
        }
    }
} finally {
    if ($process -and -not $process.HasExited) {
        Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
    }
}

Add-Check "dpi-awareness" "Observed process is per-monitor DPI aware" ($observedAwareness -eq "per-monitor-v2" -or $observedAwareness -eq "per-monitor") $observedAwareness

$failed = @($checks | Where-Object { -not $_.ok })
$passed = ($checks.Count -gt 0 -and $failed.Count -eq 0)

$report = [pscustomobject]@{
    generatedAt = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    machine = $env:COMPUTERNAME
    os = [pscustomobject]@{
        release = $release
        productName = $productName
        displayVersion = $displayVersion
        build = $osBuild
        supported = ($osBuild -ge 17763)
    }
    expectations = [pscustomobject]@{
        scaling = $Scaling
        monitors = $Monitors
        skipApp = [bool]$SkipApp
    }
    hostDpiAwareness = $hostAwareness
    dpiAwareness = $observedAwareness
    monitors = $monitorList
    virtualDesktop = $vd
    capture = $capture
    captureError = $captureError
    app = $app
    checks = $checks
    passed = [bool]$passed
}

try {
    $reportDir = Split-Path -Parent $ReportPath
    if ($reportDir -and -not (Test-Path -LiteralPath $reportDir)) {
        New-Item -ItemType Directory -Path $reportDir -Force | Out-Null
    }
    $report | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath $ReportPath -Encoding UTF8
} catch {
    Write-Host ("Could not write report: {0}" -f $_.Exception.Message)
}

foreach ($c in $checks) {
    $mark = if ($c.ok) { "PASS" } else { "FAIL" }
    Write-Host ("[{0}] {1}: {2}" -f $mark, $c.id, $c.detail)
}
Write-Host ("Report: {0}" -f $ReportPath)

if ($passed) {
    Write-Host "Display smoke test passed."
    exit 0
}
Write-Host "Display smoke test failed."
exit 1

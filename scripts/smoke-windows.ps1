#requires -Version 5.1
<#
.SYNOPSIS
  Windows 10/11, display scaling and multi-monitor smoke test for Windfall.

.DESCRIPTION
  Measures the real display layout, captures the full virtual desktop, launches
  Windfall.exe and moves its window onto every monitor to confirm per-monitor DPI
  changes and that the window fits each work area. Writes timestamped JSON and
  Markdown reports. Each check and manual checklist item has a status of PASS,
  FAIL, BLOCKED or NOT RUN. Virtual/remote displays are reported as such and are
  never counted as physical multi-monitor validation.

  Expected runs on a Windows laptop:
    * Windows 10 or 11 at 100% scaling, single display
    * Windows 11 (or 10) at 150% scaling, single display
    * Two or more physical displays (extended), mixed scaling such as 150% + 100% (-MixedDpi)

.PARAMETER Exe
  Path to Windfall.exe. Defaults to src-tauri\target\release\windfall.exe in the repo.

.PARAMETER Scaling
  Expected primary display scaling percent, or Any to only require a standard step.

.PARAMETER Monitors
  Expected monitor count, or 0 to skip the count check.

.PARAMETER MixedDpi
  Require at least two different display scaling values (mixed-DPI multi-monitor).

.PARAMETER SkipApp
  Only probe the display environment; do not launch Windfall.exe.

.PARAMETER ManualResults
  Optional JSON file with manual checklist results:
  { "M1": { "status": "PASS", "note": "..." }, ... }. Items not listed are NOT RUN.

.PARAMETER RequirePhysical
  Treat a virtual or remote display environment as FAIL instead of BLOCKED.

.PARAMETER ReportPath
  Where to write the JSON report. A Markdown report is written next to it with the
  same base name and .md. Defaults to a timestamped file in %TEMP%.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\smoke-windows.ps1 -Scaling 100 -Monitors 1

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\smoke-windows.ps1 -Scaling 150 -Monitors 1

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\smoke-windows.ps1 -Scaling 150 -Monitors 2 -MixedDpi -RequirePhysical -ManualResults manual-results.json
#>
[CmdletBinding()]
param(
    [string]$Exe = "",
    [ValidateSet("Any", "100", "125", "150", "175", "200", "225", "250", "300")]
    [string]$Scaling = "Any",
    [int]$Monitors = 0,
    [switch]$MixedDpi,
    [switch]$SkipApp,
    [string]$ManualResults = "",
    [switch]$RequirePhysical,
    [string]$ReportPath = "",
    [int]$TimeoutSeconds = 25
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $Exe) {
    $Exe = Join-Path $repoRoot "src-tauri\target\release\windfall.exe"
}
if (-not $ReportPath) {
    $ReportPath = Join-Path $env:TEMP ("windfall-smoke-report-{0}.json" -f (Get-Date).ToString("yyyyMMdd-HHmmss"))
}
$MarkdownPath = [IO.Path]::ChangeExtension($ReportPath, ".md")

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
$validStatuses = @("PASS", "FAIL", "BLOCKED", "NOT RUN")
function Add-Check([string]$id, [string]$label, [string]$status, [string]$detail) {
    if ($validStatuses -notcontains $status) { throw "Invalid check status: $status" }
    $checks.Add([pscustomobject]@{ id = $id; label = $label; status = $status; ok = ($status -eq "PASS"); detail = $detail })
}
function Get-CheckStatus([bool]$condition) {
    if ($condition) { return "PASS" }
    return "FAIL"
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

# Physical displays are the ones with an EDID entry (WmiMonitorID). Remote,
# virtual and indirect displays do not provide EDID and are never counted as a
# physical multi-monitor validation.
$edidAvailable = $false
$physicalMonitorCount = 0
try {
    $edidMonitors = @(Get-CimInstance -Namespace root\wmi -ClassName WmiMonitorID -ErrorAction Stop)
    $edidAvailable = $true
    $physicalMonitorCount = $edidMonitors.Count
} catch {
    $edidAvailable = $false
}
$videoControllers = @()
try {
    $videoControllers = @(Get-CimInstance -ClassName Win32_VideoController -ErrorAction Stop | ForEach-Object { [string]$_.Name })
} catch {
    $videoControllers = @()
}
$virtualPattern = 'Virtual|Remote|RDP|Hyper-V|Basic Display|Mirage|Idd|Indirect|Citrix|VMware|VirtualBox|Parsec|Spacedesk|QXL|Red Hat|Docker'
$virtualControllers = @($videoControllers | Where-Object { $_ -match $virtualPattern })
$virtualMonitorCount = [Math]::Max(0, $monitorList.Count - $physicalMonitorCount)

if (-not $edidAvailable) {
    $environmentKind = "unknown"
} elseif ($physicalMonitorCount -eq 0) {
    $environmentKind = "virtual"
} elseif ($physicalMonitorCount -ge $monitorList.Count -and $virtualControllers.Count -eq 0) {
    $environmentKind = "physical"
} else {
    $environmentKind = "mixed"
}
$physicalValidation = ($environmentKind -eq "physical")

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

Add-Check "os-version" "Windows 10 or 11" (Get-CheckStatus ($osBuild -ge 17763)) $osLabel

$envDetail = "environment={0}; displays={1}; physical={2}; virtual={3}; controllers={4}" -f $environmentKind, $monitorList.Count, $physicalMonitorCount, $virtualMonitorCount, ($videoControllers -join ", ")
$envStatus = "PASS"
if (-not $physicalValidation) {
    $envStatus = if ($RequirePhysical) { "FAIL" } else { "BLOCKED" }
    $envDetail = "$envDetail. Virtual or remote display environment is not physical multi-monitor validation."
}
Add-Check "display-environment" "Displays are physical monitors (not virtual or remote)" $envStatus $envDetail

$scalesOk = $monitorList.Count -gt 0
foreach ($m in $monitorList) {
    if ($supportedScales -notcontains $m.scalePercent) { $scalesOk = $false }
}
$scaleLabels = ($monitorList | ForEach-Object { "{0} {1}%" -f $_.name, $_.scalePercent }) -join ", "
Add-Check "scaling-supported" "Display scaling is a Windows standard step" (Get-CheckStatus $scalesOk) $scaleLabels

if ($Scaling -ne "Any") {
    $primary = $monitorList | Where-Object { $_.primary } | Select-Object -First 1
    if (-not $primary) { $primary = $monitorList | Select-Object -First 1 }
    $primaryScale = if ($primary) { [int]$primary.scalePercent } else { 0 }
    Add-Check "scaling-expected" "Primary display scaling matches the test run" (Get-CheckStatus ($primaryScale -eq [int]$Scaling)) ("primary at {0}% (expected {1}%)" -f $primaryScale, $Scaling)
}

if ($MixedDpi) {
    $distinctScales = @($monitorList | ForEach-Object { $_.scalePercent } | Sort-Object -Unique)
    Add-Check "mixed-dpi" "At least two displays use different scaling values" (Get-CheckStatus ($distinctScales.Count -ge 2)) ("scaling values: {0}" -f (($distinctScales | ForEach-Object { "$_%" }) -join ", "))
}

if ($Monitors -gt 0) {
    if (-not $physicalValidation) {
        $countStatus = if ($RequirePhysical) { "FAIL" } else { "BLOCKED" }
        Add-Check "monitor-count" "Physical monitor count matches the test run" $countStatus ("{0} display(s) detected, {1} physical, {2} virtual/remote (expected {3} physical)" -f $monitorList.Count, $physicalMonitorCount, $virtualMonitorCount, $Monitors)
    } else {
        Add-Check "monitor-count" "Physical monitor count matches the test run" (Get-CheckStatus ($physicalMonitorCount -eq $Monitors)) ("{0} physical monitor(s) detected (expected {1})" -f $physicalMonitorCount, $Monitors)
    }
}

$workAreasOk = $monitorList.Count -gt 0
foreach ($m in $monitorList) {
    $overlapW = [Math]::Min($m.bounds.x + $m.bounds.width, $m.workArea.x + $m.workArea.width) - [Math]::Max($m.bounds.x, $m.workArea.x)
    $overlapH = [Math]::Min($m.bounds.y + $m.bounds.height, $m.workArea.y + $m.workArea.height) - [Math]::Max($m.bounds.y, $m.workArea.y)
    if ($overlapW -le 0 -or $overlapH -le 0) { $workAreasOk = $false }
}
$workDetail = ($monitorList | ForEach-Object { "{0} work area {1}x{2} on {3}x{4}" -f $_.name, $_.workArea.width, $_.workArea.height, $_.bounds.width, $_.bounds.height }) -join "; "
Add-Check "work-areas" "Every work area lies on its monitor" (Get-CheckStatus $workAreasOk) $workDetail

$unionOk = $monitorList.Count -gt 0
$left = 0; $top = 0; $right = 0; $bottom = 0
if ($monitorList.Count -gt 0) {
    $left = ($monitorList | ForEach-Object { $_.bounds.x } | Measure-Object -Minimum).Minimum
    $top = ($monitorList | ForEach-Object { $_.bounds.y } | Measure-Object -Minimum).Minimum
    $right = ($monitorList | ForEach-Object { $_.bounds.x + $_.bounds.width } | Measure-Object -Maximum).Maximum
    $bottom = ($monitorList | ForEach-Object { $_.bounds.y + $_.bounds.height } | Measure-Object -Maximum).Maximum
    $unionOk = ($left -eq $vd.x -and $top -eq $vd.y -and ($right - $left) -eq $vd.width -and ($bottom - $top) -eq $vd.height)
}
Add-Check "virtual-desktop-union" "Monitor bounds union equals the virtual desktop" (Get-CheckStatus $unionOk) ("monitors union {0}x{1} at ({2}, {3}) vs virtual desktop {4}x{5} at ({6}, {7})" -f ($right - $left), ($bottom - $top), $left, $top, $vd.width, $vd.height, $vd.x, $vd.y)

$captureOk = $false
$captureDetail = $captureError
if ($capture) {
    $captureOk = ($capture.x -eq $vd.x -and $capture.y -eq $vd.y -and $capture.width -eq $vd.width -and $capture.height -eq $vd.height)
    $captureDetail = "capture {0}x{1} at ({2}, {3}) vs virtual desktop {4}x{5} at ({6}, {7})" -f $capture.width, $capture.height, $capture.x, $capture.y, $vd.width, $vd.height, $vd.x, $vd.y
}
Add-Check "virtual-desktop-capture" "Capture covers the whole virtual desktop at physical pixels" (Get-CheckStatus $captureOk) $captureDetail

$app = $null
$observedAwareness = 'unknown'
$process = $null
$windowRect = $null
$monitorDpiTests = @()
$uiBoundsTests = @()

try {
    if (-not $SkipApp) {
        $exeExists = Test-Path -LiteralPath $Exe -PathType Leaf
        Add-Check "app-binary" "Windfall executable exists" (Get-CheckStatus $exeExists) $Exe
        if ($exeExists) {
            try {
                $process = Start-Process -FilePath $Exe -PassThru -ErrorAction Stop
            } catch {
                # Keep the OS error in the report and still fail CI on a launch failure.
                Add-Check "app-window" "Windfall launches and shows its window" "FAIL" $_.Exception.Message
            }
        } else {
            Add-Check "app-window" "Windfall launches and shows its window" "NOT RUN" "Executable is missing"
        }
        if (-not $process) {
            $app = [pscustomobject]@{ path = $Exe; started = $false; windowShown = $false }
            foreach ($id in @("window-placement", "app-per-monitor-dpi", "app-ui-bounds")) {
                Add-Check $id "Window check" "NOT RUN" "Windfall did not start"
            }
        } else {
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
                    $uiFits = $false
                    $boundsDetail = "no window rect"
                    if ($afterArr) {
                        $workRight = $m.workArea.x + $m.workArea.width
                        $workBottom = $m.workArea.y + $m.workArea.height
                        $visW = [Math]::Min($afterArr[0] + $afterArr[2], $workRight) - [Math]::Max($afterArr[0], $m.workArea.x)
                        $visH = [Math]::Min($afterArr[1] + $afterArr[3], $workBottom) - [Math]::Max($afterArr[1], $m.workArea.y)
                        $onMonitor = ($visW -ge 160 -and $visH -ge 48)
                        $fitsWidth = ($afterArr[2] -le $m.workArea.width -and $afterArr[2] -ge 320)
                        $fitsHeight = ($afterArr[3] -le $m.workArea.height -and $afterArr[3] -ge 240)
                        $insideWorkArea = ($afterArr[0] -ge $m.workArea.x -and $afterArr[1] -ge $m.workArea.y -and ($afterArr[0] + $afterArr[2]) -le $workRight -and ($afterArr[1] + $afterArr[3]) -le $workBottom)
                        $uiFits = ($fitsWidth -and $fitsHeight -and $insideWorkArea)
                        $boundsDetail = "window {0}x{1} at ({2}, {3}) vs work area {4}x{5} at ({6}, {7}), visible {8}x{9}" -f $afterArr[2], $afterArr[3], $afterArr[0], $afterArr[1], $m.workArea.width, $m.workArea.height, $m.workArea.x, $m.workArea.y, $visW, $visH
                    }
                    $monitorDpiTests += [pscustomobject]@{
                        monitor = $m.name
                        expectedDpi = $m.dpi
                        observedDpi = $seenDpi
                        moved = [bool]$moved
                        onMonitor = [bool]$onMonitor
                        uiFits = [bool]$uiFits
                        detail = $boundsDetail
                        ok = ([bool]$moved -and $onMonitor -and ($seenDpi -eq $m.dpi) -and $uiFits)
                    }
                    $uiBoundsTests += [pscustomobject]@{
                        monitor = $m.name
                        scalePercent = $m.scalePercent
                        fits = [bool]$uiFits
                        detail = $boundsDetail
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
            Add-Check "app-window" "Windfall launches and shows its window" (Get-CheckStatus $windowAppeared) $windowDetail

            $placementOk = $false
            if ($windowRect) {
                foreach ($m in $monitorList) {
                    $visW = [Math]::Min($windowRect.x + $windowRect.width, $m.workArea.x + $m.workArea.width) - [Math]::Max($windowRect.x, $m.workArea.x)
                    $visH = [Math]::Min($windowRect.y + $windowRect.height, $m.workArea.y + $m.workArea.height) - [Math]::Max($windowRect.y, $m.workArea.y)
                    if ($visW -ge 160 -and $visH -ge 48) { $placementOk = $true }
                }
            }
            Add-Check "window-placement" "Application window is reachable on a monitor" (Get-CheckStatus $placementOk) $windowDetail

            $dpiTestOk = ($monitorDpiTests.Count -gt 0)
            $dpiTestDetail = @()
            foreach ($t in $monitorDpiTests) {
                if (-not $t.ok) { $dpiTestOk = $false }
                $dpiTestDetail += ("{0}: {1} dpi (expected {2}){3}" -f $t.monitor, $t.observedDpi, $t.expectedDpi, $(if ($t.ok) { "" } else { " FAILED" }))
            }
            Add-Check "app-per-monitor-dpi" "Window follows DPI when moved to each monitor" (Get-CheckStatus $dpiTestOk) ($dpiTestDetail -join "; ")

            $boundsOk = ($uiBoundsTests.Count -gt 0)
            $boundsAll = @()
            foreach ($t in $uiBoundsTests) {
                if (-not $t.fits) { $boundsOk = $false }
                $boundsAll += ("{0} @ {1}%: {2}" -f $t.monitor, $t.scalePercent, $t.detail)
            }
            Add-Check "app-ui-bounds" "Window and UI fit inside each monitor work area without clipping" (Get-CheckStatus $boundsOk) ($boundsAll -join "; ")

            $app = [pscustomobject]@{
                path = $Exe
                started = $true
                windowShown = $windowAppeared
                window = $windowRect
                dpiAwareness = $observedAwareness
                monitorDpiTests = $monitorDpiTests
                uiBoundsTests = $uiBoundsTests
            }
        }
    } else {
        foreach ($id in @("app-binary", "app-window", "window-placement", "app-per-monitor-dpi", "app-ui-bounds")) {
            Add-Check $id "Application check (skipped with -SkipApp)" "NOT RUN" "-SkipApp was passed"
        }
    }
} finally {
    if ($process -and -not $process.HasExited) {
        Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
    }
}

if ($SkipApp) {
    Add-Check "dpi-awareness" "Observed process is per-monitor DPI aware" "NOT RUN" "-SkipApp was passed"
} elseif (-not $process) {
    Add-Check "dpi-awareness" "Observed process is per-monitor DPI aware" "NOT RUN" "Windfall did not start"
} else {
    Add-Check "dpi-awareness" "Observed process is per-monitor DPI aware" (Get-CheckStatus ($observedAwareness -eq "per-monitor-v2" -or $observedAwareness -eq "per-monitor")) $observedAwareness
}

$manualItems = @(
    @{ id = "M1"; label = "System check" },
    @{ id = "M2"; label = "First-run setup" },
    @{ id = "M3"; label = "Provider key and restart persistence" },
    @{ id = "M4"; label = "On-device voice" },
    @{ id = "M5"; label = "Screen capture and dry run" },
    @{ id = "M6"; label = "Auto-act loop" },
    @{ id = "M7"; label = "Panic stop, global Ctrl+Alt+Esc" },
    @{ id = "M8"; label = "Panic stop, in-window and tray" },
    @{ id = "M9"; label = "Dangerous actions policy" },
    @{ id = "M10"; label = "Tray, native menu and close" },
    @{ id = "M11"; label = "Settings persistence" },
    @{ id = "M12"; label = "Launch at login" },
    @{ id = "M13"; label = "Pause on battery" },
    @{ id = "M14"; label = "Support bundle redaction" },
    @{ id = "M15"; label = "Crash report" },
    @{ id = "M16"; label = "Signed updates: tamper rejection and rollback" },
    @{ id = "M17"; label = "Uninstall" }
)
$manualStatus = @{}
$manualNote = @{}
if ($ManualResults) {
    if (-not (Test-Path -LiteralPath $ManualResults)) {
        throw "Manual results file not found: $ManualResults"
    }
    $rawManual = Get-Content -LiteralPath $ManualResults -Raw | ConvertFrom-Json
    foreach ($prop in $rawManual.PSObject.Properties) {
        $value = $prop.Value
        $statusText = ""
        if ($value -is [string]) {
            $statusText = $value
        } elseif ($value) {
            $statusText = [string]$value.status
            if ($value.PSObject.Properties["note"]) { $manualNote[$prop.Name] = [string]$value.note }
        }
        $statusText = $statusText.Trim().ToUpper()
        if ($validStatuses -notcontains $statusText) {
            throw "Manual result $($prop.Name) has invalid status '$statusText' (use PASS, FAIL, BLOCKED or NOT RUN)."
        }
        $manualStatus[$prop.Name] = $statusText
    }
}
$manualChecks = @()
foreach ($item in $manualItems) {
    $status = if ($manualStatus.ContainsKey($item.id)) { $manualStatus[$item.id] } else { "NOT RUN" }
    $note = if ($manualNote.ContainsKey($item.id)) { $manualNote[$item.id] } else { if ($status -eq "NOT RUN") { "needs a real Windows laptop" } else { "" } }
    $manualChecks += [pscustomobject]@{ id = $item.id; label = $item.label; status = $status; ok = ($status -eq "PASS"); note = $note }
}

$allItems = @($checks.ToArray()) + @($manualChecks)
$summary = [pscustomobject]@{
    PASS = @($allItems | Where-Object { $_.status -eq "PASS" }).Count
    FAIL = @($allItems | Where-Object { $_.status -eq "FAIL" }).Count
    BLOCKED = @($allItems | Where-Object { $_.status -eq "BLOCKED" }).Count
    "NOT RUN" = @($allItems | Where-Object { $_.status -eq "NOT RUN" }).Count
}
$overallStatus = "PASS"
if ($summary.FAIL -gt 0) { $overallStatus = "FAIL" }
elseif ($summary.BLOCKED -gt 0) { $overallStatus = "BLOCKED" }
elseif ($summary."NOT RUN" -gt 0) { $overallStatus = "NOT RUN" }
$passed = ($summary.FAIL -eq 0)

$report = [pscustomobject]@{
    generatedAt = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    machine = $env:COMPUTERNAME
    overallStatus = $overallStatus
    summary = $summary
    os = [pscustomobject]@{
        release = $release
        productName = $productName
        displayVersion = $displayVersion
        build = $osBuild
        supported = ($osBuild -ge 17763)
    }
    environment = [pscustomobject]@{
        kind = $environmentKind
        physicalValidation = [bool]$physicalValidation
        edidAvailable = [bool]$edidAvailable
        displayCount = $monitorList.Count
        physicalMonitorCount = $physicalMonitorCount
        virtualMonitorCount = $virtualMonitorCount
        videoControllers = $videoControllers
        virtualControllers = $virtualControllers
    }
    expectations = [pscustomobject]@{
        scaling = $Scaling
        monitors = $Monitors
        mixedDpi = [bool]$MixedDpi
        skipApp = [bool]$SkipApp
        requirePhysical = [bool]$RequirePhysical
    }
    hostDpiAwareness = $hostAwareness
    dpiAwareness = $observedAwareness
    monitors = $monitorList
    virtualDesktop = $vd
    capture = $capture
    captureError = $captureError
    app = $app
    checks = $checks.ToArray()
    manualChecks = $manualChecks
    passed = [bool]$passed
}

function ConvertTo-MarkdownCell([string]$text) {
    if ($null -eq $text) { return "" }
    return ($text -replace "\r?\n", " " -replace "\|", "\|")
}
function Format-MarkdownReport($r) {
    $lines = New-Object System.Collections.Generic.List[string]
    $lines.Add("# Windfall Windows smoke test report")
    $lines.Add("")
    $lines.Add("- Generated: $($r.generatedAt)")
    $lines.Add("- Machine: $($r.machine)")
    $lines.Add("- OS: $($r.os.release) build $($r.os.build) $($r.os.displayVersion)")
    $lines.Add("- Result: **$($r.overallStatus)** (PASS $($r.summary.PASS), FAIL $($r.summary.FAIL), BLOCKED $($r.summary.BLOCKED), NOT RUN $($r.summary.'NOT RUN'))")
    $lines.Add("- Environment: $($r.environment.kind); displays $($r.environment.displayCount), physical $($r.environment.physicalMonitorCount), virtual/remote $($r.environment.virtualMonitorCount); physical validation: $($r.environment.physicalValidation)")
    $lines.Add("- Expectations: scaling $($r.expectations.scaling), monitors $($r.expectations.monitors), mixed DPI $($r.expectations.mixedDpi), skip app $($r.expectations.skipApp), require physical $($r.expectations.requirePhysical)")
    $lines.Add("")
    $lines.Add("## Displays")
    $lines.Add("")
    $lines.Add("| Display | Bounds | Work area | Scaling | DPI | Primary |")
    $lines.Add("| --- | --- | --- | --- | --- | --- |")
    foreach ($m in $r.monitors) {
        $lines.Add(("| {0} | {1}x{2} at ({3}, {4}) | {5}x{6} at ({7}, {8}) | {9}% | {10} | {11} |" -f $m.name, $m.bounds.width, $m.bounds.height, $m.bounds.x, $m.bounds.y, $m.workArea.width, $m.workArea.height, $m.workArea.x, $m.workArea.y, $m.scalePercent, $m.dpi, $m.primary))
    }
    $lines.Add("")
    $lines.Add("## Automated checks")
    $lines.Add("")
    $lines.Add("| Status | Check | Detail |")
    $lines.Add("| --- | --- | --- |")
    foreach ($c in $r.checks) {
        $lines.Add(("| {0} | {1} ({2}) | {3} |" -f $c.status, (ConvertTo-MarkdownCell $c.label), $c.id, (ConvertTo-MarkdownCell $c.detail)))
    }
    $lines.Add("")
    $lines.Add("## Manual checklist")
    $lines.Add("")
    $lines.Add("| Status | Item | Note |")
    $lines.Add("| --- | --- | --- |")
    foreach ($m in $r.manualChecks) {
        $lines.Add(("| {0} | {1} {2} | {3} |" -f $m.status, $m.id, (ConvertTo-MarkdownCell $m.label), (ConvertTo-MarkdownCell $m.note)))
    }
    $lines.Add("")
    $lines.Add("Statuses: PASS, FAIL, BLOCKED, NOT RUN. A virtual or remote display environment is reported as BLOCKED and is never treated as physical multi-monitor validation.")
    return ($lines -join "`r`n")
}

try {
    $reportDir = Split-Path -Parent $ReportPath
    if ($reportDir -and -not (Test-Path -LiteralPath $reportDir)) {
        New-Item -ItemType Directory -Path $reportDir -Force | Out-Null
    }
    $report | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath $ReportPath -Encoding UTF8
    $markdown = Format-MarkdownReport $report
    [IO.File]::WriteAllText($MarkdownPath, $markdown + "`r`n", (New-Object System.Text.UTF8Encoding($false)))
} catch {
    $passed = $false
    Write-Host ("Could not write report: {0}" -f $_.Exception.Message)
}

foreach ($c in $checks) {
    Write-Host ("[{0}] {1}: {2}" -f $c.status, $c.id, $c.detail)
}
foreach ($m in $manualChecks) {
    Write-Host ("[{0}] {1}: {2}" -f $m.status, $m.id, $m.label)
}
Write-Host ("Summary: PASS {0}, FAIL {1}, BLOCKED {2}, NOT RUN {3} - overall {4}" -f $summary.PASS, $summary.FAIL, $summary.BLOCKED, $summary."NOT RUN", $overallStatus)
Write-Host ("Report: {0}" -f $ReportPath)
Write-Host ("Report: {0}" -f $MarkdownPath)

if ($passed) {
    Write-Host "Display smoke test has no failures."
    exit 0
}
Write-Host "Display smoke test failed."
exit 1

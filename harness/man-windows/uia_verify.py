# uia_verify.py — verify the UI Automation tree populates at the WSP2 pin.
# The manifest now enables rune's "accessibility" feature on Windows, so a
# native UIA client should see descendants. Run against a live studio pid.
import json, subprocess, sys, os

PS = r'''
param([int]$ProcessId)
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class WinEnum2 {
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc cb, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll")] public static extern int GetWindowTextLengthW(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern int GetWindowTextW(IntPtr hWnd, StringBuilder sb, int max);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
}
"@
$hwnds = @()
$cb = [WinEnum2+EnumWindowsProc]{
    param($hWnd, $lParam)
    $pidOut = 0
    [void][WinEnum2]::GetWindowThreadProcessId($hWnd, [ref]$pidOut)
    if ($pidOut -eq $ProcessId -and [WinEnum2]::IsWindowVisible($hWnd) -and [WinEnum2]::GetWindowTextLengthW($hWnd) -gt 0) {
        $script:hwnds += $hWnd
    }
    return $true
}
[void][WinEnum2]::EnumWindows($cb, [IntPtr]::Zero)
foreach ($h in $hwnds) {
    $el = [System.Windows.Automation.AutomationElement]::FromHandle($h)
    $walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker
    $count = 0
    $sample = @()
    $queue = New-Object System.Collections.Queue
    $queue.Enqueue($el)
    while ($queue.Count -gt 0 -and $count -lt 500) {
        $node = $queue.Dequeue()
        $child = $walker.GetFirstChild($node)
        while ($child -and $count -lt 500) {
            $count++
            if ($sample.Count -lt 12) {
                $nm = $child.Current.Name
                $ct = $child.Current.ControlType.ProgrammaticName
                $sample += ($ct + ':' + $nm)
            }
            $queue.Enqueue($child)
            $child = $walker.GetNextSibling($child)
        }
    }
    $t = $el.Current.Name
    echo ("HWND=" + $h.ToString('x') + " title='" + $t + "' uia_descendants=" + $count)
    foreach ($s in $sample) { echo ("  sample " + $s) }
}
'''

def uia_tree_counts(pid):
    script = os.path.join(os.environ.get("TEMP", r"C:\Users\kyle\AppData\Local\Temp"), "uia_verify.ps1")
    with open(script, "w") as f:
        f.write(PS)
    r = subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script,
                        "-ProcessId", str(pid)], capture_output=True, text=True, timeout=120)
    return r.stdout

if __name__ == "__main__":
    print(uia_tree_counts(int(sys.argv[1])))

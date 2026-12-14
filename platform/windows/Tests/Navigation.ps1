$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$exe = Resolve-Path 'platform/windows/x64/Release/WaypointWindows/Waypoint.exe'
$log = Join-Path $env:RUNNER_TEMP 'waypoint-startup.log'
$app = Start-Process -FilePath $exe.Path -WorkingDirectory (Split-Path $exe.Path) -PassThru -RedirectStandardError $log
try {
    function Use-WaypointElement([string]$id, [string]$name = '') {
        $matchId = [System.Windows.Automation.PropertyCondition]::new(
            [System.Windows.Automation.AutomationElement]::AutomationIdProperty, $id)
        for ($i = 0; $i -lt 100; $i++) {
            $app.Refresh()
            if ($app.HasExited) { Get-Content $log | Write-Host; throw "Waypoint exited with code $($app.ExitCode)" }
            if ($app.MainWindowHandle -ne [IntPtr]::Zero) {
                try {
                    $root = [System.Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
                    $node = $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $matchId)
                    if ($node -and $node.Current.IsEnabled) {
                        if ($name) {
                            if ($node.Current.Name -eq $name) { return }
                        } else {
                            $pattern = $node.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern)
                            if (!$pattern.Current.IsSelected) { $pattern.Select() }
                            return
                        }
                    }
                } catch [System.Windows.Automation.ElementNotAvailableException] {
                    # A layout transition replaced the peer. Get a fresh one on the next poll.
                } catch [System.Windows.Automation.ElementNotEnabledException] {
                    # A page refresh temporarily disabled the item.
                }
            }
            Start-Sleep -Milliseconds 150
        }
        throw "Could not find $id with expected title '$name'"
    }
    [xml]$strings = Get-Content 'platform/windows/Strings/en-US/Resources.resw' -Raw
    foreach ($page in 'Profiles','Mods','Configuration','Activity','Settings','Library') {
        Use-WaypointElement "Nav$page"
        $title = $strings.SelectSingleNode("//data[@name='${page}Heading']/value").InnerText
        Use-WaypointElement 'CurrentPageTitle' $title
        Write-Host "Verified $page"
    }
} finally {
    if (!$app.HasExited) {
        $null = $app.CloseMainWindow()
        if (!$app.WaitForExit(5000)) { $app.Kill() }
    }
}

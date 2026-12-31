$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\..\distribution\uninstall.ps1"

function Assert($Condition, $Message) {
    if (-not $Condition) { throw $Message }
}

Assert ($apolloUninstallKey -eq 'Software\Microsoft\Windows\CurrentVersion\Uninstall\Apollo') 'Expected an Apollo-only uninstall key'
$id = [guid]::NewGuid().ToString('N')
$tmp = Join-Path ([IO.Path]::GetTempPath()) "ci-apollo uninstall-$id"
$registry = "Software\ApolloTest-$id"
$envKey = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey("$registry\Environment")
try {
    $destination = Join-Path $tmp 'Programs\apollo-app'
    $menu = Join-Path $tmp 'Apollo.lnk'
    $shell = New-Object -ComObject WScript.Shell
    $kept = '%USERPROFILE%\bin;;C:\other;'
    foreach ($kind in 'ExpandString', 'String') {
        $envKey.SetValue('Path', "$kept;$destination\;C:\other\apollo-app;$destination", $kind)
        foreach ($suffix in '', '.old', '.old-backup', '.new', '.install-stage', '-other') {
            New-Item -ItemType Directory -Path "$destination$suffix" -Force | Out-Null
        }
        foreach ($file in 'apollo-app.exe', 'apollo-app.svg', 'uninstall-apollo.ps1') {
            New-Item -ItemType File -Path "$destination\$file" -Force | Out-Null
        }
        $link = $shell.CreateShortcut($menu)
        $link.TargetPath = if ($kind -eq 'String') { "$tmp\other.exe" } else { "$destination\apollo-app.exe" }
        $link.Save()
        New-Item -ItemType File -Path "$destination.new.json" -Force | Out-Null
        New-Item -ItemType File -Path "$destination.download" -Force | Out-Null
        Register-ApolloUninstall $destination '1.2.3' "$registry\Uninstall"
        $entry = Get-ItemProperty "HKCU:\$registry\Uninstall"
        Assert ($entry.DisplayName -eq 'Apollo') 'Display name missing'
        Assert ($entry.DisplayVersion -eq '1.2.3') 'Display version missing'
        Assert ($entry.InstallLocation -eq $destination) 'Install location missing'
        Assert ($entry.DisplayIcon.Contains("$destination\apollo-app.exe")) 'Display icon missing'
        Assert ($entry.UninstallString.EndsWith('"' + "$destination\uninstall-apollo.ps1" + '"')) 'Bad uninstall command'
        Assert ($entry.QuietUninstallString -eq ($entry.UninstallString + ' -Quiet')) 'Quiet command missing'
        Assert ($entry.NoModify -eq 1 -and $entry.NoRepair -eq 1) 'Uninstall flags missing'

        [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey("$registry\Notifications").SetValue('DisplayName', 'Apollo')
        if ($kind -eq 'ExpandString') {
            # A sharing violation must leave Installed Apps usable for another attempt.
            $lock = [IO.File]::OpenRead($menu)
            $failed = $false
            try { Remove-ApolloApp $destination $menu "$registry\Uninstall" "$registry\Environment" "$registry\Notifications" }
            catch { $failed = $true }
            finally { $lock.Dispose() }
            Assert ($failed -and (Test-Path "$destination\uninstall-apollo.ps1") -and (Test-Path "HKCU:\$registry\Uninstall")) 'Cannot retry after a locked shortcut'
        }
        Remove-ApolloApp $destination $menu "$registry\Uninstall" "$registry\Environment" "$registry\Notifications"
        $raw = $envKey.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        Assert ($raw -ceq "$kept;C:\other\apollo-app") "Unrelated PATH entries changed: $raw"
        Assert ($envKey.GetValueKind('Path') -eq $kind) 'PATH registry type changed'
        Assert (-not (Test-Path "HKCU:\$registry\Uninstall")) 'Installed Apps entry remains'
        Assert (-not (Test-Path "HKCU:\$registry\Notifications")) 'The entry for notifications remains'
        Assert ((Test-Path $menu) -eq ($kind -eq 'String')) 'Wrong shortcut removed'
        Assert (-not (Test-Path $destination)) 'Apollo install remains'
        foreach ($suffix in '.old', '.old-backup', '.new', '.install-stage', '-other', '.new.json', '.download') {
            Assert (Test-Path "$destination$suffix") "Removed a neighbor: $suffix"
        }
    }

    Register-ApolloUninstall "$tmp\other" '1.2.3' "$registry\Uninstall"
    $refused = $false
    try { Remove-ApolloApp $destination $null "$registry\Uninstall" "$registry\Environment" "$registry\Notifications" } catch { $refused = $true }
    Assert ($refused -and (Test-Path "HKCU:\$registry\Uninstall")) 'Removed another registration'
    Remove-Item -LiteralPath "HKCU:\$registry\Uninstall"

    # A stale registration must not claim a replacement Apollo installation or its PATH.
    $envKey.SetValue('Path', "$kept;$destination", 'ExpandString')
    Register-ApolloUninstall $destination '1.2.3' "$registry\Uninstall"
    New-Item -ItemType Directory -Path $destination | Out-Null
    foreach ($file in 'other-app.exe', 'uninstall.ps1', 'personal.txt') {
        New-Item -ItemType File -Path "$destination\$file" | Out-Null
    }
    Remove-ApolloApp $destination $null "$registry\Uninstall" "$registry\Environment" "$registry\Notifications"
    Assert ((Get-ChildItem -LiteralPath $destination).Count -eq 3) 'Removed unrelated files'
    $raw = $envKey.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    Assert ($raw -ceq "$kept;$destination") 'Removed shared PATH entry'

    # A mixed folder keeps its other programs and PATH, but not Apollo.
    Register-ApolloUninstall $destination '1.2.3' "$registry\Uninstall"
    foreach ($file in 'apollo-app.exe', 'apollo-app.svg', 'uninstall-apollo.ps1') {
        New-Item -ItemType File -Path "$destination\$file" | Out-Null
    }
    Remove-ApolloApp $destination $null "$registry\Uninstall" "$registry\Environment" "$registry\Notifications"
    Assert (-not (Test-Path "$destination\apollo-app.exe")) 'Apollo remains in mixed folder'
    foreach ($file in 'other-app.exe', 'uninstall.ps1', 'personal.txt') {
        Assert (Test-Path "$destination\$file") "Removed $file from mixed folder"
    }
    $raw = $envKey.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    Assert ($raw -ceq "$kept;$destination") 'Removed mixed folder from PATH'

    Remove-Item -LiteralPath (Split-Path $destination) -Recurse -Force
    Register-ApolloUninstall $destination '1.2.3' "$registry\Uninstall"
    Remove-ApolloApp $destination $null "$registry\Uninstall" "$registry\Environment" "$registry\Notifications"
    Assert (-not (Test-Path "HKCU:\$registry\Uninstall")) 'Orphaned Installed Apps entry remains'
    $raw = $envKey.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    Assert ($raw -ceq $kept) 'Orphaned PATH entry remains'
    Write-Host 'Apollo registration, uninstall ownership, shortcut and raw PATH checks passed.'
} finally {
    $envKey.Close()
    [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree($registry, $false)
    if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force }
}

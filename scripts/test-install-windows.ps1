$ErrorActionPreference = "Stop"
. "$PSScriptRoot\install-windows.ps1"

function Assert($Condition, $Message) {
    if (-not $Condition) { throw $Message }
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) "ci-apollo-install-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    $binary = Join-Path $tmp "build.exe"
    $icon = Join-Path $tmp "icon.svg"
    $destination = Join-Path $tmp "Programs\apollo-app"
    Set-Content -LiteralPath $binary -Value "first build"
    Set-Content -LiteralPath $icon -Value "icon"
    Install-ApolloAppFiles $binary $icon $destination
    Assert (Test-Path "$destination\uninstall-apollo.ps1") "First install lost the Apollo uninstaller"
    Assert ((Get-Content "$destination\apollo-app.exe") -eq "first build") "First install lost the binary"
    Assert ((Get-Content "$destination\apollo-app.svg") -eq "icon") "First install lost the icon"

    Set-Content -LiteralPath "$destination\personal.txt" -Value "keep"
    $refused = $false
    try { Install-ApolloAppFiles $binary $icon $destination } catch { $refused = $true }
    Assert ($refused -and (Test-Path "$destination\personal.txt")) "Replacement removed unrelated files"
    Remove-Item -LiteralPath "$destination\personal.txt"
    Set-Content -LiteralPath $binary -Value "new build"
    Install-ApolloAppFiles $binary $icon $destination
    Assert ((Get-Content "$destination\apollo-app.exe") -eq "new build") "Replacement kept the old binary"
    Assert ((Get-ChildItem (Split-Path $destination)).Count -eq 1) "Replacement left temporary files"

    $menu = Join-Path $tmp 'Apollo.lnk'
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($menu)
    $link.TargetPath = "$tmp\other.exe"
    $link.Save()
    $refused = $false
    try { Install-ApolloShortcut $destination $menu } catch { $refused = $true }
    Assert ($refused -and $shell.CreateShortcut($menu).TargetPath -eq "$tmp\other.exe") "Replaced another shortcut"
    $link.TargetPath = "$destination\apollo-app.exe"
    $link.Save()
    Install-ApolloShortcut $destination $menu
    Assert ($shell.CreateShortcut($menu).TargetPath -eq "$destination\apollo-app.exe") "Did not keep the shortcut"

    # An Apollo in the folder it had up to v0.2.5 moves whole, or not at all.
    $old = Join-Path $tmp $apolloOldFolder
    $keys = "Software\apollo-install-test-$([guid]::NewGuid().ToString('N'))"
    $user = [Microsoft.Win32.Registry]::CurrentUser
    function Reset-Old {
        Remove-Item -LiteralPath $old, $destination -Recurse -Force -ErrorAction SilentlyContinue
        New-Item -ItemType Directory -Path $old -Force | Out-Null
        foreach ($name in 'apollo-app.exe', 'apollo-app.svg', 'uninstall-apollo.ps1') { Set-Content -LiteralPath "$old\$name" -Value "old" }
        $user.DeleteSubKeyTree($keys, $false)
        $key = $user.CreateSubKey("$keys\Environment")
        $key.SetValue('Path', "%USERPROFILE%\bin;$old\;C:\other", [Microsoft.Win32.RegistryValueKind]::ExpandString)
        $key.Close()
        Register-ApolloUninstall $old '0.2.5' "$keys\Apollo"
        Remove-Item -LiteralPath $menu -Force -ErrorAction SilentlyContinue
        $link = $shell.CreateShortcut($menu); $link.TargetPath = "$old\apollo-app.exe"; $link.Save()
        Install-ApolloAppFiles $binary $icon $destination
    }
    function Get-Path { $k = $user.OpenSubKey("$keys\Environment"); try { $k.GetValue('Path', $null, 'DoNotExpandEnvironmentNames') } finally { $k.Close() } }
    function Get-Entry($Name) { $k = $user.OpenSubKey("$keys\Apollo"); try { $k.GetValue($Name) } finally { $k.Close() } }
    function Assert-Before($What) {
        Assert ((Get-Path) -eq "%USERPROFILE%\bin;$old\;C:\other") "$What changed PATH"
        Assert ($shell.CreateShortcut($menu).TargetPath -eq "$old\apollo-app.exe") "$What changed the shortcut"
        Assert ((Get-Entry 'InstallLocation') -eq $old -and (Get-Entry 'DisplayVersion') -eq '0.2.5') "$What changed Installed apps"
        Assert ((Get-Content "$old\apollo-app.exe") -eq "old") "$What touched the old folder"
    }
    try {
        Reset-Old
        Assert (Move-ApolloInstall $old $destination '1.0.0' $menu "$keys\Apollo" "$keys\Environment") "The old install did not move"
        Assert ((Get-Path) -eq "%USERPROFILE%\bin;$destination;C:\other") "PATH did not move: $(Get-Path)"
        Assert ($shell.CreateShortcut($menu).TargetPath -eq "$destination\apollo-app.exe") "The shortcut did not move"
        Assert ((Get-Entry 'InstallLocation') -eq $destination -and (Get-Entry 'DisplayVersion') -eq '1.0.0') "Installed apps did not move"
        Assert (-not (Test-Path -LiteralPath $old)) "The old folder is still there"

        # The last step that can fail: all before it is undone.
        Reset-Old
        function Rename-Item { throw "injected" }
        $failed = $false
        try { Move-ApolloInstall $old $destination '1.0.0' $menu "$keys\Apollo" "$keys\Environment" } catch { $failed = $true }
        Remove-Item Function:Rename-Item
        Assert $failed "A failed move reported success"
        Assert-Before "A failed move"
        Assert (-not (Test-Path -LiteralPath $destination)) "A failed move left the new folder"

        # Somebody else's folder of that name.
        Reset-Old
        Set-Content -LiteralPath "$old\theirs.txt" -Value "keep"
        Assert (-not (Move-ApolloInstall $old $destination '1.0.0' $menu "$keys\Apollo" "$keys\Environment")) "Moved a folder that isn't ours"
        Assert-Before "Another app's folder"
    } finally {
        $user.DeleteSubKeyTree($keys, $false)
    }
    Remove-Item -LiteralPath $old, $destination, $menu -Recurse -Force -ErrorAction SilentlyContinue
    Set-Content -LiteralPath $binary -Value "new build"
    Install-ApolloAppFiles $binary $icon $destination

    # Fail the promotion, then the rollback too, using real moves otherwise.
    function Rename-Item {
        param($LiteralPath, $NewName)
        $script:moves++
        if ($script:failMoves -contains $script:moves) { throw "injected move failure $script:moves" }
        Microsoft.PowerShell.Management\Rename-Item -LiteralPath $LiteralPath -NewName $NewName
    }
    foreach ($failures in @(@(2), @(2, 3))) {
        $script:moves = 0
        $script:failMoves = $failures
        $errorText = $null
        try { Install-ApolloAppFiles $binary $icon $destination }
        catch { $errorText = $_.ToString() }
        Assert ($null -ne $errorText) "Failed installation reported success"
        if ($failures.Count -eq 1) {
            Assert ((Get-Content "$destination\apollo-app.exe") -eq "new build") "Rollback lost the previous build"
        } else {
            $backup = Get-ChildItem (Split-Path $destination) -Directory -Filter "apollo-app.old-*"
            Assert ($backup.Count -eq 1) "Failed rollback lost the backup"
            Assert ($errorText.Contains($backup.FullName)) "Failed rollback did not report the backup path"
            Assert ((Get-Content "$($backup.FullName)\apollo-app.exe") -eq "new build") "Failed rollback damaged the backup"
        }
        Assert (-not (Get-ChildItem (Split-Path $destination) -Directory -Filter "apollo-app.install-*")) "Failed install left staging files"
    }
    Write-Host "Installer file replacement and rollback checks passed."
} finally {
    Remove-Item Function:Rename-Item -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $tmp -Recurse -Force
}

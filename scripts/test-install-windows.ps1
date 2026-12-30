$ErrorActionPreference = "Stop"
. "$PSScriptRoot\..\distribution\uninstall.ps1"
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
    $keys = "Software\apollo-install-test-$([guid]::NewGuid().ToString('N'))"
    $user = [Microsoft.Win32.Registry]::CurrentUser
    # Each case has folders and keys of its own.
    function New-Case($Name, $NewBuild) {
        $script:programs = Join-Path $tmp "$Name\Programs"
        $script:old = Join-Path $tmp "$Name\$apolloOldFolder"
        $script:new = Join-Path $programs 'apollo-app'
        $script:menu = Join-Path $tmp "$Name\Apollo.lnk"
        $script:case = "$keys\$Name"
        $script:newBuild = $NewBuild
        New-Item -ItemType Directory -Path $old -Force | Out-Null
        foreach ($file in $apolloFiles) { Set-Content -LiteralPath "$old\$file" -Value "old" }
        Set-Path "%USERPROFILE%\bin;$old\;C:\other"
        Register-ApolloUninstall $old '0.2.5' "$case\Apollo"
        Set-Shortcut "$old\apollo-app.exe"
        if ($NewBuild) {
            Set-Content -LiteralPath "$tmp\before.exe" -Value $NewBuild
            Install-ApolloAppFiles "$tmp\before.exe" $icon $new
        }
    }
    function Set-Path($Value) { $k = $user.CreateSubKey("$case\Environment"); try { $k.SetValue('Path', $Value, [Microsoft.Win32.RegistryValueKind]::ExpandString) } finally { $k.Close() } }
    function Get-Path { $k = $user.OpenSubKey("$case\Environment"); try { $k.GetValue('Path', $null, 'DoNotExpandEnvironmentNames') } finally { $k.Close() } }
    function Get-Entry($Name) { $k = $user.OpenSubKey("$case\Apollo"); try { $k.GetValue($Name) } finally { $k.Close() } }
    function Set-Shortcut($Target) { $l = $shell.CreateShortcut($menu); $l.TargetPath = $Target; $l.Save() }
    function Install-Case { Install-Apollo $binary $icon $old $new '1.0.0' $menu "$case\Apollo" "$case\Environment" }
    function Get-Programs { (Get-ChildItem -LiteralPath $programs | Sort-Object Name | ForEach-Object { $_.Name }) -join ' ' }
    function Assert-Before($What, $Target = "$old\apollo-app.exe", $Location = $old) {
        Assert ((Get-Path) -eq "%USERPROFILE%\bin;$old\;C:\other") "$What changed PATH: $(Get-Path)"
        Assert ($shell.CreateShortcut($menu).TargetPath -eq $Target) "$What changed the shortcut"
        Assert ((Get-Entry 'InstallLocation') -eq $Location -and (Get-Entry 'DisplayVersion') -eq '0.2.5') "$What changed Installed apps"
        foreach ($file in $apolloFiles) { Assert ((Get-Content "$old\$file") -eq "old") "$What touched the old folder" }
        $there = @($(if ($newBuild) { 'apollo-app' }); Split-Path $old -Leaf) | Where-Object { $_ }
        Assert ((Get-Programs) -eq ($there -join ' ')) "$What left $(Get-Programs)"
        if ($newBuild) { Assert ((Get-Content "$new\apollo-app.exe") -eq $newBuild) "$What lost the build that was in the new folder" }
    }
    function Assert-Installed($What) {
        Assert ($shell.CreateShortcut($menu).TargetPath -eq "$new\apollo-app.exe") "${What}: the shortcut does not lead to the new folder"
        Assert ((Get-Entry 'InstallLocation') -eq $new -and (Get-Entry 'DisplayVersion') -eq '1.0.0') "${What}: Installed apps does not have the new folder"
        Assert ((Get-Content "$new\apollo-app.exe") -eq "new build") "${What}: not the new build"
    }
    # By names that Install-Apollo has no variable of: a function sees its caller's.
    $realRegister = ${function:Register-ApolloUninstall}
    $realShortcut = ${function:Install-ApolloShortcut}
    try {
        foreach ($newBuild in $null, 'an earlier build') {
            $name = if ($newBuild) { 'both' } else { 'move' }
            New-Case $name $newBuild
            $script:registered = 0
            function Register-ApolloUninstall { $script:registered++; & $realRegister @args }
            $moved = Install-Case
            ${function:Register-ApolloUninstall} = $realRegister
            Assert ($moved -eq $true) "The old install did not move"
            Assert ($script:registered -eq 1) "Registered $script:registered times"
            Assert-Installed "A move"
            Assert ((Get-Path) -eq "%USERPROFILE%\bin;$new;C:\other") "PATH did not move: $(Get-Path)"
            Assert ((Get-Programs) -eq 'apollo-app') "A move left $(Get-Programs)"

            # Each step that can fail, with all before it done.
            New-Case "$name-shortcut" $newBuild
            function Install-ApolloShortcut { & $realShortcut @args; throw "injected" }
            $failed = $null
            try { Install-Case } catch { $failed = "$_" }
            ${function:Install-ApolloShortcut} = $realShortcut
            Assert ($failed -eq 'injected') "A failed shortcut: $failed"
            Assert-Before "A failed shortcut"

            New-Case "$name-register" $newBuild
            function Register-ApolloUninstall { & $realRegister @args; throw "injected" }
            $failed = $null
            try { Install-Case } catch { $failed = "$_" }
            ${function:Register-ApolloUninstall} = $realRegister
            Assert ($failed -eq 'injected') "A failed registration: $failed"
            Assert-Before "A failed registration"

            New-Case "$name-aside" $newBuild
            function Rename-Item {
                param($LiteralPath, $NewName)
                if ($LiteralPath -eq $old) { throw "injected" }
                Microsoft.PowerShell.Management\Rename-Item -LiteralPath $LiteralPath -NewName $NewName
            }
            $failed = $null
            try { Install-Case } catch { $failed = "$_" }
            Remove-Item Function:Rename-Item
            Assert ($failed -eq 'injected') "A failed last step: $failed"
            Assert-Before "A failed last step"

            # What isn't ours is found before anything changes.
            New-Case "$name-other-shortcut" $newBuild
            Set-Shortcut "$tmp\other.exe"
            $failed = $null
            try { Install-Case } catch { $failed = "$_" }
            Assert ($failed -like 'Another application owns *') "Another program's shortcut: $failed"
            Assert-Before "Another program's shortcut" "$tmp\other.exe"

            New-Case "$name-other-entry" $newBuild
            $k = $user.OpenSubKey("$case\Apollo", $true); $k.SetValue('InstallLocation', "$tmp\other"); $k.Close()
            $failed = $null
            try { Install-Case } catch { $failed = "$_" }
            Assert ($failed -like 'Another installation owns *') "Another installation's entry: $failed"
            Assert-Before "Another installation's entry" "$old\apollo-app.exe" "$tmp\other"
        }

        # Somebody else's folder of that name, and no Apollo yet.
        New-Case 'theirs'
        Set-Content -LiteralPath "$old\theirs.txt" -Value "keep"
        Remove-Item -LiteralPath $menu
        $user.DeleteSubKey("$case\Apollo")
        Assert ((Install-Case) -eq $false) "Moved a folder that isn't ours"
        Assert-Installed "Beside another app"
        Assert ((Get-Path) -eq "%USERPROFILE%\bin;$old\;C:\other;$new") "Another app's folder: PATH is $(Get-Path)"
        Assert ((Get-ChildItem -LiteralPath $old).Count -eq 4 -and (Get-Content "$old\apollo-app.exe") -eq "old") "Touched another app's folder"

        # The first one: a failure leaves nothing.
        New-Case 'first'
        foreach ($file in $apolloFiles) { Remove-Item -LiteralPath "$old\$file" }
        Remove-Item -LiteralPath $menu
        $user.DeleteSubKey("$case\Apollo")
        $k = $user.OpenSubKey("$case\Environment", $true); $k.DeleteValue('Path'); $k.Close()
        function Register-ApolloUninstall { & $realRegister @args; throw "injected" }
        $failed = $null
        try { Install-Case } catch { $failed = "$_" }
        ${function:Register-ApolloUninstall} = $realRegister
        Assert ($failed -eq 'injected') "A failed first install: $failed"
        Assert ($null -eq (Get-Path) -and -not (Test-Path -LiteralPath $menu) -and -not (Test-Path -LiteralPath $new) -and -not (Test-Path "HKCU:\$case\Apollo")) "A failed first install left something"
        Assert ((Install-Case) -eq $false) "Moved an empty folder"
        Assert-Installed "A first install"
        Assert ((Get-Path) -eq $new) "A first install: PATH is $(Get-Path)"
    } finally {
        $user.DeleteSubKeyTree($keys, $false)
    }

    # A file somebody put into the new folder before a step failed stays; ours go.
    $mixed = Join-Path $tmp 'mixed\apollo-app'
    New-Item -ItemType Directory -Path (Split-Path $mixed) | Out-Null
    $failed = $null
    try { Install-ApolloAppFiles $binary $icon $mixed { Set-Content -LiteralPath "$mixed\theirs.txt" -Value "keep"; throw "injected" } } catch { $failed = "$_" }
    Assert ($failed -eq 'injected') "A failed step in a mixed folder: $failed"
    $left = @(Get-ChildItem -LiteralPath (Split-Path $mixed) -Recurse -Force | Where-Object { -not $_.PSIsContainer } | ForEach-Object { $_.FullName })
    Assert ($left.Count -eq 1 -and (Get-Content -LiteralPath $left[0]) -eq 'keep') "A failed step left $left"
    Assert (-not (Test-Path -LiteralPath $mixed)) "A failed step left the new folder"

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

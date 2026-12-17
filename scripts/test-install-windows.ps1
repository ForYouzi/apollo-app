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
    $destination = Join-Path $tmp "Programs\herdr-app"
    # An install from before apollo-app.exe: herdr-app.exe and its icon.
    New-Item -ItemType Directory -Path $destination -Force | Out-Null
    Set-Content -LiteralPath "$destination\herdr-app.exe" -Value "legacy build"
    Set-Content -LiteralPath "$destination\herdr-app.svg" -Value "Herdr icon"
    Set-Content -LiteralPath $binary -Value "first build"
    Set-Content -LiteralPath $icon -Value "icon"
    $refused = $false
    try { Install-HerdrAppFiles $binary $icon $destination } catch { $refused = $true }
    Assert ($refused -and (Get-Content "$destination\herdr-app.exe") -eq "legacy build") "Replaced an unrelated Herdr install"

    # Legacy Apollo used the same filenames, but its own icon.
    Copy-Item -LiteralPath $icon -Destination "$destination\herdr-app.svg" -Force
    Install-HerdrAppFiles $binary $icon $destination
    Assert (Test-Path "$destination\uninstall-apollo.ps1") "First install lost the Apollo uninstaller"
    Assert ((Get-Content "$destination\apollo-app.exe") -eq "first build") "First install lost the binary"
    Assert ((Get-Content "$destination\apollo-app.svg") -eq "icon") "First install lost the icon"
    Assert (-not (Test-Path "$destination\herdr-app.exe")) "Upgrade kept the old herdr-app.exe"
    Assert (-not (Test-Path "$destination\herdr-app.svg")) "Upgrade kept the old icon"

    Set-Content -LiteralPath "$destination\personal.txt" -Value "keep"
    $refused = $false
    try { Install-HerdrAppFiles $binary $icon $destination } catch { $refused = $true }
    Assert ($refused -and (Test-Path "$destination\personal.txt")) "Replacement removed unrelated files"
    Remove-Item -LiteralPath "$destination\personal.txt"
    Set-Content -LiteralPath $binary -Value "new build"
    Install-HerdrAppFiles $binary $icon $destination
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
    $link.TargetPath = "$destination\herdr-app.exe"
    $link.Save()
    Install-ApolloShortcut $destination $menu
    Assert ($shell.CreateShortcut($menu).TargetPath -eq "$destination\apollo-app.exe") "Did not update legacy shortcut"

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
        try { Install-HerdrAppFiles $binary $icon $destination }
        catch { $errorText = $_.ToString() }
        Assert ($null -ne $errorText) "Failed installation reported success"
        if ($failures.Count -eq 1) {
            Assert ((Get-Content "$destination\apollo-app.exe") -eq "new build") "Rollback lost the previous build"
        } else {
            $backup = Get-ChildItem (Split-Path $destination) -Directory -Filter "herdr-app.old-*"
            Assert ($backup.Count -eq 1) "Failed rollback lost the backup"
            Assert ($errorText.Contains($backup.FullName)) "Failed rollback did not report the backup path"
            Assert ((Get-Content "$($backup.FullName)\apollo-app.exe") -eq "new build") "Failed rollback damaged the backup"
        }
        Assert (-not (Get-ChildItem (Split-Path $destination) -Directory -Filter "herdr-app.install-*")) "Failed install left staging files"
    }
    Write-Host "Installer file replacement and rollback checks passed."
} finally {
    Remove-Item Function:Rename-Item -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $tmp -Recurse -Force
}

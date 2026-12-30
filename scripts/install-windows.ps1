# Builds this checkout of Apollo and installs it for the current Windows user.
function Install-ApolloAppFiles($Binary, $Icon, $Destination) {
    $ErrorActionPreference = "Stop"
    $Destination = [IO.Path]::GetFullPath($Destination)
    # Never swap out an unknown or mixed directory.
    if (Test-Path -LiteralPath $Destination) {
        $folder = Get-Item -LiteralPath $Destination -Force
        if (-not $folder.PSIsContainer -or ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Not an Apollo installation directory: $Destination"
        }
        $files = @(Get-ChildItem -LiteralPath $Destination -Force)
        $allowed = 'apollo-app.exe', 'apollo-app.svg', 'uninstall-apollo.ps1'
        if ($files.Count -and ($allowed[0] -notin $files.Name -or $allowed[1] -notin $files.Name -or
            ($files | Where-Object { $_.Name -notin $allowed -or $_.PSIsContainer -or ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) }))) {
            throw "Refusing to replace $Destination because it contains files not owned by Apollo."
        }
    }
    $stage = "$Destination.install-$([guid]::NewGuid().ToString('N'))"
    $backup = "$Destination.old-$([guid]::NewGuid().ToString('N'))"
    $installed = $false
    try {
        New-Item -ItemType Directory -Path $stage -Force | Out-Null
        Copy-Item -LiteralPath $Binary -Destination "$stage\apollo-app.exe"
        Copy-Item -LiteralPath $Icon -Destination "$stage\apollo-app.svg"
        Copy-Item -LiteralPath "$PSScriptRoot\..\distribution\uninstall.ps1" -Destination "$stage\uninstall-apollo.ps1"
        # Renaming the folder leaves an already running app alive.
        if (Test-Path -LiteralPath $Destination) {
            Rename-Item -LiteralPath $Destination -NewName (Split-Path $backup -Leaf)
        }
        try {
            Rename-Item -LiteralPath $stage -NewName (Split-Path $Destination -Leaf)
        } catch {
            $installError = $_
            if (Test-Path -LiteralPath $backup) {
                try {
                    Rename-Item -LiteralPath $backup -NewName (Split-Path $Destination -Leaf)
                } catch {
                    throw "Installation failed: $installError. Could not restore the previous build at ${backup}: $_"
                }
            }
            throw $installError
        }
        $installed = $true
    } finally {
        if (Test-Path -LiteralPath $stage) {
            Remove-Item -LiteralPath $stage -Recurse -Force
        }
        if ($installed -and (Test-Path -LiteralPath $backup)) {
            try {
                foreach ($file in $files) { [IO.File]::Delete((Join-Path $backup $file.Name)) }
                [IO.Directory]::Delete($backup)
            }
            catch { Write-Warning "Previous build remains at $backup. Remove it after quitting Apollo." }
        }
    }
}

# Up to v0.2.5 Apollo was installed in the folder of the app it was forked from.
$apolloOldFolder = 'Programs\herdr-app'

# Whether a folder holds an Apollo of ours and nothing else: another app has that name too.
function Test-ApolloFolder($Folder) {
    if (-not (Test-Path -LiteralPath $Folder -PathType Container)) { return $false }
    if ((Get-Item -LiteralPath $Folder -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { return $false }
    $ours = 'apollo-app.exe', 'apollo-app.svg', 'uninstall-apollo.ps1'
    $files = @(Get-ChildItem -LiteralPath $Folder -Force)
    return -not ($ours | Where-Object { $_ -notin $files.Name }) -and
        -not ($files | Where-Object { $_.Name -notin $ours -or $_.PSIsContainer -or ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) })
}

# Moves PATH, the shortcut and the entry in Installed apps from the old folder to the new one, and
# only then removes the old folder. If a step fails, all is as before, and the new folder goes.
function Move-ApolloInstall($Old, $New, $Version, $Menu, $RegistryPath, $EnvironmentPath) {
    if (-not (Test-ApolloFolder $Old)) { return $false }
    $user = [Microsoft.Win32.Registry]::CurrentUser
    $literal = [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames
    $environment = $user.CreateSubKey($EnvironmentPath)
    $path = $environment.GetValue('Path', $null, $literal)
    $kind = if ($null -ne $path) { $environment.GetValueKind('Path') }
    $shortcut = if ($Menu -and (Test-Path -LiteralPath $Menu -PathType Leaf)) { [IO.File]::ReadAllBytes($Menu) }
    $entry = @{}
    $key = $user.OpenSubKey($RegistryPath, $true)
    if ($key) { foreach ($name in $key.GetValueNames()) { $entry[$name] = @($key.GetValue($name, $null, $literal), $key.GetValueKind($name)) } }
    try {
        if ($null -ne $path) {
            $moved = ($path -split ';' | ForEach-Object { if ($_.Trim().TrimEnd('\') -ieq $Old.TrimEnd('\')) { $New } else { $_ } }) -join ';'
            if ($moved -cne $path) { $environment.SetValue('Path', $moved, $kind) }
        }
        if ($shortcut) {
            $link = (New-Object -ComObject WScript.Shell).CreateShortcut($Menu)
            if ($link.TargetPath -eq (Join-Path $Old 'apollo-app.exe')) {
                $link.TargetPath = Join-Path $New 'apollo-app.exe'
                $link.Save()
            }
        }
        # Another folder's entry isn't ours to take over: Register-ApolloUninstall refuses it then.
        if ($key -and $key.GetValue('DisplayName') -eq 'Apollo' -and $key.GetValue('InstallLocation') -eq $Old) { $key.SetValue('InstallLocation', $New) }
        Register-ApolloUninstall $New $Version $RegistryPath
        # A folder can be renamed while its app runs, and not deleted.
        $aside = "$Old.old-$([guid]::NewGuid().ToString('N'))"
        Rename-Item -LiteralPath $Old -NewName (Split-Path $aside -Leaf)
    } catch {
        if ($null -ne $path) { $environment.SetValue('Path', $path, $kind) }
        if ($shortcut) { [IO.File]::WriteAllBytes($Menu, $shortcut) }
        if ($key) {
            foreach ($name in $key.GetValueNames()) { if (-not $entry.ContainsKey($name)) { $key.DeleteValue($name) } }
            foreach ($name in $entry.Keys) { $key.SetValue($name, $entry[$name][0], $entry[$name][1]) }
        } else { $user.DeleteSubKey($RegistryPath, $false) }
        Remove-Item -LiteralPath $New -Recurse -Force
        throw
    } finally {
        $environment.Close()
        if ($key) { $key.Close() }
    }
    try { Remove-Item -LiteralPath $aside -Recurse -Force }
    catch { Write-Warning "The previous build remains at $aside. Remove it after quitting Apollo." }
    return $true
}

function Install-ApolloShortcut($dir, $menu) {
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($menu)
    if ((Test-Path -LiteralPath $menu) -and $link.TargetPath -ne "$dir\apollo-app.exe") {
        throw "Another application owns $menu."
    }
    $link.TargetPath = Join-Path $dir "apollo-app.exe"
    $link.WorkingDirectory = $env:USERPROFILE
    $link.Description = "Terminals and coding agents that keep running"
    $link.Save()
}

# Dot-sourcing exposes only the helpers for isolated installer tests.
if ($MyInvocation.InvocationName -eq '.') { return }
$ErrorActionPreference = "Stop"
if ($env:OS -ne "Windows_NT") { throw "This installer requires Windows." }

. "$PSScriptRoot\..\distribution\uninstall.ps1"
Push-Location "$PSScriptRoot\.."
try {
    cargo build --release --locked --target-dir target
    if ($LASTEXITCODE) { throw "Apollo build failed (exit $LASTEXITCODE)." }
    $version = cargo pkgid --locked -p apollo-app
    if ($LASTEXITCODE) { throw "Could not read Apollo's package version (exit $LASTEXITCODE)." }
    $dir = Join-Path $env:LOCALAPPDATA "Programs\apollo-app"
    Install-ApolloAppFiles "target\release\apollo-app.exe" "assets\icons\apollo.svg" $dir
} finally {
    Pop-Location
}

$version = $version -replace '^.*#(?:.*@)?', ''
$menu = Join-Path ([Environment]::GetFolderPath("Programs")) "Apollo.lnk"
if (Move-ApolloInstall (Join-Path $env:LOCALAPPDATA $apolloOldFolder) $dir $version $menu $apolloUninstallKey 'Environment') {
    Write-Host "Moved Apollo to $dir."
}
Register-ApolloUninstall $dir $version
Install-ApolloShortcut $dir $menu

# Keep literal %VARIABLES% and the existing registry value type in PATH.
$key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Environment", $true)
try {
    $raw = [string]$key.GetValue("Path", "", [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    $listed = $raw -split ";" | Where-Object { $_.Trim().TrimEnd("\") -ieq $dir.TrimEnd("\") }
    if (-not $listed) {
        $kind = if ($key.GetValueNames() -contains "Path") { $key.GetValueKind("Path") } else { [Microsoft.Win32.RegistryValueKind]::ExpandString }
        $key.SetValue("Path", $(if ($raw) { "$($raw.TrimEnd(';'));$dir" } else { $dir }), $kind)
        [Environment]::SetEnvironmentVariable("APOLLO_INSTALLING", "1", "User")
        [Environment]::SetEnvironmentVariable("APOLLO_INSTALLING", $null, "User")
    }
} finally {
    $key.Close()
}
if (($env:Path -split ";") -notcontains $dir) { $env:Path += ";$dir" }
Write-Host "Installed Apollo (apollo-app). Quit and reopen Apollo to use the new build."

# Builds this checkout of Apollo and installs it for the current Windows user.
# $Then runs once the new build is in place; if it fails, the build before it comes back.
function Install-ApolloAppFiles($Binary, $Icon, $Destination, $Then) {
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
            if ($Then) { & $Then }
        } catch {
            $installError = $_
            try {
                if (-not (Test-Path -LiteralPath $stage)) { Rename-Item -LiteralPath $Destination -NewName (Split-Path $stage -Leaf) }
                if (Test-Path -LiteralPath $backup) { Rename-Item -LiteralPath $backup -NewName (Split-Path $Destination -Leaf) }
            } catch {
                throw "Installation failed: $installError. Could not restore the previous build at ${backup}: $_"
            }
            throw $installError
        }
        $installed = $true
    } finally {
        if (Test-Path -LiteralPath $stage) {
            # Only what is ours: it was the app's folder for a moment, and somebody may have put a file there.
            try {
                foreach ($name in $apolloFiles) { [IO.File]::Delete((Join-Path $stage $name)) }
                [IO.Directory]::Delete($stage)
            }
            catch { Write-Warning "Files of this try remain at $stage. Look at them and remove the folder." }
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

$apolloFiles = 'apollo-app.exe', 'apollo-app.svg', 'uninstall-apollo.ps1'

# Whether a folder holds an Apollo of ours and nothing else: another app has that name too.
function Test-ApolloFolder($Folder) {
    if (-not (Test-Path -LiteralPath $Folder -PathType Container)) { return $false }
    if ((Get-Item -LiteralPath $Folder -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { return $false }
    $files = @(Get-ChildItem -LiteralPath $Folder -Force)
    return -not ($apolloFiles | Where-Object { $_ -notin $files.Name }) -and
        -not ($files | Where-Object { $_.Name -notin $apolloFiles -or $_.PSIsContainer -or ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) })
}

# Installs a build with its shortcut, its entry in Installed apps and its place in PATH. An Apollo in
# the old folder moves: they lead to the new folder, and only then the old one goes. What can refuse
# does so before the first change, and if a step fails, all is as before. True if one moved.
function Install-Apollo($Binary, $Icon, $Old, $New, $Version, $Menu, $RegistryPath, $EnvironmentPath) {
    $moving = Test-ApolloFolder $Old
    $ours = @($New; if ($moving) { $Old })
    if ((Test-Path -LiteralPath $Menu) -and
        (New-Object -ComObject WScript.Shell).CreateShortcut($Menu).TargetPath -notin @($ours | ForEach-Object { Join-Path $_ 'apollo-app.exe' })) {
        throw "Another application owns $Menu."
    }
    $user = [Microsoft.Win32.Registry]::CurrentUser
    $literal = [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames
    $key = $user.OpenSubKey($RegistryPath, $true)
    $environment = $user.CreateSubKey($EnvironmentPath)
    try {
        if ($key -and $key.ValueCount -and ($key.GetValue('DisplayName') -ne 'Apollo' -or $key.GetValue('InstallLocation') -notin $ours)) {
            throw 'Another installation owns this Installed Apps entry.'
        }

        # As it is now. PATH keeps its literal %VARIABLES% and its type.
        $path = $environment.GetValue('Path', $null, $literal)
        $kind = if ($null -ne $path) { $environment.GetValueKind('Path') } else { [Microsoft.Win32.RegistryValueKind]::ExpandString }
        $shortcut = if (Test-Path -LiteralPath $Menu) { [IO.File]::ReadAllBytes($Menu) }
        $entry = @{}
        if ($key) { foreach ($name in $key.GetValueNames()) { $entry[$name] = @($key.GetValue($name, $null, $literal), $key.GetValueKind($name)) } }

        $listed = @("$path" -split ';' | ForEach-Object { if ($moving -and $_.Trim().TrimEnd('\') -ieq $Old.TrimEnd('\')) { $New } else { $_ } })
        $newPath = $listed -join ';'
        if (-not ($listed | Where-Object { $_.Trim().TrimEnd('\') -ieq $New.TrimEnd('\') })) {
            $newPath = if ($path) { "$($path.TrimEnd(';'));$New" } else { $New }
        }
        $aside = "$Old.old-$([guid]::NewGuid().ToString('N'))"

        Install-ApolloAppFiles $Binary $Icon $New {
            try {
                if ($newPath -cne $path) { $environment.SetValue('Path', $newPath, $kind) }
                Install-ApolloShortcut $New $Menu $(if ($moving) { $Old })
                if ($moving -and $key -and $key.ValueCount) { $key.SetValue('InstallLocation', $New) }
                Register-ApolloUninstall $New $Version $RegistryPath
                # A folder can be renamed while its app runs, and not deleted.
                if ($moving) { Rename-Item -LiteralPath $Old -NewName (Split-Path $aside -Leaf) }
            } catch {
                $stepError = $_
                # Each by itself: one that can't be put back doesn't keep the others.
                $back = @(
                    { if ($null -ne $path) { $environment.SetValue('Path', $path, $kind) } else { $environment.DeleteValue('Path', $false) } },
                    { if ($shortcut) { [IO.File]::WriteAllBytes($Menu, $shortcut) } else { [IO.File]::Delete($Menu) } },
                    {
                        if ($key) {
                            foreach ($name in $key.GetValueNames()) { if (-not $entry.ContainsKey($name)) { $key.DeleteValue($name) } }
                            foreach ($name in $entry.Keys) { $key.SetValue($name, $entry[$name][0], $entry[$name][1]) }
                        } else { $user.DeleteSubKey($RegistryPath, $false) }
                    }
                )
                foreach ($step in $back) { try { & $step } catch { Write-Warning "Could not put everything back: $_" } }
                throw $stepError
            }
        }
    } finally {
        $environment.Close()
        if ($key) { $key.Close() }
    }
    if ($moving) {
        try {
            foreach ($name in $apolloFiles) { [IO.File]::Delete((Join-Path $aside $name)) }
            [IO.Directory]::Delete($aside)
        } catch { Write-Warning "The previous build remains at $aside. Remove it after quitting Apollo." }
    }
    if ($EnvironmentPath -eq 'Environment' -and $newPath -cne $path) {
        # Tells Explorer that the real user PATH changed.
        [Environment]::SetEnvironmentVariable('APOLLO_INSTALLING', '1', 'User')
        [Environment]::SetEnvironmentVariable('APOLLO_INSTALLING', $null, 'User')
    }
    return $moving
}

function Install-ApolloShortcut($dir, $menu, $old) {
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($menu)
    if ((Test-Path -LiteralPath $menu) -and $link.TargetPath -ne "$dir\apollo-app.exe" -and
        -not ($old -and $link.TargetPath -eq "$old\apollo-app.exe")) {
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
    $version = $version -replace '^.*#(?:.*@)?', ''
    $dir = Join-Path $env:LOCALAPPDATA "Programs\apollo-app"
    $menu = Join-Path ([Environment]::GetFolderPath("Programs")) "Apollo.lnk"
    if (Install-Apollo "target\release\apollo-app.exe" "assets\icons\apollo.svg" (Join-Path $env:LOCALAPPDATA $apolloOldFolder) $dir $version $menu $apolloUninstallKey 'Environment') {
        Write-Host "Moved Apollo to $dir."
    }
} finally {
    Pop-Location
}

if (($env:Path -split ";") -notcontains $dir) { $env:Path += ";$dir" }
Write-Host "Installed Apollo (apollo-app). Quit and reopen Apollo to use the new build."

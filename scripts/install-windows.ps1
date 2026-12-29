# Builds this checkout of Apollo and installs it for the current Windows user.
function Install-ApolloAppFiles($Binary, $Icon, $Destination) {
    $ErrorActionPreference = "Stop"
    $Destination = [IO.Path]::GetFullPath($Destination)
    # Before the rename, only the icon distinguished Apollo from a separate
    # apollo-app install. Never swap out an unknown or mixed directory.
    if (Test-Path -LiteralPath $Destination) {
        $folder = Get-Item -LiteralPath $Destination -Force
        if (-not $folder.PSIsContainer -or ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Not an Apollo installation directory: $Destination"
        }
        $files = @(Get-ChildItem -LiteralPath $Destination -Force)
        $allowed = 'apollo-app.exe', 'apollo-app.svg', 'uninstall-apollo.ps1'
        $legacyIcon = Join-Path $Destination 'apollo-app.svg'
        if ((Test-Path -LiteralPath $legacyIcon -PathType Leaf) -and
            (Get-Content -Raw -LiteralPath $legacyIcon) -ceq (Get-Content -Raw -LiteralPath $Icon)) {
            $allowed = 'apollo-app.exe', 'apollo-app.svg'
        }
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

function Install-ApolloShortcut($dir, $menu) {
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($menu)
    if ((Test-Path -LiteralPath $menu) -and $link.TargetPath -notin @("$dir\apollo-app.exe", "$dir\apollo-app.exe")) {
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

Register-ApolloUninstall $dir ($version -replace '^.*#(?:.*@)?', '')
$menu = Join-Path ([Environment]::GetFolderPath("Programs")) "Apollo.lnk"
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

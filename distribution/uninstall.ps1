param([switch]$Quiet)

$apolloUninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\Apollo'

function Register-ApolloUninstall($Destination, $Version, $RegistryPath = $apolloUninstallKey) {
    $shell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    # A later install of another app in this folder could replace a generic uninstall.ps1.
    $uninstall = '"' + $shell + '" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "' + (Join-Path $Destination 'uninstall-apollo.ps1') + '"'
    $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($RegistryPath)
    try {
        if ($key.ValueCount -and ($key.GetValue('DisplayName') -ne 'Apollo' -or $key.GetValue('InstallLocation') -ne $Destination)) {
            throw 'Another installation owns this Installed Apps entry.'
        }
        $key.SetValue('DisplayName', 'Apollo')
        $key.SetValue('DisplayVersion', $Version)
        $key.SetValue('Publisher', 'apollo-dev-tools')
        $key.SetValue('InstallLocation', $Destination)
        $key.SetValue('DisplayIcon', '"' + (Join-Path $Destination 'apollo-app.exe') + '",0')
        $key.SetValue('UninstallString', $uninstall)
        $key.SetValue('QuietUninstallString', $uninstall + ' -Quiet')
        $key.SetValue('NoModify', 1)
        $key.SetValue('NoRepair', 1)
    } finally {
        $key.Close()
    }
}

function Remove-ApolloUserPath($Destination, $RegistryPath) {
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($RegistryPath, $true)
    if (-not $key) { return }
    try {
        $raw = $key.GetValue('Path', $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        if ($raw -isnot [string]) { return }
        $kept = ($raw -split ';' | Where-Object { $_.Trim().TrimEnd('\') -ine $Destination.TrimEnd('\') }) -join ';'
        if ($kept -cne $raw) {
            $key.SetValue('Path', $kept, $key.GetValueKind('Path'))
            if ($RegistryPath -eq 'Environment') {
                # Notify Explorer only when changing the real user PATH.
                [Environment]::SetEnvironmentVariable('APOLLO_INSTALLING', '1', 'User')
                [Environment]::SetEnvironmentVariable('APOLLO_INSTALLING', $null, 'User')
            }
        }
    } finally {
        $key.Close()
    }
}

# Where the app gives Windows its name for notifications (BUNDLE_ID in src/brand.rs).
$apolloNotificationsKey = 'Software\Classes\AppUserModelId\apollo.dev.tools.apollo'

function Remove-ApolloApp($Destination, $Menu, $RegistryPath, $EnvironmentPath, $NotificationsPath) {
    $entry = Get-ItemProperty -LiteralPath "HKCU:\$RegistryPath"
    if ($entry.DisplayName -ne 'Apollo' -or $entry.InstallLocation -ne $Destination) {
        throw 'The Installed Apps entry does not belong to this Apollo install.'
    }

    # Programs\apollo-app and similarly named staging folders can belong to Apollo.
    # Only remove source-installed Apollo files. A locked exe fails first, leaving
    # the script and registration intact for retry after the user quits Apollo.
    $script = Join-Path $Destination 'uninstall-apollo.ps1'
    if (Test-Path -LiteralPath $Destination) {
        if ((Get-Item -LiteralPath $Destination -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw 'Refusing to uninstall through a directory link.'
        }
        if (Test-Path -LiteralPath $script -PathType Leaf) {
            foreach ($name in 'apollo-app.exe', 'apollo-app.svg') {
                $path = Join-Path $Destination $name
                if (Test-Path -LiteralPath $path -PathType Leaf) { Remove-Item -LiteralPath $path -Force }
            }
        }
    }
    if ($Menu -and (Test-Path -LiteralPath $Menu -PathType Leaf)) {
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut($Menu)
        if ($link.TargetPath -eq (Join-Path $Destination 'apollo-app.exe')) { Remove-Item -LiteralPath $Menu -Force }
    }
    # Keep the registered script usable until shortcut removal has succeeded.
    if (Test-Path -LiteralPath $script -PathType Leaf) {
        Remove-Item -LiteralPath $script -Force
        if (-not (Get-ChildItem -LiteralPath $Destination -Force)) { [IO.Directory]::Delete($Destination) }
    }
    if (-not (Test-Path -LiteralPath $Destination)) { Remove-ApolloUserPath $Destination $EnvironmentPath }
    [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree($NotificationsPath, $false)
    [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKey($RegistryPath, $false)
}

# The source installer and tests use these functions without running removal.
if ($MyInvocation.InvocationName -eq '.') { return }
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\apollo-app'
if ($PSCommandPath -ne (Join-Path $dir 'uninstall-apollo.ps1')) { throw 'Run the installed Apollo uninstaller.' }

# Windows won't remove a directory while it's a process's working directory.
Set-Location -LiteralPath ([IO.Path]::GetTempPath())
[IO.Directory]::SetCurrentDirectory((Get-Location).ProviderPath)
$programs = [Environment]::GetFolderPath('Programs')
$menu = if ($programs) { Join-Path $programs 'Apollo.lnk' }
try {
    Remove-ApolloApp $dir $menu $apolloUninstallKey 'Environment' $apolloNotificationsKey
    if (-not $Quiet) { Write-Host 'Apollo was uninstalled. Your settings and apollo-core are unchanged.' }
} catch {
    if (-not $Quiet) { Write-Host "Could not uninstall Apollo. Quit Apollo and try again. $_" }
    throw
}

param([switch]$Uninstall, [switch]$Status, [switch]$RequestElevation, [string]$Version = '0.2.2')
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot  # this folder is scripts\
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid package version' }
$package = Join-Path $repo "dist\native\$Version"
if (-not $Status -and (Test-Path -LiteralPath (Join-Path $package 'BROKER-VERSION.txt'))) {
    throw 'This compatible TIP package uses an existing broker. Use switch-compatible-tip.ps1; for uninstall use the matching broker package.'
}
$registrar = Join-Path $package 'clay-registrar.exe'
if (-not (Test-Path -LiteralPath $registrar)) { throw 'Native package missing. Run scripts\build.ps1 first.' }
$expectedSid = ((& $registrar --user-sid) | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or $expectedSid -notmatch '^[0-9a-fA-F]{16,}$') { throw 'Could not identify original Windows token; registration not attempted' }
function Invoke-Registration([string[]]$Arguments) {
    $Arguments = @($Arguments) + @('--expected-user-sid',$expectedSid)
    if ($RequestElevation) {
        $elevatedArguments = @($Arguments | ForEach-Object { '"' + $_ + '"' })
        $process = Start-Process -FilePath $registrar -ArgumentList $elevatedArguments -Verb RunAs -WindowStyle Hidden -PassThru -Wait
        if ($process.ExitCode -ne 0) { throw "Registration command failed: $($process.ExitCode)" }
    } else {
        & $registrar @Arguments
        if ($LASTEXITCODE -ne 0) { throw 'Registration API failed. If Windows requires administrator rights, explicitly retry with -RequestElevation.' }
    }
}
if ($Status) { & $registrar --status }
elseif ($Uninstall) {
    Invoke-Registration -Arguments @('--unregister')
    $control = Join-Path $package 'clay-rime-control.exe'
    if (Test-Path -LiteralPath $control) {
        & $control --shutdown (Join-Path $package 'clay-rime-host.exe')
        if ($LASTEXITCODE -ne 0) { Write-Warning 'Registration removed; broker still has active sessions or another version. Close old input-method applications, then stop the matching broker. User data was not deleted.' }
    }
}
else {
    if (Test-Path -LiteralPath 'HKCU:\Software\Classes\CLSID\{B8D7A560-7E4F-4AA8-9CF4-68A214E1F715}\InprocServer32') { throw 'Clay is already registered. Use scripts\upgrade.ps1 rather than reinstalling the profile.' }
    $userData = Join-Path $env:LOCALAPPDATA 'ClayIME\rime'
    $control = Join-Path $package 'clay-rime-control.exe'
    $hostExe = Join-Path $package 'clay-rime-host.exe'
    & $control --check-user-db $hostExe
    if ($LASTEXITCODE -ne 0) { throw 'Legacy application still owns the dictionary. Close it before installation; no data was deleted.' }
    & (Join-Path $package 'clay-rime-setup.exe') (Join-Path $package 'rime.dll') (Join-Path $package 'data') $userData
    if ($LASTEXITCODE -ne 0) { throw 'Pinyin engine deployment failed; no registration performed.' }
    & $registrar --probe (Join-Path $package 'clay_tip.dll')
    if ($LASTEXITCODE -ne 0) { throw 'COM probe failed; no registration performed.' }
    & $control --ensure-ready $hostExe
    if ($LASTEXITCODE -ne 0) { throw 'Unified Rime broker did not become ready; registration not attempted.' }
    try { Invoke-Registration -Arguments @('--register',(Join-Path $package 'clay_tip.dll')) }
    catch { & $control --shutdown $hostExe; throw }
    & $registrar --enable
}
if ($LASTEXITCODE -ne 0) { throw 'Native input method command failed; inspect the stage error above. Other input methods and defaults were not intentionally changed.' }
# Desktop Taotao (separate program, per user): start with the input method.
if ($Uninstall) { & "$PSScriptRoot\mascot.ps1" -Remove }
elseif (-not $Status -and (Test-Path -LiteralPath (Join-Path $package 'clay-mascot.exe') -PathType Leaf)) { & "$PSScriptRoot\mascot.ps1" -Version $Version }

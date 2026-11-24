# The supported product is now the native TSF input method, NOT the old panel.
param([string]$Version = '0.2.2')
$ErrorActionPreference = 'Stop'
& "$PSScriptRoot\build-native.ps1" -Version $Version
if ($LASTEXITCODE -ne 0) { throw 'Native build failed' }

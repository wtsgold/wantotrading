# Native homepage, with the same desktop core and fixed icon/checksum checks.
param(
    [string]$CargoRunner = '',
    [string]$PythonExecutable = 'python',
    [Parameter(Mandatory=$true)][string]$InstallerCompiler,
    [Parameter(Mandatory=$true)][string]$OutputDirectory
)
$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
Set-Location -LiteralPath $root
if (& git status --porcelain) { throw 'Commit the reviewed source before building a shareable installer.' }
& (Join-Path $PSScriptRoot 'package-windows.ps1') -Local -CargoRunner $CargoRunner -PythonExecutable $PythonExecutable -OutputDirectory $OutputDirectory
if($LASTEXITCODE -ne 0){throw 'Native chart build/package failed'}
& $PythonExecutable (Join-Path $PSScriptRoot 'package-local-windows.py') --base (Join-Path $OutputDirectory 'wantotrading-windows-x64.zip') --compiler $InstallerCompiler --output $OutputDirectory
if($LASTEXITCODE -ne 0){throw 'Local installer verification failed'}

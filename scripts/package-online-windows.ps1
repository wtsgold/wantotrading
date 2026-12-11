# Reproducible online-client entry point. Existing local desktop/data stay intact.
param(
    [string]$CargoRunner = '',
    [string]$PythonExecutable = 'python',
    [Parameter(Mandatory=$true)][string]$InstallerCompiler,
    [Parameter(Mandatory=$true)][string]$Bootstrapper,
    [Parameter(Mandatory=$true)][string]$OutputDirectory,
    [string]$VerificationURL = ''
)
$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
Set-Location -LiteralPath $root
if (& git status --porcelain) { throw 'Commit the reviewed source before building a shareable installer.' }
function Invoke-ClientCargo([string[]]$CargoArguments){
    if($CargoRunner){& $CargoRunner -CargoArgs $CargoArguments}else{& cargo @CargoArguments}
    if($LASTEXITCODE -ne 0){throw "Client build/check failed: $CargoArguments"}
}
Invoke-ClientCargo -CargoArguments @('fmt','--all','--','--check')
Invoke-ClientCargo -CargoArguments @('clippy','-p','wanto-online','--all-targets','--locked','--','-D','warnings')
Invoke-ClientCargo -CargoArguments @('test','-p','wanto-online','--locked')
Invoke-ClientCargo -CargoArguments @('rustc','-p','wanto-online','--locked','--','-C','opt-level=2','-C','debuginfo=0','-C','debug-assertions=no','-C','strip=debuginfo')
$target=if($env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR}else{Join-Path $root 'target'}
$exe=Join-Path $target 'debug/wanto-online.exe'
& $PythonExecutable (Join-Path $PSScriptRoot 'package-online-windows.py') --binary $exe --compiler $InstallerCompiler --bootstrapper $Bootstrapper --output $OutputDirectory
if($LASTEXITCODE -ne 0){throw 'Client installer verification failed'}
if($VerificationURL){
    $qaRoot=Join-Path ([IO.Path]::GetFullPath($OutputDirectory)) ('client-qa-'+[Guid]::NewGuid().ToString('N'))
    $report="$qaRoot.json"
    $p=Start-Process -FilePath $exe -ArgumentList '--verify-client',$qaRoot,$report,$VerificationURL -WindowStyle Hidden -PassThru
    if(!$p.WaitForExit(45000)){Stop-Process -Id $p.Id;throw 'Owned client QA timed out'}
    if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $report)){throw 'Native client QA failed'}
    $result=Get-Content -LiteralPath $report -Raw | ConvertFrom-Json
    if(!$result.chart -or !$result.desktopShell -or !$result.native_icons -or !$result.connected_via_setup -or $result.optionalFrames -ne 0){throw 'Homepage, icon or deferred module verification failed'}
    Write-Output 'Native online client homepage/icon/setup/module checks passed.'
}

# Fixed Windows build/package entry point. No post-build stripping or patching.
# Release: ./scripts/package-windows.ps1 [version] (MSVC x64/ARM64 + Inno)
# Local:   ./scripts/package-windows.ps1 -Local [-CargoRunner <environment script>]
param(
    [string]$Version = '',
    [switch]$Local,
    [string]$CargoRunner = '',
    [string]$PythonExecutable = 'python',
    [string]$OutputDirectory = '',
    [string]$BinaryPath = '',
    [switch]$Complete,
    [string]$BundleConfiguration = '',
    [switch]$Installer,
    [string]$InstallerCompiler = ''
)
$ErrorActionPreference = 'Stop'
if ($Complete -and !$Local) { throw 'Complete runtime bundling currently supports the local Windows x64 build. Use -Local -Complete.' }
if ($Installer -and (!$Complete -or !$Local)) { throw 'The full offline installer requires -Local -Complete -Installer.' }
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
Set-Location -LiteralPath $root
if (!$OutputDirectory) { $OutputDirectory = Join-Path $root 'dist' }
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
New-Item -ItemType Directory -Force -Path $OutputDirectory | Out-Null
function Invoke-Cargo([string[]]$CargoArguments) {
    if ($CargoRunner) { & $CargoRunner -CargoArgs $CargoArguments }
    else { & cargo @CargoArguments }
    if ($LASTEXITCODE -ne 0) { throw "Cargo failed: $CargoArguments" }
}
function Invoke-Package([string]$Exe, [string]$Archive, [bool]$Native) {
    $arguments = @((Join-Path $PSScriptRoot 'windows_package.py'), 'pack', $Exe, $Archive)
    if ($Native) { $arguments += '--native' }
    & $PythonExecutable @arguments
    if ($LASTEXITCODE -ne 0) { throw 'Executable/icon/package verification failed' }
    $previousTestExe = $env:OPENTERN_PACKAGE_TEST_EXE
    try {
        $env:OPENTERN_PACKAGE_TEST_EXE = $Exe
        & $PythonExecutable (Join-Path $PSScriptRoot 'test_windows_package.py')
        if ($LASTEXITCODE -ne 0) { throw 'Package regression checks failed' }
    } finally { $env:OPENTERN_PACKAGE_TEST_EXE = $previousTestExe }
    if ($Native) {
        & (Join-Path $PSScriptRoot 'test-windows-install.ps1') -Package $Archive -PythonExecutable $PythonExecutable
    }
    $repeat = "$Archive.repeat"
    try {
        $arguments[3] = $repeat
        & $PythonExecutable @arguments | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'Repeated package verification failed' }
        if ((Get-FileHash -LiteralPath $Archive).Hash -ne (Get-FileHash -LiteralPath $repeat).Hash) {
            throw 'Identical inputs produced different packages'
        }
    } finally {
        if (Test-Path -LiteralPath $repeat) { Remove-Item -LiteralPath $repeat }
    }
    $hash = (Get-FileHash -LiteralPath $Archive -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText("$Archive.sha256", "$hash  $([IO.Path]::GetFileName($Archive))`n")
    Write-Host "Verified package: $Archive ($hash)"
}
$packageLock = [IO.File]::Open((Join-Path $OutputDirectory '.package.lock'), [IO.FileMode]::OpenOrCreate, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
try {
Invoke-Cargo -CargoArguments @('fmt', '--all', '--', '--check')
Invoke-Cargo -CargoArguments @('clippy', '--all-targets', '--locked', '--', '-D', 'warnings')
Invoke-Cargo -CargoArguments @('test', '--workspace', '--locked')
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
if ($Local) {
    Invoke-Cargo -CargoArguments @('rustc', '-p', 'opentern', '--bin', 'opentern', '--locked', '--',
        '-C', 'opt-level=2', '-C', 'debuginfo=0', '-C', 'debug-assertions=no', '-C', 'strip=debuginfo')
    if (!$BinaryPath) { $BinaryPath = Join-Path $targetDir 'debug/opentern.exe' }
    Invoke-Package $BinaryPath (Join-Path $OutputDirectory 'wantotrading-windows-x64.zip') $true
    if ($Complete) {
        if (!$BundleConfiguration -or !(Test-Path -LiteralPath $BundleConfiguration)) { throw 'Complete packaging requires a machine-local BundleConfiguration JSON with prepared public modules and runtime paths.' }
        $stage = Join-Path $OutputDirectory ('complete-stage-' + [Guid]::NewGuid().ToString('N'))
        $completeArgs = @((Join-Path $PSScriptRoot 'package-complete-windows.py'), '--base', (Join-Path $OutputDirectory 'wantotrading-windows-x64.zip'), '--config', $BundleConfiguration, '--stage', $stage)
        if ($Installer) { $completeArgs += '--prepare-only' }
        else { $completeArgs += @('--output', (Join-Path $OutputDirectory 'wantotrading-complete-windows-x64.zip')) }
        & $PythonExecutable @completeArgs
        if ($LASTEXITCODE -ne 0) { throw 'Complete distribution verification failed' }
        if ($Installer) {
            if (!$InstallerCompiler) { $InstallerCompiler = (Get-Command iscc -ErrorAction SilentlyContinue).Source }
            if (!$InstallerCompiler -or !(Test-Path -LiteralPath $InstallerCompiler)) { throw 'Provide -InstallerCompiler pointing to a verified Inno Setup compiler.' }
            & $PythonExecutable (Join-Path $PSScriptRoot 'package-windows-installer.py') --stage $stage --compiler $InstallerCompiler --output $OutputDirectory
            if ($LASTEXITCODE -ne 0) { throw 'Complete installer verification failed' }
        }
    }
    exit 0
}
$Version = $Version.TrimStart('v')
if ($Version -notmatch '^\d+\.\d+\.\d+$') {
    $Version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
}
$targets = [ordered]@{ x64 = 'x86_64-pc-windows-msvc'; arm64 = 'aarch64-pc-windows-msvc' }
foreach ($arch in $targets.Keys) {
    $target = $targets[$arch]
    Invoke-Cargo -CargoArguments @('build', '--release', '--locked', '--target', $target, '-p', 'opentern')
    $exe = Join-Path $targetDir "$target/release/opentern.exe"
    $native = ($arch -eq 'x64' -and $env:PROCESSOR_ARCHITECTURE -eq 'AMD64') -or
              ($arch -eq 'arm64' -and $env:PROCESSOR_ARCHITECTURE -eq 'ARM64')
    Invoke-Package $exe (Join-Path $OutputDirectory "wantotrading-windows-$arch.zip") $native
}
$iscc = (Get-Command iscc -ErrorAction SilentlyContinue).Source
if (!$iscc) { $iscc = Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6/ISCC.exe' }
if (!(Test-Path -LiteralPath $iscc)) { throw 'Inno Setup 6.3+ is required' }
$appId = (Get-Content -LiteralPath (Join-Path $root 'packaging/windows/app-id.txt') -Raw).Trim()
$hashX64 = (Get-FileHash -LiteralPath (Join-Path $targetDir 'x86_64-pc-windows-msvc/release/opentern.exe')).Hash.ToLowerInvariant().Substring(0,16)
$hashArm64 = (Get-FileHash -LiteralPath (Join-Path $targetDir 'aarch64-pc-windows-msvc/release/opentern.exe')).Hash.ToLowerInvariant().Substring(0,16)
& $iscc /Qp "/DVersion=$Version" "/DAppUserModelId=$appId" `
    "/DLaunchX64=opentern-$hashX64.exe" "/DLaunchArm64=opentern-$hashArm64.exe" `
    "/DSrcX64=$targetDir/x86_64-pc-windows-msvc/release/opentern.exe" `
    "/DSrcArm64=$targetDir/aarch64-pc-windows-msvc/release/opentern.exe" `
    "/DOutDir=$OutputDirectory" (Join-Path $root 'packaging/windows/opentern.iss')
if ($LASTEXITCODE -ne 0) { throw 'Inno Setup failed' }
} finally { $packageLock.Dispose() }

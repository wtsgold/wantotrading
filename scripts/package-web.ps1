param([Parameter(Mandatory=$true)][string]$OutputDirectory)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$output = [IO.Path]::GetFullPath($OutputDirectory)
Push-Location -LiteralPath $repo
try {
    if (& git status --porcelain) { throw 'Commit the exact reviewed source before creating a deployment archive.' }
    $commit = (& git rev-parse HEAD).Trim()
    New-Item -ItemType Directory -Force -Path $output | Out-Null
    $archive = Join-Path $output 'wantotrading-web-source.zip'
    & git archive --format=zip --prefix=wantotrading/ -o $archive HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Source archive failed' }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($archive)
    try {
        $entries = @($zip.Entries | ForEach-Object FullName)
        foreach ($required in @('web/server.mjs','web/public/index.html','web/package-lock.json','web/compose.yaml','web/Dockerfile','crates/data/src/bin/wanto-market-worker.rs','crates/pine/src/bin/wanto-analysis-worker.rs','crates/app/src/browser_worker.rs','web/workspaces.mjs','web/full-runtime.Dockerfile')) {
            if ($entries -notcontains ('wantotrading/' + $required)) { throw ('Missing deployment source: ' + $required) }
        }
        if ($entries | Where-Object { $_ -match '(?:^|/)(?:node_modules|web-data|local-data)(?:/|$)|(?:^|/)(?:\.env|local-secrets\.json|runtime-private\.json|run-control\.json|stop-request\.json|\.wantotrading-web-state)$|\.db(?:-wal|-shm)?$' }) { throw 'Private or runtime files found in source archive' }
    } finally { $zip.Dispose() }
    $hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText((Join-Path $output 'SOURCE_COMMIT.txt'), $commit + "`n")
    [IO.File]::WriteAllText(($archive + '.sha256'), $hash + '  wantotrading-web-source.zip' + "`n")
    Write-Output ('Verified source-only deployment archive: ' + $archive)
    Write-Output ('Source commit: ' + $commit)
} finally { Pop-Location }

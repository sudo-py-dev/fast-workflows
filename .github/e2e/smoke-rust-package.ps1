param(
    [Parameter(Mandatory)]
    [string] $ArchivePath
)

$ErrorActionPreference = 'Stop'
$archive = (Resolve-Path -LiteralPath $ArchivePath).Path
$scratch = Join-Path ([System.IO.Path]::GetTempPath()) ("fast-workflows-smoke-" + [Guid]::NewGuid())
$originalAppData = $env:LOCALAPPDATA
$process = $null
try {
    $payload = Join-Path $scratch 'package'
    $appData = Join-Path $scratch 'appdata'
    $legacy = Join-Path $appData 'StartApp'
    New-Item -ItemType Directory -Path $legacy -Force | Out-Null
    Expand-Archive -LiteralPath $archive -DestinationPath $payload
    $legacyStore = Join-Path $legacy 'store.json'
    @'
{"schemaVersion":4,"items":{},"workspaces":[{"id":"smoke","name":"Package smoke workspace","items":[]}],"customCategories":[]}
'@ | Set-Content -LiteralPath $legacyStore -Encoding utf8NoBOM
    $before = (Get-FileHash -LiteralPath $legacyStore -Algorithm SHA256).Hash
    $env:LOCALAPPDATA = $appData
    $process = Start-Process -FilePath (Join-Path $payload 'fast-workflows.exe') -WorkingDirectory $payload -PassThru
    $importedStore = Join-Path $appData 'fast-workflows/store.json'
    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    do {
        $process.Refresh()
        if ($process.HasExited) { throw "Fast Workflows exited during startup with code $($process.ExitCode)." }
        if ((Test-Path -LiteralPath $importedStore) -and $process.MainWindowHandle -ne 0) { break }
        Start-Sleep -Milliseconds 250
    } while ([DateTime]::UtcNow -lt $deadline)
    if ($process.MainWindowHandle -eq 0) { throw 'The packaged app did not show a window.' }
    $store = Get-Content -LiteralPath $importedStore -Raw | ConvertFrom-Json
    if ($store.schemaVersion -ne 4 -or $store.workspaces.Count -ne 1 -or
        $store.workspaces[0].name -ne 'Package smoke workspace') {
        throw 'The packaged app did not import the legacy workspace.'
    }
    if ((Get-FileHash -LiteralPath $legacyStore -Algorithm SHA256).Hash -ne $before) {
        throw 'The packaged app modified the legacy store.'
    }
} finally {
    $env:LOCALAPPDATA = $originalAppData
    if ($null -ne $process -and -not $process.HasExited) {
        Stop-Process -Id $process.Id -Force
        $process.WaitForExit()
    }
    if (Test-Path -LiteralPath $scratch) {
        Remove-Item -LiteralPath $scratch -Recurse -Force
    }
}

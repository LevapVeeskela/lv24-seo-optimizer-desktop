#Requires -Version 7.0
param(
    [Parameter(Mandatory)][string]$Candidate,
    [Parameter(Mandatory)][string]$ExpectedEngine,
    [Parameter(Mandatory)][string]$ExpectedVersion,
    [Parameter(Mandatory)][string]$ExpectedEngineSha256,
    [Parameter(Mandatory)][string]$ExpectedEngineRoot
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows' -or -not $IsWindows) {
    throw 'Installer lifecycle is restricted to disposable GitHub-hosted Windows runners.'
}
$reg = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\LV24 SEO Optimizer'
$appData = Join-Path $env:APPDATA 'by.lv24.seo.desktop'
$localData = Join-Path $env:LOCALAPPDATA 'by.lv24.seo.desktop'
$defaultInstall = Join-Path $env:LOCALAPPDATA 'LV24 SEO Optimizer'
foreach ($path in @($reg, $appData, $localData, $defaultInstall, 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\LV24 SEO Optimizer')) {
    if (Test-Path -LiteralPath $path) { throw 'Refusing to touch an existing installation or workspace.' }
}
$root = Join-Path $env:RUNNER_TEMP ("lv24-lifecycle-" + [guid]::NewGuid().ToString('N'))
$install = Join-Path $root 'install'
New-Item -ItemType Directory -Path $root | Out-Null
$old = Join-Path $root 'baseline.exe'
$baseline = 'https://github.com/LevapVeeskela/lv24-seo-optimizer-desktop/releases/download/v0.9.9/LV24.SEO.Optimizer_0.9.9_x64-setup.exe'
Invoke-WebRequest -Uri $baseline -OutFile $old -TimeoutSec 120
if ((Get-FileHash -LiteralPath $old).Hash.ToLowerInvariant() -ne 'f0cb085c9ad7c2e92529c821480bcb67835d3e5088cf84b1e8d4b406456046f6') { throw 'Baseline installer digest mismatch.' }
$candidatePath = (Resolve-Path -LiteralPath $Candidate).Path
if ($ExpectedVersion -eq '0.9.9' -or $ExpectedEngineSha256 -notmatch '^[0-9a-fA-F]{64}$') {
    throw 'Candidate version or expected digest is invalid.'
}
function Get-EngineInventory([string]$Directory) {
    $base = (Resolve-Path -LiteralPath $Directory).Path
    $inventory = [ordered]@{}
    foreach ($item in (Get-ChildItem -LiteralPath $base -File -Recurse -Force | Sort-Object FullName)) {
        $relative = [IO.Path]::GetRelativePath($base, $item.FullName)
        $inventory[$relative] = (Get-FileHash -LiteralPath $item.FullName).Hash
    }
    return ($inventory | ConvertTo-Json -Compress)
}
$expectedInventory = Get-EngineInventory $ExpectedEngineRoot
$installedEngineRoot = Join-Path $install 'engine\lv24-seo'
function Assert-EngineInventory([string]$Expected) {
    $expectedMap = $Expected | ConvertFrom-Json -AsHashtable
    $actualMap = (Get-EngineInventory $installedEngineRoot) | ConvertFrom-Json -AsHashtable
    $missing = @($expectedMap.Keys | Where-Object { -not $actualMap.Contains($_) })
    $extra = @($actualMap.Keys | Where-Object { -not $expectedMap.Contains($_) })
    $changed = @($expectedMap.Keys | Where-Object { $actualMap.Contains($_) -and $actualMap[$_] -cne $expectedMap[$_] })
    if ($missing.Count + $extra.Count + $changed.Count -gt 0) {
        [ordered]@{ missing=$missing; extra=$extra; changed=$changed } | ConvertTo-Json -Depth 4 | Write-Output
        throw "Installed engine inventory mismatch: missing=$($missing.Count), extra=$($extra.Count), changed=$($changed.Count)"
    }
}
function Run-Nsis([string]$File, [string]$Arguments) {
    $psi = [Diagnostics.ProcessStartInfo]::new($File, $Arguments)
    $psi.UseShellExecute = $false
    $process = [Diagnostics.Process]::Start($psi)
    try {
        if (-not $process.WaitForExit(240000)) {
            $process.Kill($true)
            throw 'Installer timed out.'
        }
        if ($process.ExitCode -ne 0) { throw "Installer exit code $($process.ExitCode)" }
    } finally { $process.Dispose() }
}
function Assert-Installation([string]$Version, [string]$EngineVersion, [string]$Digest = '') {
    $entry = Get-ItemProperty -LiteralPath $reg
    if ($entry.DisplayVersion -ne $Version -or $entry.InstallLocation.Trim('"') -ne $install) { throw 'Registry version or install location mismatch.' }
    $engine = Join-Path $install 'engine\lv24-seo\lv24-seo.exe'
    foreach ($file in @($engine, (Join-Path $install 'lv24-seo-desktop.exe'), (Join-Path $install 'uninstall.exe'))) {
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing installed file: $file" }
    }
    if ($Digest -and (Get-FileHash -LiteralPath $engine).Hash.ToLowerInvariant() -ne $Digest.ToLowerInvariant()) { throw 'Installed engine digest mismatch.' }
    $raw = & $engine version --json
    if ($LASTEXITCODE -ne 0) { throw 'Installed engine smoke failed.' }
    $result = $raw | ConvertFrom-Json
    if ($result.ok -ne $true -or $result.data.version -ne $EngineVersion) { throw 'Installed engine version mismatch.' }
}
$report = [ordered]@{ baseline='0.9.9'; candidate=$ExpectedVersion; engine=$ExpectedEngine; installer_sha256=(Get-FileHash -LiteralPath $candidatePath).Hash.ToLowerInvariant(); steps=@() }
function Mark([string]$Step) {
    $report.steps += $Step
    $report | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $env:GITHUB_WORKSPACE 'installer-lifecycle.json') -Encoding utf8
    Write-Output "$Step PASS"
}
$env:LV24_SEO_ALLOW_FILE_SECRETS = '0'
Run-Nsis $old "/S /NS /D=$install"
Assert-Installation '0.9.9' '0.15.3'
$baselineInventory = Get-EngineInventory $installedEngineRoot
Mark 'baseline_install'
New-Item -ItemType Directory -Path $appData -Force | Out-Null
$marker = Join-Path $appData 'qualification-marker.txt'
[IO.File]::WriteAllText($marker, 'synthetic lifecycle marker')
$markerHash = (Get-FileHash -LiteralPath $marker).Hash
function Assert-Marker {
    if ((Get-FileHash -LiteralPath $marker).Hash -ne $markerHash) { throw 'Synthetic user data changed.' }
}
Run-Nsis $candidatePath "/S /NS /UPDATE /D=$install"
Assert-Installation $ExpectedVersion $ExpectedEngine $ExpectedEngineSha256
Assert-EngineInventory $expectedInventory
Assert-Marker
Mark 'upgrade'
# Manual rollback explicitly uninstalls the candidate, preserving app data.
# An already-published old installer cannot contain the new cleanup hook.
$rollbackUninstaller = Join-Path $root 'rollback-uninstall-copy.exe'
Copy-Item -LiteralPath (Join-Path $install 'uninstall.exe') -Destination $rollbackUninstaller
Run-Nsis $rollbackUninstaller "/S /UPDATE _?=$install"
if (Test-Path -LiteralPath $installedEngineRoot) { throw 'Candidate engine remains before rollback.' }
Assert-Marker
Run-Nsis $old "/S /NS /D=$install"
Assert-Installation '0.9.9' '0.15.3'
Assert-EngineInventory $baselineInventory
Assert-Marker
Mark 'manual_rollback'
function Run-SignedUpgrade {
    $payloadRoot = Join-Path $root 'signed-update'
    New-Item -ItemType Directory -Path $payloadRoot | Out-Null
    $payload = Join-Path $payloadRoot 'payload.exe'
    Copy-Item -LiteralPath $candidatePath -Destination $payload
    $key = Join-Path $payloadRoot 'test.key'
    $public = "$key.pub"
    # Never use the production signing key, including inherited CI variables.
    Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY,Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue
    try {
        node node_modules/@tauri-apps/cli/tauri.js signer generate --ci --password "" --write-keys $key *> $null
        if ($LASTEXITCODE -ne 0) { throw 'Ephemeral signer generation failed.' }
        node node_modules/@tauri-apps/cli/tauri.js signer sign --private-key-path $key --password "" --app-version $ExpectedVersion $payload *> $null
        if ($LASTEXITCODE -ne 0) { throw 'Ephemeral installer signing failed.' }
    } finally {
        if (Test-Path -LiteralPath $key) { Remove-Item -LiteralPath $key -Force }
    }
    $python = (uv python find 3.12 | Select-Object -Last 1).Trim()
    if ($LASTEXITCODE -ne 0) { throw 'Python 3.12 unavailable.' }
    $psi = [Diagnostics.ProcessStartInfo]::new($python)
    $psi.UseShellExecute = $false
    foreach ($arg in @('-u', (Join-Path $env:GITHUB_WORKSPACE 'scripts/test-signed-updater-server.py'), '--root', $payloadRoot, '--version', $ExpectedVersion)) {
        $psi.ArgumentList.Add($arg)
    }
    $server = [Diagnostics.Process]::Start($psi)
    try {
        $portFile = Join-Path $payloadRoot 'port.txt'
        for ($i=0; $i -lt 50 -and -not (Test-Path -LiteralPath $portFile); $i++) {
            if ($server.HasExited) { throw 'Loopback server exited.' }
            Start-Sleep -Milliseconds 200
        }
        $port = [int](Get-Content -LiteralPath $portFile -Raw)
        $env:LV24_QA_MANIFEST = "http://127.0.0.1:$port/manifest.json"
        $env:LV24_QA_PUBLIC_KEY = $public
        $env:LV24_QA_INSTALLED_EXE = Join-Path $install 'lv24-seo-desktop.exe'
        cargo test --locked --release --manifest-path src-tauri/Cargo.toml --test updater_lifecycle -- --ignored --exact disposable_signed_nsis_update --nocapture
        if ($LASTEXITCODE -ne 0) { throw 'Signed updater check/download/install failed.' }
        # The updater exits after ShellExecute; independently verify the OS result.
        $deadline = [DateTime]::UtcNow.AddMinutes(4)
        do {
            $entry = Get-ItemProperty -LiteralPath $reg -ErrorAction SilentlyContinue
            if ($entry.DisplayVersion -eq $ExpectedVersion) { break }
            Start-Sleep -Seconds 1
        } while ([DateTime]::UtcNow -lt $deadline)
        if ($entry.DisplayVersion -ne $ExpectedVersion) { throw 'Signed installer did not complete.' }
        Assert-Installation $ExpectedVersion $ExpectedEngine $ExpectedEngineSha256
        Assert-EngineInventory $expectedInventory
        Assert-Marker
        Mark 'signed_check_download_install'
    } finally {
        if (-not $server.HasExited) { $server.Kill($true); $server.WaitForExit() }
        $server.Dispose()
        Remove-Item Env:LV24_QA_MANIFEST,Env:LV24_QA_PUBLIC_KEY,Env:LV24_QA_INSTALLED_EXE -ErrorAction SilentlyContinue
    }
}

Run-SignedUpgrade
# Execute a copied uninstaller with NSIS _?= to wait for the real uninstall.
$uninstaller = Join-Path $root 'uninstall-copy.exe'
Copy-Item -LiteralPath (Join-Path $install 'uninstall.exe') -Destination $uninstaller
Run-Nsis $uninstaller "/S _?=$install"
if (Test-Path -LiteralPath $reg) { throw 'Uninstall registry entry remains.' }
foreach ($file in @('lv24-seo-desktop.exe','engine\lv24-seo\lv24-seo.exe')) {
    if (Test-Path -LiteralPath (Join-Path $install $file)) { throw 'Installed executable remains after uninstall.' }
}
Assert-Marker
Mark 'uninstall_preserves_data'

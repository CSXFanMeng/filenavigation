param(
    [string]$TestRoot = 'H:\DevelopmentTesting\FileNavigation'
)

$ErrorActionPreference = 'Stop'
$sourceRoot = Split-Path $PSScriptRoot -Parent
$testPath = [IO.Path]::GetFullPath($TestRoot)
if ($testPath.TrimEnd('\') -eq $sourceRoot.TrimEnd('\')) {
    throw 'The test environment must be separate from the source checkout.'
}
New-Item -ItemType Directory -Path $testPath -Force | Out-Null

# Include new source files while excluding ignored build outputs and dependencies.
$trackedFiles = & git -C $sourceRoot -c core.quotepath=false ls-files --cached --others --exclude-standard
if ($LASTEXITCODE -ne 0) { throw 'Cannot enumerate project files.' }
foreach ($relativePath in @($trackedFiles) + @('scripts/test-local.ps1')) {
    $sourcePath = Join-Path $sourceRoot $relativePath
    if (!(Test-Path -LiteralPath $sourcePath -PathType Leaf)) { continue }
    $destinationPath = Join-Path $testPath $relativePath
    New-Item -ItemType Directory -Path (Split-Path $destinationPath -Parent) -Force | Out-Null
    Copy-Item -LiteralPath $sourcePath -Destination $destinationPath -Force
}

$temporaryPath = Join-Path $testPath '.tmp'
New-Item -ItemType Directory -Path $temporaryPath -Force | Out-Null
$savedEnvironment = @{}
foreach ($variable in @('TEMP', 'TMP', 'CARGO_TARGET_DIR', 'npm_config_cache')) {
    $savedEnvironment[$variable] = [Environment]::GetEnvironmentVariable($variable, 'Process')
}
try {
    $env:TEMP = $temporaryPath
    $env:TMP = $temporaryPath
    $env:CARGO_TARGET_DIR = Join-Path $testPath 'src-tauri/target'
    $env:npm_config_cache = Join-Path $testPath '.npm-cache'
    Push-Location $testPath
    try {
        & npm.cmd ci --prefer-offline --no-audit --no-fund
        if ($LASTEXITCODE -ne 0) { throw 'Frontend dependency installation failed.' }
        & npm.cmd test
        if ($LASTEXITCODE -ne 0) { throw 'Frontend tests failed.' }
        & npm.cmd run build
        if ($LASTEXITCODE -ne 0) { throw 'Frontend build failed.' }
        & cargo test --manifest-path src-tauri/Cargo.toml --locked
        if ($LASTEXITCODE -ne 0) { throw 'Rust tests failed.' }
    } finally { Pop-Location }
} finally {
    foreach ($variable in $savedEnvironment.Keys) {
        [Environment]::SetEnvironmentVariable($variable, $savedEnvironment[$variable], 'Process')
    }
}
Write-Host "Test environment verified: $testPath"

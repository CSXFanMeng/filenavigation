$ErrorActionPreference = 'Stop'
$testRoot = 'H:\DevelopmentTesting\FileNavigation'
$fixtureRoot = Join-Path $testRoot '.tmp\file-lock-live'
$fixture = Join-Path $fixtureRoot 'disposable-holder.lock'
$copy = Join-Path $fixtureRoot 'file-lock-live-holder.exe'
$saved = @{}
foreach ($name in @('TEMP', 'TMP', 'CARGO_TARGET_DIR', 'FILE_NAVIGATION_TEST_LOCK_FILE', 'FILE_NAVIGATION_TEST_LOCK_PID', 'FILE_NAVIGATION_TEST_LOCK_HOLDER')) {
    $saved[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
}
$holder = $null
Push-Location $testRoot
try {
    $env:TEMP = Join-Path $testRoot '.tmp'
    $env:TMP = $env:TEMP
    $env:CARGO_TARGET_DIR = Join-Path $testRoot 'src-tauri\target'
    $artifacts = & cargo test --manifest-path src-tauri/Cargo.toml --locked --lib --no-run --message-format=json
    if ($LASTEXITCODE -ne 0) { throw 'Cannot build native test binary.' }
    $binary = $artifacts | ForEach-Object { $_ | ConvertFrom-Json } |
        Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'filenavigation_lib' -and $_.executable } |
        Select-Object -Last 1 -ExpandProperty executable
    $binary = [IO.Path]::GetFullPath($binary)
    $expectedParent = [IO.Path]::GetFullPath((Join-Path $env:CARGO_TARGET_DIR 'debug\deps')) + '\'
    if (!$binary.StartsWith($expectedParent, [StringComparison]::OrdinalIgnoreCase)) { throw 'Unexpected binary outside the test target directory.' }
    New-Item -ItemType Directory -Path $fixtureRoot -Force | Out-Null
    if ([IO.Path]::GetFullPath($fixtureRoot) -ne (Join-Path $testRoot '.tmp\file-lock-live')) { throw 'Unexpected fixture directory.' }
    [IO.File]::WriteAllText($fixture, 'Disposable FileNavigation lock fixture only.')
    Copy-Item -LiteralPath $binary -Destination $copy -Force
    $env:FILE_NAVIGATION_TEST_LOCK_FILE = $fixture
    $env:FILE_NAVIGATION_TEST_LOCK_HOLDER = '1'
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $copy
    $info.Arguments = '--ignored --exact file_locks::platform::tests::live_disposable_holder --nocapture'
    $info.WorkingDirectory = $fixtureRoot
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $holder = [Diagnostics.Process]::Start($info)
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    $ready = $false
    while ([DateTime]::UtcNow -lt $deadline) {
        $lineTask = $holder.StandardOutput.ReadLineAsync()
        if (!$lineTask.Wait(10000)) { throw 'Disposable holder readiness timed out.' }
        $line = $lineTask.Result
        if ($null -eq $line) { throw "Disposable holder exited before readiness: $($holder.StandardError.ReadToEnd())" }
        if ($line -eq "FILE_NAVIGATION_HOLDER_READY:$($holder.Id)") { $ready = $true; break }
    }
    if (!$ready) { throw 'Disposable holder was not ready.' }
    $env:FILE_NAVIGATION_TEST_LOCK_PID = [string]$holder.Id
    & $binary --ignored --exact file_locks::platform::tests::live_unlock_explicit_disposable_holder_only --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'Live disposable-holder unlock test failed.' }
    if (!$holder.WaitForExit(5000)) { throw 'Disposable holder did not exit.' }
    Write-Host 'PASS: exact disposable holder detected, identity verified, unlocked and confirmed exited.'
} finally {
    if ($holder) {
        if (!$holder.HasExited) {
            # Only the process object started above is eligible for failure cleanup.
            $holder.Kill()
            $holder.WaitForExit()
        }
        $holder.Dispose()
    }
    foreach ($name in $saved.Keys) { [Environment]::SetEnvironmentVariable($name, $saved[$name], 'Process') }
    Pop-Location
}

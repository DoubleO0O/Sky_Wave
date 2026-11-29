$ErrorActionPreference = 'Stop'
$controller = Get-Content -Raw (Join-Path $PSScriptRoot '..\overnight.ps1')
$checks = @(
  @{ Name = 'has bounded timeout parameter'; Pass = $controller -match '\[ValidateRange\(1,35791\)\]\[int\]\$CodexTimeoutMinutes' },
  @{ Name = 'has bounded retry parameter'; Pass = $controller -match '\[ValidateRange\(0,5\)\]\[int\]\$CodexRetryCount' },
  @{ Name = 'waits with bounded timeout'; Pass = $controller -match 'WaitForExit\(\$timeoutMs\)' },
  @{ Name = 'kills timed out process tree'; Pass = $controller -match 'taskkill.*\/T.*\/F' },
  @{ Name = 'checks process tree termination'; Pass = $controller -match 'function Stop-CodexProcessTree' },
  @{ Name = 'isolates attempt files'; Pass = $controller -match 'run-\$\(\[guid\]::NewGuid' },
  @{ Name = 'does not use unbounded wait'; Pass = $controller -notmatch '\-PassThru\s+\-Wait' },
  @{ Name = 'supports library-only test loading'; Pass = $controller -match 'if\(\$LibraryOnly\)' }
)
$failed = @($checks | Where-Object { -not $_.Pass })
$checks | ForEach-Object { Write-Output ("{0}: {1}" -f $_.Name, $(if($_.Pass){'PASS'}else{'FAIL'})) }
if($failed.Count -gt 0){ throw ("Controller safety checks failed: " + (($failed | ForEach-Object Name) -join ', ')) }

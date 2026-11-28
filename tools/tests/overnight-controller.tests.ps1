$ErrorActionPreference = 'Stop'
$controller = Get-Content -Raw (Join-Path $PSScriptRoot '..\overnight.ps1')
$checks = @(
  @{ Name = 'has timeout parameter'; Pass = $controller -match '\$CodexTimeoutMinutes' },
  @{ Name = 'waits with bounded timeout'; Pass = $controller -match 'WaitForExit\(\$timeoutMs\)' },
  @{ Name = 'kills timed out process tree'; Pass = $controller -match 'taskkill.*\/T.*\/F' },
  @{ Name = 'does not use unbounded wait'; Pass = $controller -notmatch '\-PassThru\s+\-Wait' }
)
$failed = @($checks | Where-Object { -not $_.Pass })
$checks | ForEach-Object { Write-Output ("{0}: {1}" -f $_.Name, $(if($_.Pass){'PASS'}else{'FAIL'})) }
if($failed.Count -gt 0){ throw ("Controller safety checks failed: " + (($failed | ForEach-Object Name) -join ', ')) }

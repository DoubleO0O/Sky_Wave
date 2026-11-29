$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$controller = Join-Path $root 'tools\overnight.ps1'

function Assert-True([bool]$Condition, [string]$Message) {
  if(-not $Condition) { throw "FAIL: $Message" }
  Write-Output "PASS: $Message"
}

$invalidRetry = & pwsh -NoProfile -File $controller -LibraryOnly -CodexRetryCount 6 2>&1
Assert-True ($LASTEXITCODE -ne 0) 'retry count above hard limit is rejected'
$invalidTimeout = & pwsh -NoProfile -File $controller -LibraryOnly -CodexTimeoutMinutes 35792 2>&1
Assert-True ($LASTEXITCODE -ne 0) 'timeout above Int32-safe limit is rejected'

. $controller -LibraryOnly
function Invoke-TaskKill {
  param([int]$ProcessId)
  [pscustomobject]@{ ExitCode = 0; Output = @('simulated kill') }
}
$child = Start-Process -FilePath 'pwsh' -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds 60' -PassThru
try {
  $threw = $false
  try { Stop-CodexProcessTree -Process $child -GraceMs 50 | Out-Null } catch { $threw = $true }
  Assert-True $threw 'failed process-tree exit stops instead of retrying'
} finally {
  if(-not $child.HasExited) { & taskkill.exe /PID $child.Id /T /F | Out-Null }
}

function Invoke-TaskKill {
  param([int]$ProcessId)
  [pscustomobject]@{ ExitCode = 1; Output = @('simulated taskkill failure') }
}
$child2 = Start-Process -FilePath 'pwsh' -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds 60' -PassThru
try {
  $threw = $false
  try { Stop-CodexProcessTree -Process $child2 -GraceMs 50 | Out-Null } catch { $threw = $true }
  Assert-True $threw 'taskkill failure stops instead of retrying'
} finally {
  if(-not $child2.HasExited) { & taskkill.exe /PID $child2.Id /T /F | Out-Null }
}

$fakeDir = Join-Path ([IO.Path]::GetTempPath()) "maustudio-codex-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $fakeDir | Out-Null
$counter = Join-Path $fakeDir 'counter.txt'
$fakeCodex = Join-Path $fakeDir 'codex.cmd'
@"
@echo off
set /a n=0
if exist "$counter" set /p n=<"$counter"
set /a n+=1
>"$counter" echo %n%
if %n%==1 exit /b 17
exit /b 0
"@ | Set-Content -LiteralPath $fakeCodex -Encoding ASCII
$oldPath = $env:PATH
$env:PATH = "$fakeDir;$oldPath"
$ops = Join-Path $fakeDir 'ops'
$log = Join-Path $fakeDir 'codex.log'
New-Item -ItemType Directory -Path $ops | Out-Null
try {
  $script:Ops = $ops
  $script:Logs = $ops
  $script:CodexTimeoutMinutes = 1
  $script:CodexRetryCount = 1
  $code = Invoke-Codex -Worktree $fakeDir -Prompt 'test prompt' -LogPath $log -Mode 'read' -CodexExecutable $fakeCodex
  Assert-True ($code -eq 0) 'retry succeeds after one CLI failure'
  Assert-True ((Get-Content $counter -Raw).Trim() -eq '2') 'retry invoked exactly twice'
  Assert-True (@(Get-ChildItem $ops -File | Where-Object { $_.Name -match '\.(stdin|stderr)$|\.run-' }).Count -eq 0) 'attempt temporary files are cleaned independently'
} finally {
  $env:PATH = $oldPath
  Remove-Item -LiteralPath $fakeDir -Recurse -Force -ErrorAction SilentlyContinue
}

$slowDir = Join-Path ([IO.Path]::GetTempPath()) "maustudio-codex-slow-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $slowDir | Out-Null
$slowCodex = Join-Path $slowDir 'codex.cmd'
$slowScript = @'
@echo off
pwsh -NoProfile -Command "Start-Sleep -Seconds 5"
exit /b 0
'@
$slowScript | Set-Content -LiteralPath $slowCodex -Encoding ASCII
$slowOps = Join-Path $slowDir 'ops'
$slowLog = Join-Path $slowDir 'codex.log'
New-Item -ItemType Directory -Path $slowOps | Out-Null
$oldPath = $env:PATH
$env:PATH = "$slowDir;$oldPath"
try {
  function Invoke-TaskKill {
    param([int]$ProcessId)
    $output = @(& taskkill.exe /PID $ProcessId /T /F 2>&1)
    [pscustomobject]@{ ExitCode = $LASTEXITCODE; Output = $output }
  }
  $script:Ops = $slowOps
  $script:Logs = $slowOps
  $script:CodexRetryCount = 0
    $timedCode = Invoke-Codex -Worktree $slowDir -Prompt 'slow prompt' -LogPath $slowLog -Mode 'read' -TimeoutOverrideMs 100 -CodexExecutable $slowCodex
  Assert-True ($timedCode -eq 124) "real slow process is terminated by bounded timeout (code=$timedCode)"
  Assert-True (@(Get-ChildItem $slowOps -File | Where-Object { $_.Name -match '\.(stdin|stderr)$|\.run-' }).Count -eq 0) 'timed-out attempt files are cleaned'
} finally {
  $env:PATH = $oldPath
  Remove-Item -LiteralPath $slowDir -Recurse -Force -ErrorAction SilentlyContinue
}

$treeProbeDir = Join-Path ([IO.Path]::GetTempPath()) "maustudio-codex-tree-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $treeProbeDir | Out-Null
$treeProbe = Start-Process -FilePath 'pwsh' -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds 60' -PassThru
try {
  function Invoke-TaskKill {
    param([int]$ProcessId)
    [pscustomobject]@{ ExitCode = 0; Output = @('simulated kill') }
  }
  function Get-CimInstance {
    throw 'simulated CIM failure'
  }
  $threw = $false
  try { Stop-CodexProcessTree -Process $treeProbe -GraceMs 50 | Out-Null } catch { $threw = $true }
  Assert-True $threw 'CIM process-tree enumeration failure fails closed'
  $negativeGrace = $false
  try { Stop-CodexProcessTree -Process $treeProbe -GraceMs -1 | Out-Null } catch { $negativeGrace = $true }
  Assert-True $negativeGrace 'negative process-tree grace period is rejected'
} finally {
  if(-not $treeProbe.HasExited) { & taskkill.exe /PID $treeProbe.Id /T /F | Out-Null }
  Remove-Item -LiteralPath $treeProbeDir -Recurse -Force -ErrorAction SilentlyContinue
}

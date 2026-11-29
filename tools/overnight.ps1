param(
  [int]$MaxHours = 72,
  [ValidateRange(1,35791)][int]$CodexTimeoutMinutes = 30,
  [ValidateRange(0,5)][int]$CodexRetryCount = 2,
  [string]$CodexExecutable = 'codex',
  [switch]$LibraryOnly
)
$ErrorActionPreference = 'Stop'
$Root = 'D:\Studio\Maustudio'
$Ops = Join-Path $Root 'ops'
$Logs = Join-Path $Ops 'logs'
$Reports = Join-Path $Ops 'reports'
$Worktrees = Join-Path $Root '.worktrees'
$StatePath = Join-Path $Ops 'RUN-STATE.json'
$LockPath = Join-Path $Ops 'overnight.lock'
New-Item -ItemType Directory -Force -Path $Ops,$Logs,$Reports,$Worktrees | Out-Null

function Write-Log([string]$Message) {
  $line = "[$(Get-Date -Format 's')] $Message"
  $line | Tee-Object -FilePath (Join-Path $Logs 'overnight.log') -Append | Out-Null
}
function Save-State($State) {
  $State.updated_at = (Get-Date).ToString('o')
  $tmp = "$StatePath.tmp"
  $State | ConvertTo-Json -Depth 20 | Set-Content -LiteralPath $tmp -Encoding UTF8
  Move-Item -Force -LiteralPath $tmp -Destination $StatePath
}
function Set-TaskState($State,[string]$Task,[string]$Status,[string]$Note) {
  $State.current_task = $Task
  $State.last_verification = $Note
  if($Status -eq 'completed' -and @($State.completed_tasks) -notcontains $Task){
    $State.completed_tasks = @($State.completed_tasks) + $Task
  }
  if($Status -eq 'blocked' -and @($State.blocked_tasks) -notcontains $Task){
    $State.blocked_tasks = @($State.blocked_tasks) + $Task
  }
  Save-State $State
}
function Invoke-TaskKill([int]$ProcessId) {
  $output = @(& taskkill.exe /PID $ProcessId /T /F 2>&1)
  [pscustomobject]@{ ExitCode = $LASTEXITCODE; Output = $output }
}
function Get-ProcessTreeIds([int]$RootProcessId) {
  $processes = @(Get-CimInstance Win32_Process -ErrorAction Stop | Select-Object ProcessId,ParentProcessId)
  $ids = [System.Collections.Generic.HashSet[int]]::new()
  $queue = [System.Collections.Generic.Queue[int]]::new()
  [void]$ids.Add($RootProcessId)
  $queue.Enqueue($RootProcessId)
  while($queue.Count -gt 0) {
    $parent = $queue.Dequeue()
    foreach($child in $processes | Where-Object { $_.ParentProcessId -eq $parent }) {
      $childId = [int]$child.ProcessId
      if($ids.Add($childId)) { $queue.Enqueue($childId) }
    }
  }
  return @($ids)
}
function Stop-CodexProcessTree([System.Diagnostics.Process]$Process,[ValidateRange(1,2147483647)][int]$GraceMs=5000) {
  $treeIds = @(Get-ProcessTreeIds $Process.Id)
  $result = Invoke-TaskKill $Process.Id
  if($result.ExitCode -ne 0) { throw "taskkill failed for Codex PID $($Process.Id), exit $($result.ExitCode)" }
  if(-not $Process.WaitForExit($GraceMs) -or -not $Process.HasExited) { throw "Codex process did not exit after timeout for PID $($Process.Id)" }
  $deadline = [DateTime]::UtcNow.AddMilliseconds($GraceMs)
  do {
    $alive = @(Get-CimInstance Win32_Process -ErrorAction Stop | Where-Object { $treeIds -contains [int]$_.ProcessId })
    if($alive.Count -eq 0) { break }
    Start-Sleep -Milliseconds 50
  } while([DateTime]::UtcNow -lt $deadline)
  if($alive.Count -gt 0) { throw "surviving Codex process tree after timeout for PID $($Process.Id): $(@($alive | ForEach-Object ProcessId) -join ',')" }
  return $result
}
function Invoke-Codex([string]$Worktree,[string]$Prompt,[string]$LogPath,[string]$Mode='write',[ValidateRange(0,2147483647)][int]$TimeoutOverrideMs=0,[string]$CodexExecutable=$script:CodexExecutable) {
  $promptFile = Join-Path $Ops "prompt-$([guid]::NewGuid().ToString('N')).md"
  $promptFiles = @($promptFile)
  $args = @('exec','--cd',$Worktree,'--json','--color','never','--trust','--ephemeral','--skip-git-repo-check')
  if($Mode -eq 'write') { $args += @('--approve-for-me') }
  else { $args += @('--sandbox','read-only') }
  $args += '-'
  $timeoutMs = if($TimeoutOverrideMs -gt 0) { $TimeoutOverrideMs } else { [int]([Math]::Min([int]::MaxValue, [long]$CodexTimeoutMinutes * 60L * 1000L)) }
  $attempts = $CodexRetryCount + 1
  $code = 125
  try {
    Set-Content -LiteralPath $promptFile -Value $Prompt -Encoding UTF8
    for($attempt = 1; $attempt -le $attempts; $attempt++) {
      $stdinFile = Join-Path $Ops "prompt-$([guid]::NewGuid().ToString('N')).md.stdin"
      $runLog = "$LogPath.run-$([guid]::NewGuid().ToString('N'))"
      $errFile = "$runLog.stderr"
      $promptFiles += $stdinFile,$runLog,$errFile
      Copy-Item -LiteralPath $promptFile -Destination $stdinFile -Force
      Write-Log "Codex start attempt=$attempt/$attempts mode=$Mode path=$Worktree"
      $proc = Start-Process -FilePath $CodexExecutable -ArgumentList $args -WorkingDirectory $Worktree -NoNewWindow -PassThru -RedirectStandardInput $stdinFile -RedirectStandardOutput $runLog -RedirectStandardError $errFile
      $completed = $proc.WaitForExit($timeoutMs)
      if(-not $completed) {
        Write-Log "Codex timeout attempt=$attempt/$attempts path=$Worktree"
        $killResult = Stop-CodexProcessTree $proc
        if($killResult.Output) { $killResult.Output | Add-Content -LiteralPath $LogPath }
        $code = 124
      } else {
        $code = $proc.ExitCode
      }
      if($proc.HasExited) { $proc.Close() }
      if(Test-Path $runLog){ Get-Content -LiteralPath $runLog | Add-Content -LiteralPath $LogPath }
      if(Test-Path $errFile){ Get-Content -LiteralPath $errFile | Add-Content -LiteralPath $LogPath }
      foreach($path in @($runLog,$errFile)) {
        if(Test-Path -LiteralPath $path) {
          Remove-Item -Force -LiteralPath $path -ErrorAction Stop
        }
      }
      if($code -eq 0) {
        Write-Log "Codex exit=$code mode=$Mode path=$Worktree"
        return 0
      }
      if($attempt -lt $attempts) {
        $delay = [Math]::Min(60, 5 * $attempt)
        Write-Log "Codex retrying after exit=$code delay=${delay}s path=$Worktree"
        Start-Sleep -Seconds $delay
      }
    }
    Write-Log "Codex exhausted retries mode=$Mode path=$Worktree"
    return $code
  } finally {
    foreach($path in $promptFiles | Select-Object -Unique) {
      if(Test-Path -LiteralPath $path) {
        Remove-Item -Force -LiteralPath $path -ErrorAction Stop
      }
    }
  }
}
function Invoke-Verify([string]$Worktree,[string]$Task) {
  $vlog = Join-Path $Reports "$Task-verification.log"
  Push-Location $Worktree
  try {
    "=== $Task verification $(Get-Date -Format o) ===" | Set-Content $vlog -Encoding UTF8
    if(Test-Path 'Cargo.toml') {
             $oldTarget = $env:CARGO_TARGET_DIR
       $oldErrorAction = $ErrorActionPreference
             $env:CARGO_TARGET_DIR = Join-Path $Ops "target-$Task"
       $ErrorActionPreference = 'Continue'
      try {
        cargo fmt --all -- --check 2>&1 | Tee-Object -FilePath $vlog -Append | Out-Null
        if($LASTEXITCODE -ne 0){ return $false }
        cargo test --workspace --offline 2>&1 | Tee-Object -FilePath $vlog -Append | Out-Null
        if($LASTEXITCODE -ne 0){ return $false }
        cargo build --workspace --offline 2>&1 | Tee-Object -FilePath $vlog -Append | Out-Null
        if($LASTEXITCODE -ne 0){ return $false }
      } finally {
         $env:CARGO_TARGET_DIR = $oldTarget
                  $ErrorActionPreference = $oldErrorAction
       }
    }
    git diff --check 2>&1 | Tee-Object -FilePath $vlog -Append | Out-Null
    if($LASTEXITCODE -ne 0){ return $false }
    return $true
  } finally { Pop-Location }
}
function Get-ReviewVerdict([string]$ReviewPath) {
  if(-not (Test-Path -LiteralPath $ReviewPath)) { return $null }
  $verdict = $null
  foreach($line in Get-Content -LiteralPath $ReviewPath) {
    try {
      $event = $line | ConvertFrom-Json -ErrorAction Stop
      if($event.type -eq 'item.completed' -and $event.item.type -in @('agent_message','final_answer')) {
        $text = [string]$event.item.text
        $match = [regex]::Match($text, '(?m)^\s*VERDICT:\s*(PASS|FAIL)\s*$')
        if($match.Success) { $verdict = $match.Groups[1].Value }
      }
    } catch {}
  }
  return $verdict
}
function Invoke-Task($State,$Task) {
  $branch = "auto/$Task"
  $wt = Join-Path $Worktrees $Task
  $base = (git -C $Root rev-parse main).Trim()
  if(Test-Path (Join-Path $wt '.git')) {
    Write-Log "Reusing worktree $wt"
  } else {
    if(git -C $Root show-ref --verify --quiet "refs/heads/$branch") {
      git -C $Root branch -D $branch | Out-Null
    }
    git -C $Root worktree add -B $branch $wt $base | Out-Null
  }
  $State.current_task = $Task
  $State.next_action = "implement:$Task"
  Save-State $State
  $existingHead = (git -C $wt rev-parse HEAD).Trim()
   $existingStatus = git -C $wt status --porcelain
  $reuseExisting = ($existingHead -ne $base -and [string]::IsNullOrWhiteSpace(($existingStatus -join '')))
  if($reuseExisting) {
    Write-Log "Existing committed implementation detected; skip duplicate implementation task=$Task head=$existingHead"
  } else {
    $prompt = Get-Content -LiteralPath (Join-Path $Root "tasks\$Task.md") -Raw -Encoding UTF8
    $implLog = Join-Path $Logs "$Task-implement.log"
    $code = Invoke-Codex $wt $prompt $implLog 'write'
    if($code -ne 0) { Set-TaskState $State $Task 'blocked' "Codex implementation exit $code" | Out-Null; return $false }
  }
  $head = (git -C $wt rev-parse HEAD).Trim()
  $changed = git -C $wt diff --name-only $base $head
  if([string]::IsNullOrWhiteSpace(($changed -join ''))) { Set-TaskState $State $Task 'blocked' 'Codex produced no diff' | Out-Null; return $false }
  $reviewBase = (git -C $Root merge-base main $head).Trim()
  $reviewPrompt = @"
You are the independent reviewer for Maustudio task '$Task'.
Read the task contract at D:\Studio\Maustudio\tasks\$Task.md.
Review the diff from commit $reviewBase to HEAD in this worktree. Do not modify files.
Use static inspection only: do NOT run cargo, rustc, clippy, builds, tests, or any command that writes target files. The controller performs those verification commands separately.
Check scope, correctness, tests present, Rust safety, deterministic behavior, persistence/error semantics, and whether the task is ready to merge.
At the end print exactly one line: VERDICT: PASS or VERDICT: FAIL.
If FAIL, list concrete findings and the smallest required fix.
"@
  $reviewLog = Join-Path $Logs "$Task-review.log"
  $reviewCode = Invoke-Codex $wt $reviewPrompt $reviewLog 'read'
  $verdict = Get-ReviewVerdict $reviewLog
  if($reviewCode -ne 0 -or $verdict -ne 'PASS') {
    $fixPrompt = @"
You are fixing the existing implementation for Maustudio task '$Task'.
Read the task contract at D:\Studio\Maustudio\tasks\$Task.md and the independent review at $reviewLog.
Implement only the smallest fixes required by the review findings. Add regression tests for each fixed behavior. Do not broaden scope, do not spawn agents, and do not remove existing tests. Run formatting, workspace tests, and workspace build offline, inspect the diff, and commit with a clear fix message.
"@
    $fixLog = Join-Path $Logs "$Task-review-fix.log"
    $fixCode = Invoke-Codex $wt $fixPrompt $fixLog 'write'
    if($fixCode -eq 0) {
      $reviewCode = Invoke-Codex $wt $reviewPrompt $reviewLog 'read'
      $verdict = Get-ReviewVerdict $reviewLog
    }
    if($fixCode -ne 0 -or $reviewCode -ne 0 -or $verdict -ne 'PASS') {
      Set-TaskState $State $Task 'blocked' "Independent review verdict=$verdict after bounded fix attempt; see $reviewLog" | Out-Null
      return $false
    }
  }

  if(-not (Invoke-Verify $wt $Task)) {
    Set-TaskState $State $Task 'blocked' "Verification failed; see $Reports\$Task-verification.log" | Out-Null
    return $false
  }
  git -C $Root merge --no-ff --no-edit $branch | Out-Null
  $merged = (git -C $Root rev-parse HEAD).Trim()
  $State.last_commit = $merged
  $State.next_action = 'next-task'
  Set-TaskState $State $Task 'completed' "Review PASS; verification PASS; merged $merged" | Out-Null
  git -C $Root worktree remove --force $wt | Out-Null
  Write-Log "Task completed and merged: $Task commit=$merged"
  return $true
}

if($LibraryOnly) { return }

if(Test-Path $LockPath) {
  try {
    $old = Get-Content $LockPath -Raw | ConvertFrom-Json
    if(Get-Process -Id ([int]$old.pid) -ErrorAction SilentlyContinue) { Write-Log "Another overnight controller is running pid=$($old.pid)"; exit 2 }
  } catch {}
  Remove-Item -Force $LockPath -ErrorAction SilentlyContinue
}
@{pid=$PID; started_at=(Get-Date).ToString('o')} | ConvertTo-Json | Set-Content $LockPath -Encoding UTF8
try {
  $started = Get-Date
  $state = Get-Content $StatePath -Raw -Encoding UTF8 | ConvertFrom-Json
  $state.status = 'running'
  $state.started_at = if($state.started_at){$state.started_at}else{(Get-Date).ToString('o')}
  Save-State $state
  $tasks = @('bootstrap','m0-audio-project','m1-realtime-audio','m2-edit-recovery','m3-midi','m4-mixing','m5-vst3','m6-desktop-ui','m7-release')
  foreach($task in $tasks) {
    if(@($state.completed_tasks) -contains $task) { continue }
    if(((Get-Date)-$started).TotalHours -ge $MaxHours) { Write-Log "Maximum runtime reached"; break }
    Write-Log "Starting task $task"
    if(-not (Invoke-Task $state $task)) { Write-Log "Task blocked; freezing controller: $task"; break }
  }
  $remaining = @($tasks | Where-Object { @($state.completed_tasks) -notcontains $_ })
  if($remaining.Count -eq 0) {
    $state.status = 'formal-candidate-pending-independent-acceptance'
    $state.formal_candidate = $true
    $state.next_action = 'independent-release-acceptance'
  } elseif($state.status -eq 'running') {
    $state.status = 'blocked'
  }
  Save-State $state
  Write-Log "Controller stopped status=$($state.status) completed=$(@($state.completed_tasks).Count) remaining=$($remaining.Count)"
} catch {
  Write-Log "FATAL $($_.Exception.Message)"
  try { $state.status='blocked'; $state.next_action='inspect-controller-error'; Save-State $state } catch {}
  exit 1
} finally {
  Remove-Item -Force $LockPath -ErrorAction SilentlyContinue
}

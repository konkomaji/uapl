# Run only with the repository's synthetic fixtures.
param(
    [ValidateSet('codex','antigravity')][string]$Target = 'codex',
    [string]$Exe = "$PSScriptRoot\..\target\debug\uapl.exe"
)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path -LiteralPath $Exe).Path
$project = (Resolve-Path -LiteralPath "$PSScriptRoot\..\fixtures\project").Path
$work = Join-Path ([IO.Path]::GetTempPath()) ("uapl-demo-" + [guid]::NewGuid().ToString('N'))
$vault = Join-Path $work 'vault'
$dest = Join-Path $work 'workspace'
function Invoke-UaplDemo([int]$Expected, [string[]]$Arguments) {
    $result = & $Exe @Arguments --vault $vault --json
    if ($LASTEXITCODE -ne $Expected) { throw "Unexpected exit $LASTEXITCODE for $($Arguments[0])" }
    return ($result | ConvertFrom-Json)
}
$created = New-Item -ItemType Directory -Path $work
try {
    $null = Invoke-UaplDemo 0 @('init')
    $source = Invoke-UaplDemo 0 @('import','--source','claude-code','--file',"$project\.claude\projects\demo\session.jsonl",'--account','demo','--allow-raw')
    $id = $source.capture.source_id
    $null = Invoke-UaplDemo 0 @('index','--account','demo','--source-id',$id)
    $tips = Invoke-UaplDemo 0 @('branches','--account','demo','--source-id',$id)
    $selection = @('--project',$project,'--target',$Target,'--destination',$dest,'--account','demo','--source-id',$id,'--entry','0','--conversation','0','--tip',$tips.items[0].tip,'--include-handoff')
    $plan = Invoke-UaplDemo 3 (@('migrate','plan','--dry-run') + $selection)
    if ($plan.coverage.compatibility.install_blockers.Count) { throw 'Fixture cannot install' }
    $ticket = @('--plan',$plan.plan)
    $null = Invoke-UaplDemo 0 (@('migrate','stage','--allow-plaintext') + $selection + $ticket)
    $null = Invoke-UaplDemo 0 (@('migrate','validate') + $ticket)
    $null = Invoke-UaplDemo 0 (@('migrate','export','--approve') + $ticket)
    $install = $ticket + @('--destination',$dest)
    $null = Invoke-UaplDemo 0 (@('migrate','install','--approve') + $install)
    $check = Invoke-UaplDemo 0 (@('migrate','check-install') + $install)
    if (!$check.exact_tree -or $check.target -ne $Target -or !$check.launch) { throw 'Invalid handoff' }
    $null = Invoke-UaplDemo 0 (@('migrate','uninstall','--approve') + $install)
    if (Test-Path -LiteralPath $dest) { throw 'Uninstall failed' }
    Write-Output "$Target verified $($check.matched) files and completed undo."
} finally {
    $resolved = (Resolve-Path -LiteralPath $created.FullName).Path
    if ($resolved -eq [IO.Path]::GetFullPath($work) -and $created.Name -match '^uapl-demo-[a-f0-9]{32}$') {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}

param(
    [Parameter(Mandatory)] [string] $Output,
    [string] $Cadex = 'cadex',
    [string] $FreeCADPython
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$source = Join-Path $repo 'examples/xy-stage.json'
$extension = Join-Path $repo 'examples/extend-xy-stage.json'
$executable = (Get-Command $Cadex -CommandType Application).Source
if (Test-Path -LiteralPath $Output) { throw "Choose a new qualification directory: $Output" }
$work = (New-Item -ItemType Directory -Path $Output).FullName
$cornerDir = (New-Item -ItemType Directory -Path (Join-Path $work 'corners')).FullName
$baseline = Join-Path $work 'source.json'
Copy-Item -LiteralPath $source -Destination $baseline
$utf8 = New-Object System.Text.UTF8Encoding($false)

function Write-Report($Path, $Value) {
    [IO.File]::WriteAllText($Path, ($Value | ConvertTo-Json -Depth 90), $utf8)
}
function Invoke-Cadex([string[]] $Arguments, [string] $Report) {
    $raw = & $executable @Arguments
    $code = $LASTEXITCODE
    $result = ($raw -join [Environment]::NewLine) | ConvertFrom-Json
    if ($Report) { Write-Report $Report $result }
    if ($code -ne 0 -or -not $result.ok) { throw "$($Arguments[0]) failed: $($result.error)" }
    return $result.result
}
function Set-Design($Path, $Batch, $Report) {
    $revision = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    Invoke-Cadex @('apply', $Path, $Batch, '--revision', $revision) $Report | Out-Null
}

$pages = @('installation','order_list','y_build','x_bed_layout','x_bed_seats','x_rail_sheet',
    'x_spindle_sheet','y_bed_layout','y_bed_seats','y_rail_sheet','y_spindle_sheet','carrier_sheet','keeper_sheet')
foreach ($stroke in 60, 110) {
    $prefix = Join-Path $work "X$stroke"
    $design = "$prefix.json"
    Copy-Item -LiteralPath $baseline -Destination $design
    if ($stroke -eq 110) { Set-Design $design $extension "$prefix-change.json" }
    Invoke-Cadex @('package', $design, $prefix) "$prefix-package.json" | Out-Null
    $audit = Invoke-Cadex @('verify-package', $prefix, '--manufacturing') "$prefix-audit.json"
    if (-not $audit.passed) { throw "Manufacturing audit failed for X$stroke" }
    $book = @('drawing-book', $design, "$prefix-shop-book.pdf")
    foreach ($page in $pages) { $book += @('--sheet',$page) }
    Invoke-Cadex $book "$prefix-book.json" | Out-Null
    Invoke-Cadex @('capture', $design, 'xy_stage', "$prefix-isometric.png", '--view', 'iso', '--mode', 'edges') | Out-Null
    foreach ($x in 0, $stroke) {
        foreach ($y in 0, 40) {
            $pose = Join-Path $cornerDir "X${stroke}_${x}_${y}"
            Copy-Item -LiteralPath $design -Destination "$pose.json"
            $batch = @(@{op='parameter.set';name='x_position';value=$x},
                       @{op='parameter.set';name='y_position';value=$y})
            Write-Report "$pose-edit.json" $batch
            Set-Design "$pose.json" "$pose-edit.json" "$pose-checks.json"
            Invoke-Cadex @('export', "$pose.json", 'xy_stage', "$pose.step") | Out-Null
        }
    }
}
Invoke-Cadex @('compare', (Join-Path $work 'X60.json'), (Join-Path $work 'X110.json'), '--object', 'xy_stage') (Join-Path $work 'revision-change.json') | Out-Null
$nominalHash = (Get-FileHash -LiteralPath $baseline).Hash
foreach ($case in @(
    @{name='x_position'; value=60.1; diagnostic='outside limits'},
    @{name='nut_length'; value=6; diagnostic='x_thread_near'},
    @{name='guide_seat_depth'; value=5; diagnostic='x_rail_length'}
)) {
    $batchFile = Join-Path $work ("reject-" + $case.name + ".json")
    $edit = @{op='parameter.set'; name=$case.name; value=$case.value}
    [IO.File]::WriteAllText($batchFile, ('[' + ($edit | ConvertTo-Json -Compress) + ']'), $utf8)
    $raw = & $executable apply $baseline $batchFile --preview
    $code = $LASTEXITCODE
    $result = ($raw -join [Environment]::NewLine) | ConvertFrom-Json
    if ($code -eq 0 -or $result.ok -or -not $result.error.Contains($case.diagnostic)) {
        throw "Unexpected result for negative case $($case.name): $raw"
    }
    Write-Report (Join-Path $work ("reject-" + $case.name + "-result.json")) $result
}
if ((Get-FileHash -LiteralPath $baseline).Hash -ne $nominalHash) { throw 'Failed preview altered source' }
if ($FreeCADPython) {
    $reader = Join-Path $PSScriptRoot 'check-xy-stage-step.py'
    $evidence = & $FreeCADPython $reader (Join-Path $work 'X60') (Join-Path $work 'X110') $cornerDir
    if ($LASTEXITCODE -ne 0) { throw 'FreeCAD STEP readback failed' }
    [IO.File]::WriteAllLines((Join-Path $work 'freecad-readback.json'), [string[]] $evidence, $utf8)
}
Write-Output "Qualified both stage packages, two shop books and eight travel corners in $work"
exit 0

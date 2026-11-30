param([string]$OutputDir, [string]$TargetDir)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
if (!$OutputDir) { $OutputDir = Join-Path $repo 'out' }
if (!$TargetDir) {
    $TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repo 'target' }
}
$TargetDir = [IO.Path]::GetFullPath($TargetDir)
$manifest = Join-Path $repo 'Cargo.toml'
$metadata = & cargo metadata --locked --no-deps --format-version 1 --manifest-path $manifest | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed' }
$version = ($metadata.packages | Where-Object name -eq 'cadex').version
$out = [IO.Directory]::CreateDirectory($OutputDir).FullName
$base = "cadex-$version-windows-x86_64"
$archive = Join-Path $out "$base.zip"
if (Test-Path -LiteralPath $archive) { throw "Archive exists: $archive. Choose a new output directory." }
if (Test-Path -LiteralPath (Join-Path $repo '.git')) {
    $sourcePaths = & git -C $repo ls-tree -r --name-only HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Cannot list tracked release files' }
} else {
    # The Cargo source archive carries the same input files without Git metadata.
    $sourcePaths = & cargo package --locked --list --allow-dirty --manifest-path $manifest
    if ($LASTEXITCODE -ne 0) { throw 'Cannot list release files in the source archive' }
}
$sourcePaths = @($sourcePaths -replace '\\','/')
$bundlePaths = $sourcePaths | Where-Object {
    $_ -cmatch '^(LICENSE|README\.md|CHANGELOG\.md|native/README\.md|\.agents/skills/cadex/SKILL\.md|docs/[^/]+\.md|examples/[^/]+\.(json|csv)|tests/fixtures/[^/]+\.step|scripts/(check-[^/]+\.py|qualify-[^/]+\.(py|ps1)))$'
}
& cargo build --locked --release -j 1 --manifest-path $manifest --target-dir $TargetDir
if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }
$stage = [IO.Directory]::CreateDirectory((Join-Path $out ('.stage-'+[Guid]::NewGuid().ToString('N')))).FullName
try {
    $bundle = [IO.Directory]::CreateDirectory((Join-Path $stage $base)).FullName
    Copy-Item -LiteralPath (Join-Path $TargetDir 'release\cadex.exe') -Destination $bundle
    foreach ($path in $bundlePaths) {
        $destination = Join-Path $bundle $path
        [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination)) | Out-Null
        Copy-Item -LiteralPath (Join-Path $repo $path) -Destination $destination
    }
    $notice = [IO.Directory]::CreateDirectory((Join-Path $bundle 'third-party')).FullName
    Copy-Item -LiteralPath (Join-Path $repo 'third-party\atk-mesh-LICENSE.txt') -Destination $notice
    $sdk = if ($env:OCCT_ROOT) { $env:OCCT_ROOT } else {
        (Get-ChildItem -LiteralPath $TargetDir -Directory -Filter 'occt-*windows_msvc_MD' | Select-Object -First 1).FullName
    }
    if (!$sdk) { throw 'Cannot locate installed Open CASCADE notices. Set OCCT_ROOT to the SDK used for this build.' }
    foreach ($name in @('LICENSE_LGPL_21.txt','OCCT_LGPL_EXCEPTION.txt')) {
        Copy-Item -LiteralPath (Join-Path $sdk $name) -Destination $notice
    }
    $graph = & cargo metadata --locked --format-version 1 --manifest-path $manifest | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Dependency inventory failed' }
    $inventory = @($graph.packages | Where-Object { $_.name -ne 'cadex' } | Sort-Object name,version | Select-Object name,version,license,repository)
    [IO.File]::WriteAllText((Join-Path $notice 'cargo-dependencies.json'),(ConvertTo-Json -InputObject $inventory -Depth 3))
    foreach ($package in $graph.packages | Where-Object { $_.name -ne 'cadex' }) {
        $source = [IO.Path]::GetDirectoryName($package.manifest_path)
        $texts = @(Get-ChildItem -LiteralPath $source -File | Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|NOTICE)([._-].*)?$' })
        if ($texts.Count) {
            $dest = [IO.Directory]::CreateDirectory((Join-Path $notice "$($package.name)-$($package.version)")).FullName
            foreach ($text in $texts) { Copy-Item -LiteralPath $text.FullName -Destination $dest }
        }
    }
    $start = @"
CADex $version for x86-64 Windows

Open PowerShell in this directory and run

  .\cadex.exe --help
  .\cadex.exe validate examples\fixture.json
  .\cadex.exe view examples\fixture.json inspection_fixture

The view opens in your browser. Ctrl+C closes the server.
For a 3D image without opening a browser, run

  .\cadex.exe capture examples\gear_train.json train gears.png --mode edges

To generate the fixture's STEP files, drawings and BOMs, run

  .\cadex.exe package examples\fixture.json fixture-package

The executable uses the Microsoft Visual C++ x64 runtime.
Agent instructions are in .agents\skills\cadex\SKILL.md.
"@
    [IO.File]::WriteAllText((Join-Path $bundle 'START-HERE.txt'),$start)
    $sum = (Get-FileHash -LiteralPath (Join-Path $bundle 'cadex.exe')).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText((Join-Path $bundle 'SHA256SUMS'),"$sum  cadex.exe`n")
    $exe = Join-Path $bundle 'cadex.exe'
    & $exe validate (Join-Path $bundle 'examples\plate.json') | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Bundled executable smoke test failed' }
    $modelCheck = Join-Path $stage 'verify-viewer.html'
    & $exe export (Join-Path $bundle 'examples\plate.json') plate $modelCheck | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Bundled interactive model export failed' }
    $viewer = [IO.File]::ReadAllText($modelCheck)
    $script = [IO.File]::ReadAllText((Join-Path $repo 'src\viewer.js'))
    $dimensions = [IO.File]::ReadAllText((Join-Path $repo 'src\viewer-dimensions.js'))
    $section = [IO.File]::ReadAllText((Join-Path $repo 'src\viewer-section.js'))
    $exploded = [IO.File]::ReadAllText((Join-Path $repo 'src\viewer-exploded.js'))
    $motion = [IO.File]::ReadAllText((Join-Path $repo 'src\viewer-motion.js'))
    $template = [IO.File]::ReadAllText((Join-Path $repo 'src\viewer.html'))
    $split = $template.Replace('VIEWER_SCRIPT',$script).Replace('DIMENSION_RENDERER',$dimensions).Replace('SECTION_GEOMETRY',$section).Replace('EXPLODED_RENDERER',$exploded).Replace('MOTION_RENDERER',$motion).Replace('MODEL_NAME','plate') -csplit 'MODEL_DATA',2
    if ($split.Count -ne 2 -or !$viewer.StartsWith($split[0]) -or !$viewer.EndsWith($split[1])) {
        throw 'Bundled executable contains different viewer assets from this source tree'
    }
    $tempZip = Join-Path $stage 'release.zip'
    # Registry source archives may give licence files a Unix-epoch timestamp.
    # ZIP represents years 1980 through 2107. Change only the staged copies.
    foreach ($file in Get-ChildItem -LiteralPath $bundle -Force -File -Recurse) {
        if ($file.LastWriteTime.Year -lt 1980 -or $file.LastWriteTime.Year -gt 2107) {
            $file.LastWriteTimeUtc = [datetime]::new(2000,1,1,0,0,0,[DateTimeKind]::Utc)
        }
    }
    Compress-Archive -LiteralPath $bundle -DestinationPath $tempZip -CompressionLevel Optimal
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $opened = [IO.Compression.ZipFile]::OpenRead($tempZip)
    try {
        $entries = @($opened.Entries | ForEach-Object { $_.FullName.Replace('\','/') })
        foreach ($entry in @('cadex.exe','LICENSE','CHANGELOG.md','START-HERE.txt','native/README.md','.agents/skills/cadex/SKILL.md','examples/fixture.json','examples/drill-inspection.json','examples/drill-inspection-synthetic-A.csv','docs/first-article.md','scripts/qualify-first-article.py','docs/step.md','docs/viewer.md','tests/fixtures/freecad-nested.step','third-party/LICENSE_LGPL_21.txt','third-party/OCCT_LGPL_EXCEPTION.txt','third-party/atk-mesh-LICENSE.txt')) {
            if ($entries -cnotcontains "$base/$entry") { throw "Release archive missing $entry" }
        }
    } finally { $opened.Dispose() }
    [IO.File]::Move($tempZip,$archive)
    [pscustomobject]@{Archive=$archive;SHA256=(Get-FileHash -LiteralPath $archive).Hash.ToLowerInvariant();Version=$version}
} finally {
    $verified = (Resolve-Path -LiteralPath $stage).Path
    if ([IO.Path]::GetDirectoryName($verified) -eq $out -and [IO.Path]::GetFileName($verified) -match '^\.stage-[0-9a-f]{32}$') {
        [IO.Directory]::Delete($verified,$true)
    }
}

# Offline rehearsal. The working repository, its remotes and the GitHub account stay untouched.
[CmdletBinding()]
param([string]$Executable = (Join-Path $PSScriptRoot '..\File Xplorer.exe'))
$ErrorActionPreference = 'Stop'
$project = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$root = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$scratch = Join-Path $root ("xplorer-publish-" + [guid]::NewGuid().ToString('N'))
$source = Join-Path $scratch 'File Xplorer'
$remote = Join-Path $scratch 'origin.git'
$noHooks = Join-Path $scratch 'empty-hooks'

function Invoke-FixtureGit {
    & git -C $source -c "core.hooksPath=$noHooks" -c core.autocrlf=false -c protocol.allow=never -c protocol.file.allow=always -c commit.gpgSign=false -c tag.gpgSign=false @args
    if ($LASTEXITCODE) { throw "Git failed during $($args[0])" }
}

function Assert-ReleaseBinary([string]$Path) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        if ($reader.ReadUInt16() -ne 0x5A4D) { throw 'Missing DOS header' }
        $reader.BaseStream.Position = 0x3c
        $reader.BaseStream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550) { throw 'Missing PE signature' }
        if ($reader.ReadUInt16() -ne 0x8664) { throw 'Expected an x64 executable' }
        $reader.BaseStream.Position += 18
        if ($reader.ReadUInt16() -ne 0x20b) { throw 'Expected PE32+' }
        $reader.BaseStream.Position += 66
        if ($reader.ReadUInt16() -ne 2) { throw 'Expected a Windows GUI executable' }
    } finally { $reader.Dispose() }
}

Assert-ReleaseBinary (Resolve-Path -LiteralPath $Executable).Path
Write-Output 'PASS  Windows x64 GUI release binary'
$tracked = git -C $project ls-files -- '.build' 'target' '*.exe'
if ($LASTEXITCODE -or $tracked) { throw "Check tracked build files in the project $tracked" }
New-Item -ItemType Directory -Path $scratch | Out-Null
try {
    New-Item -ItemType Directory -Path $source,$noHooks | Out-Null
    $files = @('.gitignore','Cargo.toml','Cargo.lock','README.md','build.ps1','build.rs','assets/icon.rc','assets/xplorer.ico','assets/xplorer.png','tests/sample.mp4','.github/workflows/windows.yml')
    foreach ($folder in 'src','assets','tests') {
        $files += Get-ChildItem -LiteralPath (Join-Path $project $folder) -File |
            Where-Object Extension -In '.rs','.ps1' | ForEach-Object { "$folder/$($_.Name)" }
    }
    foreach ($name in $files) {
        $dest = Join-Path $source $name
        [IO.Directory]::CreateDirectory((Split-Path $dest)) | Out-Null
        Copy-Item -LiteralPath (Join-Path $project $name) -Destination $dest
    }
    foreach ($ignored in '.build/cargo/example','target/release/xplorer.exe','File Xplorer.exe') {
        $path = Join-Path $source $ignored
        [IO.Directory]::CreateDirectory((Split-Path $path)) | Out-Null
        Set-Content -LiteralPath $path -Value 'This must never be committed'
    }
    Invoke-FixtureGit init -q -b main
    Invoke-FixtureGit add .
    Invoke-FixtureGit -c user.name=Fixture -c user.email=fixture@example.invalid commit -q -m 'Initial release of File Xplorer'
    $actual = Invoke-FixtureGit ls-tree -r --name-only HEAD
    $diff = Compare-Object $files $actual
    if ($diff) { throw "Unexpected or missing source files: $($diff.InputObject)" }
    Write-Output 'PASS  Source commit includes project files and excludes binaries and build directories'

    $version = (Select-String -LiteralPath (Join-Path $source 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
    $tag = "v$version"
    Invoke-FixtureGit init -q --bare -b main $remote
    Invoke-FixtureGit remote add origin $remote
    Invoke-FixtureGit tag $tag
    Invoke-FixtureGit push -q origin main "refs/tags/$tag"
    $commit = Invoke-FixtureGit rev-parse HEAD
    foreach ($ref in 'refs/heads/main',"refs/tags/$tag") {
        if ((Invoke-FixtureGit --git-dir=$remote rev-parse $ref) -ne $commit) { throw "Incorrect remote $ref" }
    }
    Write-Output "PASS  Local main branch and $tag point to the same release commit"
} finally {
    $resolved = (Resolve-Path -LiteralPath $scratch).Path
    if ($resolved -eq $scratch -and (Split-Path $resolved -Leaf) -match '^xplorer-publish-[a-f0-9]{32}$') {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}

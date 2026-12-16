param([switch]$TestOnly)
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
if (Test-Path .build/rustup) {
    $env:CARGO_HOME = "$PWD\.build\cargo"
    $env:RUSTUP_HOME = "$PWD\.build\rustup"
    $rust = "$env:RUSTUP_HOME\toolchains\stable-x86_64-pc-windows-gnu"
    $native = "x86_64-pc-windows-gnu"
    $lib = ".build/rustup/toolchains/stable-$native/lib/rustlib/$native/lib/self-contained"
    $env:Path = "$PWD\.build\llvm-mingw-20250613-ucrt-x86_64\bin;$rust\bin;$env:CARGO_HOME\bin;$env:Path"
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "$rust\lib\rustlib\$native\bin\self-contained\x86_64-w64-mingw32-gcc.exe"
    $test = cargo rustc --release --locked --tests --message-format=json-render-diagnostics -- -C linker=x86_64-w64-mingw32-clang.exe -L "native=$lib" -C link-arg=-nostartfiles -C "link-arg=$lib/crt2.o" | ConvertFrom-Json | Where-Object { $_.profile.test -and $_.executable }
    if ($LASTEXITCODE) {exit $LASTEXITCODE}
    if (!$test.executable) { throw 'Cargo did not produce a test executable.' }
    & $test.executable
    if ($LASTEXITCODE) {exit $LASTEXITCODE}
    if ($TestOnly) { return }
    # Match LLVM's import library format while retaining the Rust GNU runtime.
    cargo rustc --release --locked -- -C linker=x86_64-w64-mingw32-clang.exe -L "native=$lib" -C link-arg=-nostartfiles -C "link-arg=$lib/crt2.o"
} else {
    cargo test --release --locked
    if ($LASTEXITCODE) {exit $LASTEXITCODE}
    if ($TestOnly) { return }
    cargo build --release --locked
}
if ($LASTEXITCODE) {exit $LASTEXITCODE}
Copy-Item target/release/xplorer.exe 'File Xplorer.exe'


$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
if (Test-Path .tools/bin/cargo.exe) {
    $env:PATH="$PSScriptRoot\.tools\bin;$PSScriptRoot\.tools\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;$env:PATH"
    $env:CARGO_HOME="$PSScriptRoot\.tools\cargo"
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="x86_64-w64-mingw32-gcc.exe"
}
cargo test --release --locked
if ($LASTEXITCODE) { exit $LASTEXITCODE }
cargo build --release --locked
if ($LASTEXITCODE) { exit $LASTEXITCODE }
Copy-Item target/release/FlipKey.exe .

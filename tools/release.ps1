# Compila L4D2MM.exe para publicar.
# Igual que `cargo build --release -p l4d2mm-gui`, pero cambia las rutas de tu PC que Rust guarda dentro
# del .exe (para los mensajes de error) por nombres genéricos: así no se publica tu usuario de Windows
# ni dónde tienes el proyecto.
# Uso (desde la carpeta del proyecto):  .\tools\release.ps1

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $HOME '.rustup' }

# RUSTFLAGS reemplaza a los de .cargo/config.toml, por eso se repite crt-static.
$env:RUSTFLAGS = @(
    '-C', 'target-feature=+crt-static',
    "--remap-path-prefix=$cargoHome=cargo",
    "--remap-path-prefix=$rustupHome=rustup",
    "--remap-path-prefix=$root=l4d2mm"
) -join ' '

Push-Location $root
try {
    cargo build --release -p l4d2mm-gui
    if ($LASTEXITCODE -ne 0) { throw 'La compilación falló.' }
    $exe = Join-Path $root 'target\release\L4D2MM.exe'
    $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($exe))
    foreach ($p in @($HOME, $root)) {
        if ($text.Contains($p)) { throw "El .exe todavía contiene la ruta $p" }
    }
    Write-Host "Listo: $exe ($([math]::Round((Get-Item $exe).Length / 1MB, 1)) MB, sin rutas de esta PC)"
} finally {
    Pop-Location
    Remove-Item Env:RUSTFLAGS
}

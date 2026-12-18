<#
Compila Vantel y arma Vantel-Setup.exe. Es el mismo proceso en el PC del autor y en GitHub Actions.

  installer\compilar.ps1                        app + instalador + informe
  installer\compilar.ps1 -Solo app              solo vantel.exe
  installer\compilar.ps1 -Solo instalador -Exe firmado\exe\vantel.exe
  installer\compilar.ps1 -Solo informe          SHA-256, firmas y analisis de lo que haya en la salida

Deja en la carpeta de salida: vantel.exe, Vantel-Setup.exe, SHA256SUMS.txt e INFORME.txt.
Con el mismo codigo, la misma version de Rust y la misma de Inno Setup, vantel.exe sale identico.
#>
param(
  [ValidateSet('todo', 'app', 'instalador', 'informe')][string]$Solo = 'todo',
  [string]$Exe = '',
  [string]$Salida = '',
  [string]$Target = ''
)
$ErrorActionPreference = 'Stop'
$raiz = Split-Path $PSScriptRoot
if (-not $Salida) { $Salida = Join-Path $raiz 'salida\release' }
if (-not $Target) { $Target = Join-Path $raiz 'target\publicar' }
New-Item -ItemType Directory -Force $Salida | Out-Null
$Salida = (Resolve-Path $Salida).Path
$version = (Select-String -Path (Join-Path $raiz 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$rust = '1.100.0'
$inno = '6.7.0'

function Compilar-App {
  $hay = (rustc --version) -split ' ' | Select-Object -Index 1
  if ($hay -ne $rust) { Write-Warning "Las releases se compilan con Rust $rust y aqui hay ${hay}: el exe no sera identico." }
  # Las rutas de este equipo (y el nombre de usuario) no quedan dentro del exe.
  $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
  $antes = $env:CARGO_ENCODED_RUSTFLAGS
  $env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$raiz=vantel", "--remap-path-prefix=$Target=target") -join [char]0x1f
  # Lo mismo para las dependencias en C (aws-lc): su compilador recorta esa carpeta de __FILE__.
  $clAntes = $env:CL
  $env:CL = "`"/d1trimfile:$(Split-Path $cargoHome)\\`" $clAntes".Trim()
  try {
    Push-Location $raiz
    cargo build --release --locked --target-dir $Target
    if ($LASTEXITCODE -ne 0) { throw 'cargo build fallo' }
  } finally {
    Pop-Location
    $env:CARGO_ENCODED_RUSTFLAGS = $antes
    $env:CL = $clAntes
  }
  Copy-Item (Join-Path $Target 'release\vantel.exe') (Join-Path $Salida 'vantel.exe') -Force
}

function Armar-Instalador([string]$exe) {
  # VANTEL_ISCC: una copia concreta de ISCC.exe (la usa GitHub Actions).
  $iscc = @($env:VANTEL_ISCC, "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
  if (-not $iscc) { throw "Falta Inno Setup $inno (https://jrsoftware.org/isdl.php)" }
  # El motor de PDF va con su SHA-256 fijo: si no calza, no se arma nada.
  $dll = Join-Path $raiz 'vendor\pdfium\pdfium.dll'
  $esperado = (Get-Content (Join-Path $raiz 'vendor\pdfium\SHA256') -Raw).Trim().Split(' ')[0]
  if (-not (Test-Path $dll)) { throw 'Falta vendor\pdfium\pdfium.dll (ver vendor\pdfium\VERSION)' }
  if ((Get-FileHash $dll -Algorithm SHA256).Hash -ne $esperado) { throw 'vendor\pdfium\pdfium.dll no es la version esperada' }
  $exe = (Resolve-Path $exe).Path
  $v = (Get-Item $exe).VersionInfo.ProductVersion
  if ($v -ne $version) { throw "vantel.exe es la $v y Cargo.toml dice $version" }
  & $iscc /Qp "/DAppVersion=$version" "/DExeOrigen=$exe" "/O$Salida" (Join-Path $PSScriptRoot 'vantel.iss')
  if ($LASTEXITCODE -ne 0) { throw 'ISCC fallo' }
}

function Hacer-Informe {
  $archivos = Get-ChildItem $Salida -File | Where-Object { $_.Name -in 'vantel.exe', 'Vantel-Setup.exe' }
  if (-not $archivos) { throw "No hay nada que revisar en $Salida" }
  $sumas = $archivos | ForEach-Object { '{0}  {1}' -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name }
  [IO.File]::WriteAllText((Join-Path $Salida 'SHA256SUMS.txt'), ($sumas -join "`n") + "`n")
  $def = Get-ChildItem "$env:ProgramData\Microsoft\Windows Defender\Platform\*\MpCmdRun.exe", "$env:ProgramFiles\Windows Defender\MpCmdRun.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
  $mal = $false
  $lineas = foreach ($a in $archivos) {
    $f = Get-AuthenticodeSignature $a.FullName
    "$($a.Name)  $($a.Length) bytes  version $($a.VersionInfo.ProductVersion.Trim())"
    "  SHA-256       $((Get-FileHash $a.FullName).Hash.ToLower())"
    "  Authenticode  $($f.Status)$(if ($f.SignerCertificate) { ' - ' + $f.SignerCertificate.Subject })"
    if ($def) {
      # Solo mira: -DisableRemediation no borra ni pone nada en cuarentena.
      & $def.FullName -Scan -ScanType 3 -File $a.FullName -DisableRemediation | Out-String -OutVariable dice | Out-Null
      # El codigo 2 es tanto "encontre algo" como "no pude analizar"; el segundo trae el error en el texto.
      $codigo = $LASTEXITCODE
      $r = if ($codigo -eq 0) { 'sin detecciones' } elseif ($codigo -eq 2 -and "$dice" -notmatch 'Failed with hr') { $mal = $true; 'DETECTADO' } else { "no se pudo analizar (codigo $codigo)" }
      "  Defender      $r"
    } else { '  Defender      no disponible en este equipo' }
  }
  [IO.File]::WriteAllText((Join-Path $Salida 'INFORME.txt'), ($lineas -join "`r`n") + "`r`n")
  $lineas
  if ($mal) { throw 'Windows Defender detecto algo: no publicar hasta revisarlo.' }
}

if ($Solo -in 'todo', 'app') { Compilar-App }
if ($Solo -in 'todo', 'instalador') { Armar-Instalador $(if ($Exe) { $Exe } else { Join-Path $Salida 'vantel.exe' }) }
if ($Solo -in 'todo', 'informe') { Hacer-Informe }

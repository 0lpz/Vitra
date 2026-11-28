# Teste do app instalado: instala pelo instalador, abre o Vitra e confere que ele funciona.
$ErrorActionPreference = "Stop"

$setup = Get-ChildItem "target/release/bundle/nsis/*.exe" | Select-Object -First 1
if (-not $setup) { throw "instalador não encontrado" }
Write-Host "Instalando $($setup.Name) em modo silencioso…"
Start-Process $setup.FullName -ArgumentList "/S" -Wait

$exe = @(
  (Join-Path $env:LOCALAPPDATA "Vitra\vitra.exe"),
  (Join-Path $env:LOCALAPPDATA "Programs\Vitra\vitra.exe")
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $exe) {
  $exe = (Get-ChildItem $env:LOCALAPPDATA -Recurse -Filter "vitra.exe" -ErrorAction SilentlyContinue | Select-Object -First 1).FullName
}
if (-not $exe) { throw "vitra.exe não foi instalado" }
Write-Host "Instalado em $exe"

$log = Join-Path $env:RUNNER_TEMP "vitra-smoke.txt"
Remove-Item $log -ErrorAction SilentlyContinue
$env:VITRA_SMOKE_FILE = $log

$app = Start-Process $exe -PassThru
$deadline = (Get-Date).AddSeconds(90)
do {
  Start-Sleep -Seconds 2
  $text = if (Test-Path $log) { Get-Content $log -Raw } else { "" }
  $ok = ($text -match "ready:quick") -and ($text -match "ready:panel") -and ($text -match "apps:\d+")
} until ($ok -or $app.HasExited -or (Get-Date) -gt $deadline)

Write-Host "---- diário do Vitra ----"
if (Test-Path $log) { Get-Content $log }
Write-Host "-------------------------"

if ($app.HasExited) { throw "o Vitra fechou sozinho (código $($app.ExitCode))" }
if (-not ($text -match "ready:quick")) { throw "a janela do pop-up não carregou" }
if (-not ($text -match "ready:panel")) { throw "a janela do painel não carregou" }
if (-not ($text -match "apps:(\d+)") -or [int]$Matches[1] -lt 1) { throw "nenhum programa encontrado" }
Write-Host "✔ janelas carregaram e $($Matches[1]) programas foram encontrados"

$run = Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -ErrorAction SilentlyContinue
if (-not ($run.PSObject.Properties.Name -match "Vitra")) { throw "o Vitra não se registrou para abrir com o Windows" }
Write-Host "✔ registrado para abrir com o Windows"

$second = Start-Process $exe -PassThru
Start-Sleep -Seconds 10
if (-not $second.HasExited) { throw "uma segunda cópia do Vitra ficou aberta" }
if ($app.HasExited) { throw "a primeira cópia fechou quando a segunda foi aberta" }
Write-Host "✔ instância única funciona"

Stop-Process -Id $app.Id -Force

$dir = Split-Path $exe
foreach ($f in @("Everything64.dll", "Everything-SDK-LICENSE.txt")) {
  if (-not (Test-Path (Join-Path $dir $f))) { throw "$f não foi instalado junto com o Vitra" }
}
Write-Host "✔ DLL e licença do Everything instaladas"
Write-Host "---- Everything-SDK-LICENSE.txt ----"
Get-Content (Join-Path $dir "Everything-SDK-LICENSE.txt")
Write-Host "------------------------------------"
Write-Host "✔ teste do app instalado passou"

# ---------------------------------------------------------------------------
# O pop-up é desenhado de verdade? Tira uma foto da tela com o pop-up aberto e
# procura pixels da cor de destaque do Vitra (#9b82ff). Pop-up cinza/vazio = nenhum.
# Repete para cada efeito de vidro, para descobrir qual deles não desenha.
# ---------------------------------------------------------------------------
Add-Type -AssemblyName System.Windows.Forms, System.Drawing

function Get-AccentPixels($path) {
  $bmp = [System.Drawing.Bitmap]::FromFile($path)
  $n = 0
  for ($y = 0; $y -lt $bmp.Height; $y += 2) {
    for ($x = 0; $x -lt $bmp.Width; $x += 2) {
      $c = $bmp.GetPixel($x, $y)
      if ([math]::Abs($c.R - 155) -le 14 -and [math]::Abs($c.G - 130) -le 14 -and [math]::Abs($c.B - 255) -le 14) { $n++ }
    }
  }
  $bmp.Dispose()
  return $n
}

function Test-PopupRenders($mode) {
  Get-Process vitra -ErrorAction SilentlyContinue | Stop-Process -Force
  Start-Sleep -Seconds 2
  $cfg = Join-Path $env:APPDATA "Vitra"
  New-Item -ItemType Directory -Force $cfg | Out-Null
  "{`"glass`":`"$mode`"}" | Set-Content (Join-Path $cfg "settings.json") -Encoding utf8
  $diary = Join-Path $env:RUNNER_TEMP "vitra-render-$mode.txt"
  Remove-Item $diary -ErrorAction SilentlyContinue
  $env:VITRA_SMOKE_FILE = $diary
  $first = Start-Process $exe -PassThru
  $deadline = (Get-Date).AddSeconds(60)
  do { Start-Sleep -Seconds 1; $t = if (Test-Path $diary) { Get-Content $diary -Raw } else { "" } } until (($t -match "ready:quick") -or (Get-Date) -gt $deadline)
  Start-Sleep -Seconds 2
  # Abrir uma segunda cópia manda o app já aberto mostrar o pop-up.
  $second = Start-Process $exe -PassThru
  $second | Wait-Process -Timeout 20 -ErrorAction SilentlyContinue
  Start-Sleep -Seconds 3
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
  $png = Join-Path $env:RUNNER_TEMP "popup-$mode.png"
  $bmp.Save($png, [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose()
  $n = Get-AccentPixels $png
  Get-Process vitra -ErrorAction SilentlyContinue | Stop-Process -Force
  return $n
}

$results = @{}
foreach ($mode in @("none", "acrylic", "mica")) {
  $n = Test-PopupRenders $mode
  $results[$mode] = $n
  Write-Host "RENDER $mode -> $n pixels da cor de destaque"
}
Write-Host "RESUMO: " + (($results.GetEnumerator() | Sort-Object Name | ForEach-Object { "$($_.Name)=" + $(if ($_.Value -ge 30) { "desenha" } else { "VAZIO" }) }) -join "  ")

$logFile = Join-Path $env:LOCALAPPDATA "Vitra\vitra.log"
Write-Host "---- vitra.log ----"
if (Test-Path $logFile) { Get-Content $logFile -Tail 60 } else { Write-Host "(sem registro)" }
Write-Host "-------------------"

# "none" é o mínimo: se nem ele desenha, o app está quebrado.
if ($results["none"] -lt 30) { throw "o pop-up não desenha nem sem efeito de vidro" }
foreach ($m in @("acrylic", "mica")) {
  if ($results[$m] -lt 30) { Write-Host "::warning::o efeito de vidro '$m' deixa o pop-up vazio neste Windows" }
}

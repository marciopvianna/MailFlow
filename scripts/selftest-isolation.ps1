<#
.SYNOPSIS
  Autoteste do visualizador isolado no WebView2 real (Windows).

.DESCRIPTION
  Roda o executável uma vez por modo, cada uma com um perfil temporário e sem dados:
    1. isolation          produção (sandbox + CSP + WebView sem rede): ZERO
                          conexões ao espião local e ZERO chamadas IPC.
    2. isolation-layers   só sandbox + CSP: ZERO requisições e ZERO IPC; as
                          pré-conexões sem pedido são reportadas (resíduo conhecido).
    3. isolation-control  sem nenhuma camada: o espião PRECISA receber
                          requisições (prova que o detector funciona).
  Resultado em JSON no stdout e em <perfil>\logs\selftest-*.json.
  Requer sessão de desktop (a janela abre por alguns segundos).

.EXAMPLE
  pnpm build; .\scripts\selftest-isolation.ps1
#>
param(
  [string]$Exe = (Join-Path $PSScriptRoot '..\target\release\mailflow-desktop.exe'),
  [string[]]$Modes = @('isolation', 'isolation-layers', 'isolation-control'),
  # Diagnóstico: fixture alternativa (o padrão é a embutida no executável).
  [string]$Fixture = ''
)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
$failed = 0

if ($Fixture) { $env:MAILFLOW_SELFTEST_FIXTURE = (Resolve-Path $Fixture).Path }
foreach ($mode in $Modes) {
  $dir = Join-Path $env:LOCALAPPDATA ("MailFlow-dev\selftest-" + [guid]::NewGuid())
  $env:MAILFLOW_DATA_DIR = $dir
  $env:MAILFLOW_NO_SEED = '1'
  $env:MAILFLOW_SELFTEST = $mode
  try {
    $p = Start-Process $Exe -PassThru
    if (-not $p.WaitForExit(40000)) {
      Stop-Process -Id $p.Id -Force
      Write-Host "[$mode] FALHOU: o app não encerrou em 40 s"
      $failed++
      continue
    }
    $file = Join-Path $dir ("logs\selftest-$mode.json")
    $json = if (Test-Path $file) { Get-Content $file -Raw | ConvertFrom-Json } else { $null }
    $ok = ($p.ExitCode -eq 0) -and $json -and $json.passed
    $hits = if ($json) { ($json.hits -join ', ') } else { '-' }
    Write-Host ("[{0}] {1} | código {2} | requisições {3} | pré-conexões {4} | IPC {5} | frame carregou {6} | caminhos: {7}" -f `
        $mode, $(if ($ok) { 'PASSOU' } else { 'FALHOU' }), $p.ExitCode, $json.requests, $json.preconnects, $json.canary_calls, $json.frame_loaded, $hits)
    if (-not $ok) { $failed++ }
  } finally {
    Remove-Item Env:MAILFLOW_DATA_DIR, Env:MAILFLOW_NO_SEED, Env:MAILFLOW_SELFTEST -ErrorAction SilentlyContinue
    Start-Sleep 1
    Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
  }
}
Remove-Item Env:MAILFLOW_SELFTEST_FIXTURE -ErrorAction SilentlyContinue
if ($failed) { Write-Host "$failed modo(s) falharam"; exit 1 }
Write-Host 'Isolamento confirmado.'

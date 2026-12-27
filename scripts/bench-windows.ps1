<#
.SYNOPSIS
  Benchmark de memória, início e CPU do MailFlow desktop no Windows (Fase 0).

.DESCRIPTION
  Abre o executável release com MAILFLOW_BENCH=1. O app executa um roteiro fixo
  (rolar a lista, abrir a conversa de 500 mensagens e carregá-la inteira, buscar,
  ampliar a Agenda, ficar ocioso 30 s) e grava marcas em <dados>\bench-marks.log.
  Este script amostra a ÁRVORE INTEIRA de processos (app + msedgewebview2 filhos)
  a cada ~500 ms e soma o working set privado (Working Set - Private) de todos.

  Cenários:
    empty      banco vazio (MAILFLOW_NO_SEED=1), "sem contas"
    small      1 conta, 1.000 mensagens
    standard   3 contas, 50.000 mensagens (roteiro completo)
    large      3 contas, 100.000 mensagens (roteiro completo, foco em busca)

  O primeiro lançamento de cada cenário gera os dados sintéticos e NÃO entra
  nas medições; as execuções medidas reutilizam o banco (início "quente":
  o cache de arquivos do Windows não é esvaziado, pois isso exige reiniciar).

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\bench-windows.ps1 -Runs 3
#>
[CmdletBinding()]
param(
  [string]$Exe = '',
  [ValidateSet('empty', 'small', 'standard', 'large')]
  [string[]]$Scenario = @('empty', 'small', 'standard', 'large'),
  [int]$Runs = 3,
  [int]$SampleMs = 500,
  [int]$TimeoutSec = 180,
  [string]$OutDir = '',
  # Argumentos extras do WebView2, só para comparar opções (ex.: --disable-gpu).
  [string]$BrowserArgs = '',
  # Limita o app a N núcleos lógicos, para simular um computador fraco (0 = todos).
  [int]$LimitCores = 0,
  [switch]$Maximize
)

$ErrorActionPreference = 'Stop'
# Números com ponto decimal no CSV, independente do idioma do Windows.
[Threading.Thread]::CurrentThread.CurrentCulture = [Globalization.CultureInfo]::InvariantCulture
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
if (-not $Exe) { $Exe = Join-Path $root '..\target\release\mailflow-desktop.exe' }
if (-not $OutDir) { $OutDir = Join-Path $root '..\benchmarks\results' }
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory -Force $OutDir | Out-Null
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$samplesCsv = Join-Path $OutDir "windows-$stamp-samples.csv"
$summaryCsv = Join-Path $OutDir "windows-$stamp-summary.csv"
$cores = [Environment]::ProcessorCount
if ($Maximize) { Add-Type -Namespace Bench -Name Win -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(System.IntPtr h, int n);' }

$config = @{
  empty    = @{ NoSeed = $true;  Accounts = 3; Messages = 0 }
  small    = @{ NoSeed = $false; Accounts = 1; Messages = 1000 }
  standard = @{ NoSeed = $false; Accounts = 3; Messages = 50000 }
  large    = @{ NoSeed = $false; Accounts = 3; Messages = 100000 }
}

# Tipo de cada processo do WebView2 (renderer, gpu-process, utility...).
$procType = @{}
function Get-Tree([int]$rootId) {
  $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name, CommandLine
  $ids = [System.Collections.Generic.HashSet[int]]::new()
  [void]$ids.Add($rootId)
  $grew = $true
  while ($grew) {
    $grew = $false
    foreach ($p in $all) {
      if ($ids.Contains([int]$p.ParentProcessId) -and -not $ids.Contains([int]$p.ProcessId)) {
        [void]$ids.Add([int]$p.ProcessId); $grew = $true
      }
    }
  }
  foreach ($p in $all) {
    if (-not $ids.Contains([int]$p.ProcessId)) { continue }
    $t = 'navegador'
    if ($p.Name -like 'mailflow*') { $t = 'mailflow' }
    elseif ($p.CommandLine -match '--type=([a-z-]+)') { $t = $Matches[1] }
    $script:procType[[int]$p.ProcessId] = $t
    if ($BrowserArgs -and $t -eq 'navegador' -and $p.CommandLine -notlike "*$BrowserArgs*") { throw 'O WebView2 não recebeu os argumentos extras.' }
  }
  return , @($ids)
}

function Get-Sample([int[]]$ids) {
  $filter = ($ids | ForEach-Object { "IDProcess=$_" }) -join ' OR '
  $perf = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter $filter -Property IDProcess, WorkingSetPrivate, PrivateBytes
  $ws = 0L; $priv = 0L; $by = @{}
  foreach ($p in $perf) {
    $ws += [int64]$p.WorkingSetPrivate; $priv += [int64]$p.PrivateBytes
    $by[[string]$procType[[int]$p.IDProcess]] += [int64]$p.WorkingSetPrivate
  }
  $cpu = 0.0
  foreach ($id in $ids) {
    $gp = Get-Process -Id $id -ErrorAction SilentlyContinue
    if ($gp) { $cpu += $gp.TotalProcessorTime.TotalMilliseconds }
  }
  [pscustomobject]@{ Ws = $ws; Priv = $priv; Cpu = $cpu; Count = @($perf).Count; By = $by }
}

function Read-Marks([string]$file) {
  $m = @{}
  if (Test-Path $file) {
    foreach ($line in Get-Content $file) {
      $f = $line -split "`t"
      if ($f.Count -ge 3) { $m[$f[0]] = @{ Ms = [double]$f[1]; Unix = [int64]$f[2] } }
    }
  }
  return $m
}

function Get-Median([double[]]$v) {
  if (-not $v -or $v.Count -eq 0) { return [double]::NaN }
  $s = $v | Sort-Object
  return $s[[math]::Floor($s.Count / 2)]
}

function Invoke-Run([string]$name, [hashtable]$cfg, [string]$dataDir, [int]$run, [bool]$measure) {
  $marksFile = Join-Path $dataDir 'bench-marks.log'
  Remove-Item $marksFile -ErrorAction SilentlyContinue
  $env:MAILFLOW_DATA_DIR = $dataDir
  $env:MAILFLOW_BENCH = '1'
  $env:MAILFLOW_SEED_ACCOUNTS = "$($cfg.Accounts)"
  $env:MAILFLOW_SEED_MESSAGES = "$($cfg.Messages)"
  if ($cfg.NoSeed) { $env:MAILFLOW_NO_SEED = '1' } else { Remove-Item Env:MAILFLOW_NO_SEED -ErrorAction SilentlyContinue }

  if ($BrowserArgs) { $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $BrowserArgs }

  $launchUnix = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
  $proc = Start-Process -FilePath $Exe -PassThru
  # Os processos do WebView2 nascem depois e herdam o limite.
  if ($LimitCores -gt 0) { $proc.ProcessorAffinity = [IntPtr][int64]([math]::Pow(2, $LimitCores) - 1) }
  $maximized = -not $Maximize
  $samples = New-Object System.Collections.Generic.List[object]
  $tree = @($proc.Id); $lastTree = [DateTime]::MinValue
  $deadline = (Get-Date).AddSeconds($TimeoutSec)
  $marks = @{}
  try {
    while (-not $proc.HasExited -and (Get-Date) -lt $deadline) {
      if (((Get-Date) - $lastTree).TotalSeconds -ge 2) { $tree = Get-Tree $proc.Id; $lastTree = Get-Date }
      $s = Get-Sample $tree
      $now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
      $samples.Add([pscustomobject]@{ Unix = $now; Ws = $s.Ws; Priv = $s.Priv; Cpu = $s.Cpu; Count = $s.Count; By = $s.By })
      $marks = Read-Marks $marksFile
      if (-not $maximized -and $marks.ContainsKey('ui_ready')) {
        $proc.Refresh(); [void][Bench.Win]::ShowWindow($proc.MainWindowHandle, 3); $maximized = $true
      }
      if ($marks.ContainsKey('done')) { break }
      Start-Sleep -Milliseconds $SampleMs
    }
  } finally {
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
    Start-Sleep -Milliseconds 800
  }
  if (-not $marks.ContainsKey('done')) { throw "Cenário $name, execução ${run}: o roteiro não terminou em $TimeoutSec s. Marcas: $($marks.Keys -join ', ')" }
  if (-not $measure) { return $null }

  # Fase de cada amostra = última marca anterior a ela.
  $order = 'ui_ready', 'list_scrolled', 'conv_opened', 'conv_fully_loaded', 'search_done', 'agenda_wide', 'idle_start', 'idle_end', 'done'
  # Cada trecho leva o nome da marca que o abriu; o app segura 1,5 s após cada marca.
  $phaseName = @{ ui_ready = 'navegação'; list_scrolled = 'lista rolada'; conv_opened = 'conversa aberta'; conv_fully_loaded = 'conversa inteira'; search_done = 'busca'; agenda_wide = 'agenda'; idle_start = 'ocioso'; idle_end = 'fluidez'; done = 'fim' }
  foreach ($s in $samples) {
    $ph = 'início'
    foreach ($k in $order) { if ($marks.ContainsKey($k) -and $s.Unix -ge $marks[$k].Unix) { $ph = $phaseName[$k] } }
    $s | Add-Member Phase $ph
    $line = '{0},{1},{2},{3},{4:F1},{5:F1},{6}' -f $name, $run, ($s.Unix - $launchUnix), $ph, ($s.Ws / 1MB), ($s.Priv / 1MB), $s.Count
    Add-Content -Path $samplesCsv -Value $line -Encoding utf8
  }

  $idleFrom = $marks['idle_start'].Unix + 10000
  $idle = @($samples | Where-Object { $_.Unix -ge $idleFrom -and $_.Unix -le $marks['idle_end'].Unix })
  $idleBy = { param($t) [math]::Round((Get-Median ([double[]]($idle | ForEach-Object { [double]$_.By[$t] }))) / 1MB, 1) }
  # Fluidez: quadros, mediana, p95 (ms) e quadros acima de 25 ms; CPU de todos os processos no trecho.
  $fluid = @{}
  foreach ($k in 'fluid_list', 'fluid_agenda') {
    $f = $marks.Keys | Where-Object { $_ -match "^${k}_f_(\d+)_(\d+)_(\d+)_(\d+)$" } | Select-Object -First 1
    if (-not $f) { $fluid[$k] = ''; $fluid["${k}_cpu"] = ''; continue }
    $v = ($f -replace "^${k}_f_", '') -split '_'
    $fluid[$k] = '{0} quadros; {1}; {2}; {3} lentos' -f $v[0], ($v[1] / 10), ($v[2] / 10), $v[3]
    $x = @($samples | Where-Object { $_.Unix -ge $marks["${k}_start"].Unix -and $_.Unix -le $marks["${k}_end"].Unix })
    $fluid["${k}_cpu"] = if ($x.Count -ge 2) { [math]::Round(100.0 * ($x[-1].Cpu - $x[0].Cpu) / (($x[-1].Unix - $x[0].Unix) * $cores), 1) } else { '' }
  }
  $idleCpu = [double]::NaN
  if ($idle.Count -ge 2) {
    $dt = $idle[-1].Unix - $idle[0].Unix
    $idleCpu = 100.0 * ($idle[-1].Cpu - $idle[0].Cpu) / ($dt * $cores)
  }
  $peakBy = { param($p) $x = @($samples | Where-Object { $_.Phase -eq $p }); if ($x.Count) { ($x | Measure-Object Ws -Maximum).Maximum / 1MB } else { [double]::NaN } }
  [pscustomobject]@{
    scenario          = $name
    run               = $run
    startup_ms        = [math]::Round($marks['ui_ready'].Ms)
    launch_to_ui_ms   = $marks['ui_ready'].Unix - $launchUnix
    peak_mb           = [math]::Round(($samples | Where-Object { $_.Phase -ne 'fluidez' } | Measure-Object Ws -Maximum).Maximum / 1MB, 1)
    idle_median_mb    = [math]::Round((Get-Median ([double[]]($idle | ForEach-Object { $_.Ws }))) / 1MB, 1)
    idle_cpu_pct      = [math]::Round($idleCpu, 2)
    peak_startup_mb   = [math]::Round((& $peakBy 'início'), 1)
    peak_browse_mb    = [math]::Round([math]::Max((& $peakBy 'navegação'), (& $peakBy 'lista rolada')), 1)
    peak_conv_mb      = [math]::Round([math]::Max((& $peakBy 'conversa aberta'), (& $peakBy 'conversa inteira')), 1)
    peak_search_mb    = [math]::Round((& $peakBy 'busca'), 1)
    peak_agenda_mb    = [math]::Round((& $peakBy 'agenda'), 1)
    max_private_mb    = [math]::Round(($samples | Measure-Object Priv -Maximum).Maximum / 1MB, 1)
    idle_renderer_mb  = & $idleBy 'renderer'
    idle_gpu_mb       = & $idleBy 'gpu-process'
    idle_browser_mb   = & $idleBy 'navegador'
    idle_app_mb       = & $idleBy 'mailflow'
    peak_fluid_mb     = [math]::Round((& $peakBy 'fluidez'), 1)
    fluid_list        = $fluid['fluid_list']
    fluid_list_cpu    = $fluid['fluid_list_cpu']
    fluid_agenda      = $fluid['fluid_agenda']
    fluid_agenda_cpu  = $fluid['fluid_agenda_cpu']
    browser_args      = $BrowserArgs
    processes         = ($samples | Measure-Object Count -Maximum).Maximum
    list_scroll_ms    = if ($marks.ContainsKey('list_scrolled')) { [math]::Round($marks['list_scrolled'].Ms - $marks['ui_ready'].Ms - 3000) } else { '' }
    conv_load_all_ms  = if ($marks.ContainsKey('conv_fully_loaded')) { [math]::Round($marks['conv_fully_loaded'].Ms - $marks['conv_opened'].Ms - 1500) } else { '' }
  }
}

Add-Content -Path $samplesCsv -Value 'scenario,run,t_ms,phase,ws_private_mb,private_bytes_mb,processes' -Encoding utf8
$summary = @()
foreach ($name in $Scenario) {
  $cfg = $config[$name]
  $dataDir = Join-Path $env:LOCALAPPDATA "MailFlow-dev\bench\$name"
  if (Test-Path $dataDir) { Remove-Item -Recurse -Force $dataDir }
  New-Item -ItemType Directory -Force $dataDir | Out-Null
  Write-Host "[$name] preparo (gera dados, não medido)…"
  [void](Invoke-Run $name $cfg $dataDir 0 $false)
  for ($r = 1; $r -le $Runs; $r++) {
    Write-Host "[$name] execução $r de $Runs…"
    $summary += Invoke-Run $name $cfg $dataDir $r $true
  }
}
$summary | Export-Csv -Path $summaryCsv -NoTypeInformation -Encoding utf8
$summary | Format-Table scenario, run, startup_ms, launch_to_ui_ms, peak_mb, idle_median_mb, idle_cpu_pct, peak_conv_mb, peak_search_mb, processes -AutoSize | Out-String -Width 220 | Write-Host
Write-Host "Amostras: $samplesCsv"
Write-Host "Resumo:   $summaryCsv"
Write-Host "Ambiente: $((Get-CimInstance Win32_OperatingSystem).Caption) $((Get-CimInstance Win32_OperatingSystem).Version); $((Get-CimInstance Win32_Processor).Name); $([math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1)) GB"

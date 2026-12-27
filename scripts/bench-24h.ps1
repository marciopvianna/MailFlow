<#
.SYNOPSIS
  Teste de longa duração do MailFlow desktop no Windows (item 7.6 do backlog).

.DESCRIPTION
  Deixa o app aberto por horas, com uma conta fictícia num servidor de e-mail
  local (GreenMail, só em 127.0.0.1), recebendo mensagens novas e repetindo o uso
  comum: rolar a lista, abrir conversas, buscar, ampliar a Agenda e descansar.
  A cada minuto grava a memória da árvore inteira de processos, identificadores,
  threads, CPU, se a janela responde e quantas mensagens chegaram.

  Nada do perfil real é usado: os dados ficam em
  %LOCALAPPDATA%\MailFlow-dev\bench\24h e são apagados no fim, junto com a senha
  fictícia gravada no cofre do Windows.

  O computador não suspende enquanto o teste roda, mas reiniciar interrompe. As
  amostras são gravadas na hora: `-Summarize` resume um teste interrompido, e
  `-Clean` apaga o que ele deixou.

  Antes: `pnpm tauri build --no-bundle`, `cargo build -p mailflow-engine --example
  conta-de-teste` e o greenmail-standalone 2.1.8 (Maven Central) em
  %LOCALAPPDATA%\MailFlow-dev\greenmail.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\bench-24h.ps1 -Background
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\bench-24h.ps1 -Hours 0.1 -RestSec 20 -SampleSec 5 -MailEverySec 15 -SeedMessages 200
#>
[CmdletBinding()]
param(
  [double]$Hours = 24,
  [int]$RestSec = 840,
  [int]$SampleSec = 60,
  [int]$MailEverySec = 120,
  [int]$SeedMessages = 2000,
  [string]$Exe = '',
  [string]$Helper = '',
  [string]$Java = 'java',
  [string]$Jar = '',
  [string]$OutDir = '',
  # Continua depois de fechar este terminal.
  [switch]$Background,
  [string]$Summarize = '',
  [switch]$Clean
)

$ErrorActionPreference = 'Stop'
[Threading.Thread]::CurrentThread.CurrentCulture = [Globalization.CultureInfo]::InvariantCulture
$self = $MyInvocation.MyCommand.Path
$root = Split-Path -Parent (Split-Path -Parent $self)
$dev = Join-Path $env:LOCALAPPDATA 'MailFlow-dev'
$work = Join-Path $dev 'bench\24h'
$data = Join-Path $work 'perfil'
$state = Join-Path $work 'teste.json'
$stopFile = Join-Path $work 'parar'
if (-not $Exe) { $Exe = Join-Path $root 'target\release\mailflow-desktop.exe' }
if (-not $Helper) { $Helper = Join-Path $root 'target\debug\examples\conta-de-teste.exe' }
if (-not $Jar) { $Jar = Join-Path $dev 'greenmail\greenmail-standalone-2.1.8.jar' }
if (-not $OutDir) { $OutDir = Join-Path $root 'benchmarks\results' }
$user = 'teste24h@example.org'
$password = 'senha-ficticia'

function Get-Median([double[]]$v) {
  if (-not $v) { return [double]::NaN }
  $s = @($v | Sort-Object); return $s[[math]::Floor($s.Count / 2)]
}
function Get-Quantile([double[]]$v, [double]$q) {
  $s = @($v | Sort-Object); return $s[[math]::Min($s.Count - 1, [math]::Floor($s.Count * $q))]
}
# Inclinação da reta de mínimos quadrados: quanto sobe por hora.
function Get-Slope([double[]]$x, [double[]]$y) {
  if ($x.Count -lt 3) { return [double]::NaN }
  $mx = ($x | Measure-Object -Average).Average; $my = ($y | Measure-Object -Average).Average
  $a = 0.0; $b = 0.0
  for ($i = 0; $i -lt $x.Count; $i++) { $a += ($x[$i] - $mx) * ($y[$i] - $my); $b += ($x[$i] - $mx) * ($x[$i] - $mx) }
  return $a / $b
}

function Write-Summary([string]$csv) {
  $r = @(Import-Csv $csv)
  if ($r.Count -lt 2) { throw 'Amostras insuficientes.' }
  $h = [double[]]($r | ForEach-Object { [double]$_.t_s / 3600 })
  $ws = [double[]]($r | ForEach-Object { [double]$_.ws_private_mb })
  # Repouso: longe da atividade de cada volta, para comparar horas em condições iguais.
  $rest = @($r | Where-Object { $_.phase -eq 'repouso' })
  $hours = @($rest | Group-Object { [math]::Floor([double]$_.t_s / 3600) } | ForEach-Object {
      [pscustomobject]@{
        hora = [int]$_.Name; amostras = $_.Count
        ws_mb = Get-Median ([double[]]($_.Group | ForEach-Object { [double]$_.ws_private_mb }))
        privado_mb = Get-Median ([double[]]($_.Group | ForEach-Object { [double]$_.private_bytes_mb }))
        app_mb = Get-Median ([double[]]($_.Group | ForEach-Object { [double]$_.app_mb }))
        identificadores = Get-Median ([double[]]($_.Group | ForEach-Object { [double]$_.handles }))
        threads = Get-Median ([double[]]($_.Group | ForEach-Object { [double]$_.threads }))
      }
    } | Sort-Object hora)
  # A primeira hora aquece os caches: fica fora da tendência.
  $late = @($rest | Where-Object { [double]$_.t_s -ge 3600 })
  $lx = [double[]]($late | ForEach-Object { [double]$_.t_s / 3600 })
  $trend = { param($c) [math]::Round((Get-Slope $lx ([double[]]($late | ForEach-Object { [double]$_.$c }))), 3) }
  $gap = 0.0; for ($i = 1; $i -lt $h.Count; $i++) { $gap = [math]::Max($gap, ($h[$i] - $h[$i - 1]) * 3600) }
  $last = $r[-1]
  $out = [pscustomobject]@{
    horas               = [math]::Round($h[-1], 2)
    amostras            = $r.Count
    maior_intervalo_s   = [math]::Round($gap)
    voltas              = [int]$last.rounds
    etapas_perdidas     = [int]$last.missed_steps
    ws_mediana_mb       = Get-Median $ws
    ws_p95_mb           = Get-Quantile $ws 0.95
    ws_pico_mb          = ($ws | Measure-Object -Maximum).Maximum
    privado_pico_mb     = ($r | ForEach-Object { [double]$_.private_bytes_mb } | Measure-Object -Maximum).Maximum
    ws_por_hora_mb      = & $trend 'ws_private_mb'
    privado_por_hora_mb = & $trend 'private_bytes_mb'
    app_por_hora_mb     = & $trend 'app_mb'
    identif_por_hora    = & $trend 'handles'
    cpu_media_pct       = [math]::Round(100.0 * ([double]$last.cpu_s - [double]$r[0].cpu_s) / (([double]$last.t_s - [double]$r[0].t_s) * [Environment]::ProcessorCount), 3)
    sem_resposta        = @($r | Where-Object { $_.responding -ne '1' }).Count
    enviadas            = [int]$last.sent
    recebidas           = [int]$last.received
    maior_atraso_msgs   = ($r | ForEach-Object { [int]$_.sent - [int]$_.received } | Measure-Object -Maximum).Maximum
  }
  $base = $csv -replace '-samples\.csv$', ''
  $out | Export-Csv "$base-summary.csv" -NoTypeInformation -Encoding utf8
  $hours | Export-Csv "$base-hours.csv" -NoTypeInformation -Encoding utf8
  $hours | Format-Table -AutoSize | Out-String | Write-Host
  $out | Format-List | Out-String | Write-Host
}

# Só encerra o processo se ele ainda for o que o teste abriu.
function Stop-Own([int]$id, [string]$name) {
  $p = Get-Process -Id $id -ErrorAction SilentlyContinue
  if ($p -and $p.ProcessName -eq $name) { Stop-Process -Id $id -Force; $p.WaitForExit(10000) | Out-Null }
}

function Remove-Leftovers {
  if (-not (Test-Path $state)) { return }
  $s = Get-Content $state -Raw | ConvertFrom-Json
  if ($s.app) { Stop-Own $s.app 'mailflow-24h' }
  if ($s.java) { Stop-Own $s.java 'java' }
  if ($s.conta) { & $s.auxiliar apagar $s.conta | Out-Null; if ($LASTEXITCODE -ne 0) { throw 'A senha fictícia não saiu do cofre.' } }
  Start-Sleep -Seconds 2
  Remove-Item -Recurse -Force $work
}

if ($Summarize) { Write-Summary (Resolve-Path $Summarize).Path; return }
if ($Clean) { Remove-Leftovers; return }

if ($Background) {
  # Pelo WMI o processo não é filho deste terminal e continua depois que ele fecha.
  $more = "-Hours $Hours -RestSec $RestSec -SampleSec $SampleSec -MailEverySec $MailEverySec -SeedMessages $SeedMessages -Exe `"$Exe`" -Helper `"$Helper`" -Java `"$Java`" -Jar `"$Jar`" -OutDir `"$OutDir`""
  $cmd = "powershell.exe -NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$self`" $more"
  $r = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = $cmd; CurrentDirectory = $root }
  if ($r.ReturnValue -ne 0) { throw "O Windows não abriu o processo ($($r.ReturnValue))." }
  Write-Host "Teste em segundo plano, processo $($r.ProcessId). Acompanhe em $dev\bench\24h.log"
  return
}

$log = Join-Path $dev 'bench\24h.log'
function Write-Log([string]$m) {
  $l = '{0:yyyy-MM-dd HH:mm:ss} {1}' -f (Get-Date), $m
  Write-Host $l; Add-Content -Path $log -Value $l -Encoding utf8
}

foreach ($f in $Exe, $Helper, $Jar) { if (-not (Test-Path $f)) { throw "Não encontrei $f. Veja a ajuda deste script." } }
if (Get-NetTCPConnection -State Listen -LocalPort 3025, 3465, 3993 -ErrorAction SilentlyContinue) { throw 'As portas do servidor de teste já estão em uso.' }
if (Test-Path $state) { throw 'Um teste anterior não terminou. Use -Clean antes.' }
New-Item -ItemType Directory -Force $data, $OutDir | Out-Null
Remove-Item $log -ErrorAction SilentlyContinue

# Cópias: uma compilação nova não mexe no teste.
$app = Join-Path $work 'mailflow-24h.exe'; Copy-Item $Exe $app
$aux = Join-Path $work 'conta-de-teste.exe'; Copy-Item $Helper $aux
$ids = @{ app = 0; java = 0; conta = ''; auxiliar = $aux }
function Save-State { $ids | ConvertTo-Json | Set-Content $state -Encoding utf8 }
Save-State

Add-Type -Namespace Bench -Name Power -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint f);'
# ES_CONTINUOUS | ES_SYSTEM_REQUIRED: a tela pode apagar, o computador não suspende.
[void][Bench.Power]::SetThreadExecutionState([uint32]2147483649)

$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$samplesCsv = Join-Path $OutDir "windows-24h-$stamp-samples.csv"
$marksFile = Join-Path $data 'bench-marks.log'
$script:sent = 0

function New-Mail([int]$n) {
  # A primeira conversa cresce até umas 300 mensagens; as demais têm quatro.
  $big = ($n -le 300) -or ($n % 10 -eq 0)
  $thread = if ($big) { 1 } else { [math]::Floor($n / 4) + 1000 }
  $first = ($n -eq 1) -or (-not $big -and $n % 4 -eq 0)
  $who = $n % 40
  $m = New-Object Net.Mail.MailMessage
  $m.From = New-Object Net.Mail.MailAddress("pessoa$who@example.org", "Pessoa $who")
  $m.To.Add($user)
  $m.Subject = if ($first) { "Conversa fictícia $thread" } else { "Re: Conversa fictícia $thread" }
  $m.Headers.Add('Message-ID', $(if ($first) { "<t$thread.$stamp@example.org>" } else { "<m$n.$stamp@example.org>" }))
  if (-not $first) { $m.Headers.Add('In-Reply-To', "<t$thread.$stamp@example.org>"); $m.Headers.Add('References', "<t$thread.$stamp@example.org>") }
  $text = "Mensagem fictícia $n do teste de longa duração.`r`n`r`n" + ("Segue a proposta revisada, com prazos e valores de exemplo. " * (1 + $n % 12))
  $m.Body = $text
  $html = "<html><body><h2>Mensagem $n</h2><p>$text</p><table border=1><tr><td>Item</td><td>$n</td></tr></table></body></html>"
  if ($n % 3 -eq 0) { $m.AlternateViews.Add([Net.Mail.AlternateView]::CreateAlternateViewFromString($html, [Text.Encoding]::UTF8, 'text/html')) }
  if ($n % 25 -eq 0) {
    $bytes = New-Object byte[] 60000; (New-Object Random $n).NextBytes($bytes)
    $m.Attachments.Add((New-Object Net.Mail.Attachment((New-Object IO.MemoryStream(, $bytes)), "anexo-$n.bin")))
  }
  return $m
}
function Send-Mail([int]$count) {
  $smtp = New-Object Net.Mail.SmtpClient('127.0.0.1', 3025)
  try {
    for ($i = 0; $i -lt $count; $i++) {
      $m = New-Mail ($script:sent + 1)
      try { $smtp.Send($m); $script:sent++ } finally { $m.Dispose() }
    }
  } finally { $smtp.Dispose() }
}

$types = @{}
function Get-Tree([int]$rootId) {
  $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name, CommandLine
  $tree = [Collections.Generic.HashSet[int]]::new(); [void]$tree.Add($rootId)
  do {
    $grew = $false
    foreach ($p in $all) { if ($tree.Contains([int]$p.ParentProcessId) -and $tree.Add([int]$p.ProcessId)) { $grew = $true } }
  } while ($grew)
  foreach ($p in $all) {
    if (-not $tree.Contains([int]$p.ProcessId)) { continue }
    $t = 'navegador'
    if ($p.Name -like 'mailflow*') { $t = 'mailflow' } elseif ($p.CommandLine -match '--type=([a-z-]+)') { $t = $Matches[1] }
    $types[[int]$p.ProcessId] = $t
  }
  return , @($tree)
}

# CPU somada por processo: um processo que termina não faz o total recuar.
$cpu = @{}
function Get-Sample([int]$rootId) {
  $tree = Get-Tree $rootId
  $filter = ($tree | ForEach-Object { "IDProcess=$_" }) -join ' OR '
  $perf = @(Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter $filter -Property IDProcess, WorkingSetPrivate, PrivateBytes, HandleCount, ThreadCount)
  $by = @{}; $s = @{ ws = 0L; priv = 0L; handles = 0; threads = 0; count = $perf.Count }
  foreach ($p in $perf) {
    $s.ws += [int64]$p.WorkingSetPrivate; $s.priv += [int64]$p.PrivateBytes
    $s.handles += [int]$p.HandleCount; $s.threads += [int]$p.ThreadCount
    $by[[string]$types[[int]$p.IDProcess]] += [int64]$p.WorkingSetPrivate
  }
  foreach ($id in $tree) { $g = Get-Process -Id $id -ErrorAction SilentlyContinue; if ($g) { $cpu[$id] = $g.TotalProcessorTime.TotalSeconds } }
  $s.by = $by; $s.cpu = ($cpu.Values | Measure-Object -Sum).Sum
  $s.responding = [int](Get-Process -Id $rootId).Responding
  return $s
}

function Get-Rounds {
  $r = @{ done = 0; missed = 0; phase = 'uso'; }
  if (-not (Test-Path $marksFile)) { return $r }
  foreach ($line in Get-Content $marksFile) {
    if ($line -match '^round_end_(\d+)_(\d+)\t\d+\t(\d+)') {
      $r.done = [int]$Matches[1]; $r.missed += [int]$Matches[2]
      $quiet = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() - [int64]$Matches[3]
      $r.phase = if ($quiet -ge 1000 * [math]::Min(120, $RestSec / 4)) { 'repouso' } else { 'uso' }
    } elseif ($line -like 'round_start_*') { $r.phase = 'uso' }
  }
  return $r
}
function Get-Received { @(Get-ChildItem (Join-Path $data 'accounts') -Recurse -File -Filter *.eml -ErrorAction SilentlyContinue).Count }

$ok = $false
try {
  $mail = Start-Process $Java -PassThru -WindowStyle Hidden -ArgumentList '-Xmx384m', '-Dgreenmail.setup.test.all', '-Dgreenmail.hostname=127.0.0.1', "-Dgreenmail.users=teste24h:$password@example.org", '-Dgreenmail.users.login=email', '-jar', "`"$Jar`""
  $ids.java = $mail.Id; Save-State
  for ($i = 0; ; $i++) {
    try { $c = New-Object Net.Sockets.TcpClient('127.0.0.1', 3993); $c.Close(); break } catch { if ($i -ge 60) { throw 'O servidor de teste não abriu.' }; Start-Sleep -Milliseconds 500 }
  }
  Start-Sleep -Seconds 1
  # O `java` do PATH pode ser só um lançador: vale quem abriu a porta.
  $ids.java = [int](Get-NetTCPConnection -State Listen -LocalPort 3993)[0].OwningProcess; Save-State
  Send-Mail $SeedMessages
  Write-Log "Servidor no ar com $script:sent mensagens fictícias."

  $env:MAILFLOW_DATA_DIR = $data
  $id = & $aux criar $user $password
  if ($LASTEXITCODE -ne 0 -or -not $id) { throw 'A conta fictícia não foi criada.' }
  $ids.conta = "$id"; Save-State

  $env:MAILFLOW_BENCH = "repeat=$RestSec"
  $proc = Start-Process $app -PassThru
  $ids.app = $proc.Id; Save-State
  $start = Get-Date
  $end = $start.AddHours($Hours)
  Write-Log "App aberto. O teste termina em $($end.ToString('yyyy-MM-dd HH:mm'))."
  Add-Content $samplesCsv 't_s,time,phase,ws_private_mb,private_bytes_mb,app_mb,renderer_mb,gpu_mb,browser_mb,processes,handles,threads,cpu_s,responding,rounds,missed_steps,sent,received' -Encoding utf8

  $nextMail = $start.AddSeconds($MailEverySec); $nextSample = $start; $failures = 0
  while ((Get-Date) -lt $end -and -not (Test-Path $stopFile)) {
    if ($proc.HasExited) { throw "O app fechou sozinho ou foi fechado (código $($proc.ExitCode))." }
    $now = Get-Date
    if ($now -ge $nextSample) {
      # Antes do envio seguinte: a contagem compara o que já teve tempo de chegar.
      try {
        $s = Get-Sample $proc.Id; $r = Get-Rounds
        $mb = { param($t) [math]::Round([int64]$s.by[$t] / 1MB, 1) }
        $line = @([math]::Round(((Get-Date) - $start).TotalSeconds), (Get-Date -Format s), $r.phase, [math]::Round($s.ws / 1MB, 1), [math]::Round($s.priv / 1MB, 1),
          (& $mb 'mailflow'), (& $mb 'renderer'), (& $mb 'gpu-process'), (& $mb 'navegador'), $s.count, $s.handles, $s.threads, [math]::Round($s.cpu, 1), $s.responding, $r.done, $r.missed, $script:sent, (Get-Received)) -join ','
        Add-Content $samplesCsv $line -Encoding utf8
      } catch { if ($proc.HasExited) { continue }; $failures++; Write-Log "Amostra perdida: $($_.Exception.Message)" }
      $nextSample = $nextSample.AddSeconds($SampleSec); if ($nextSample -lt $now) { $nextSample = $now.AddSeconds($SampleSec) }
    }
    if ($now -ge $nextMail) {
      try { Send-Mail 1 } catch { $failures++; Write-Log "Envio perdido: $($_.Exception.Message)" }
      $nextMail = $nextMail.AddSeconds($MailEverySec); if ($nextMail -lt $now) { $nextMail = $now.AddSeconds($MailEverySec) }
    }
    Start-Sleep -Milliseconds 1000
  }
  # Tempo para a última mensagem chegar antes de conferir.
  for ($i = 0; $i -lt 60 -and (Get-Received) -lt $script:sent; $i++) { Start-Sleep -Seconds 1 }
  $check = & $aux conferir
  Write-Log "Fim. Enviadas: $script:sent. No app: $check. Falhas do medidor: $failures."
  Copy-Item $marksFile ($samplesCsv -replace '-samples\.csv$', '-marks.log')
  $ok = $true
} catch {
  Write-Log "INTERROMPIDO: $($_.Exception.Message)"
  throw
} finally {
  [void][Bench.Power]::SetThreadExecutionState([uint32]2147483648)
  Remove-Item Env:MAILFLOW_DATA_DIR, Env:MAILFLOW_BENCH -ErrorAction SilentlyContinue
  if (Test-Path $samplesCsv) { try { Write-Summary $samplesCsv } catch { Write-Log "Sem resumo: $($_.Exception.Message)" } }
  if ($ok) { Remove-Leftovers; Write-Log "CONCLUÍDO. Resultado em $samplesCsv" } else { Write-Log 'Dados mantidos para análise; -Clean apaga.' }
}

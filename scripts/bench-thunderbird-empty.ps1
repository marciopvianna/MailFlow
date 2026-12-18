<#
.SYNOPSIS
  Referência: memória do Thunderbird SEM contas, em perfil novo e isolado.

.DESCRIPTION
  Compara só o cenário "sem contas" (equivalente ao cenário `empty` do MailFlow).
  Cria um perfil temporário (-profile <pasta> -no-remote): o perfil real do usuário
  não é lido nem alterado. Espera 40 s, mede a soma do working set privado da árvore
  de processos do Thunderbird por 20 s e encerra apenas o processo que iniciou.
  A comparação com 50 mil mensagens fica pendente: exige importar um mbox equivalente
  e abrir a pasta pela interface.
#>
[CmdletBinding()]
param(
  [string]$Exe = 'C:\Program Files\Mozilla Thunderbird\thunderbird.exe',
  [int]$Runs = 3
)
$ErrorActionPreference = 'Stop'
[Threading.Thread]::CurrentThread.CurrentCulture = [Globalization.CultureInfo]::InvariantCulture

function Get-TreeWs([int]$rootId) {
  $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId
  $ids = @($rootId)
  do { $n = $ids.Count; $ids = @($ids + ($all | Where-Object { $ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId } | ForEach-Object ProcessId)) } while ($ids.Count -ne $n)
  $filter = ($ids | ForEach-Object { "IDProcess=$_" }) -join ' OR '
  $ws = (Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter $filter | Measure-Object WorkingSetPrivate -Sum).Sum
  [pscustomobject]@{ Mb = $ws / 1MB; Count = $ids.Count }
}

$version = (Get-Item $Exe).VersionInfo.ProductVersion
'scenario,run,idle_median_mb,peak_mb,processes'
for ($r = 1; $r -le $Runs; $r++) {
  $prof = Join-Path $env:TEMP "mailflow-tb-bench-$r"
  if (Test-Path $prof) { Remove-Item -Recurse -Force $prof }
  New-Item -ItemType Directory -Force $prof | Out-Null
  @(
    'user_pref("mail.shell.checkDefaultClient", false);'
    'user_pref("mail.provider.suppress_dialog_on_startup", true);'
    'user_pref("mailnews.start_page.enabled", false);'
    'user_pref("app.update.auto", false);'
    'user_pref("app.update.enabled", false);'
    'user_pref("datareporting.policy.dataSubmissionEnabled", false);'
    'user_pref("toolkit.telemetry.enabled", false);'
    'user_pref("extensions.update.enabled", false);'
  ) | Set-Content (Join-Path $prof 'user.js') -Encoding ascii
  $p = Start-Process $Exe -ArgumentList '-profile', "`"$prof`"", '-no-remote' -PassThru
  Start-Sleep 40
  $s = 1..20 | ForEach-Object { (Get-TreeWs $p.Id); Start-Sleep 1 }
  $med = ($s.Mb | Sort-Object)[[math]::Floor($s.Count / 2)]
  '{0},{1},{2:F1},{3:F1},{4}' -f "thunderbird $version (sem contas)", $r, $med, ($s.Mb | Measure-Object -Maximum).Maximum, ($s | Measure-Object Count -Maximum).Maximum
  Stop-Process -Id $p.Id -Force
  Start-Sleep 3
  Remove-Item -Recurse -Force $prof -ErrorAction SilentlyContinue
}

<#
.SYNOPSIS
  Chave de assinatura do app Android (ADR 0024).

.DESCRIPTION
  A chave fica num arquivo .p12 fora do repositório, protegido por uma senha
  aleatória guardada só no Gerenciador de Credenciais do Windows. Nada secreto
  é impresso na tela.

    criar         gera a chave e a senha (recusa se já houver uma)
    conferir      abre a chave com a senha do cofre e mostra a impressão digital
    copiar-chave  põe a chave na área de transferência, para o segredo
                  ANDROID_KEYSTORE_BASE64 do GitHub
    copiar-senha  põe a senha na área de transferência, para o segredo
                  ANDROID_KEYSTORE_PASSWORD e para o seu gerenciador de senhas

  Quem perde o arquivo ou a senha não consegue mais atualizar o app instalado.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\chave-android.ps1 conferir
#>
param(
  [Parameter(Mandatory)][ValidateSet('criar', 'conferir', 'copiar-chave', 'copiar-senha')][string]$Acao,
  [string]$Pasta = (Join-Path $env:USERPROFILE 'MailFlow-chave-android'),
  [string]$Cofre = 'MailFlow/chave-android',
  [string]$Keytool = 'C:\Program Files\Java\jdk-21\bin\keytool.exe'
)
$ErrorActionPreference = 'Stop'
$arquivo = Join-Path $Pasta 'mailflow-android.p12'
$apelido = 'mailflow'

Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
public static class CofreWindows {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct Credencial {
    public int Flags, Type; public string TargetName, Comment; public long LastWritten;
    public int BlobSize; public IntPtr Blob; public int Persist, AttributeCount;
    public IntPtr Attributes; public string TargetAlias, UserName;
  }
  [DllImport("advapi32", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CredWriteW(ref Credencial c, int flags);
  [DllImport("advapi32", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CredReadW(string alvo, int tipo, int flags, out IntPtr c);
  [DllImport("advapi32")] static extern void CredFree(IntPtr c);
  public static void Gravar(string alvo, string usuario, string segredo) {
    byte[] b = Encoding.Unicode.GetBytes(segredo);
    IntPtr p = Marshal.AllocHGlobal(b.Length);
    try {
      Marshal.Copy(b, 0, p, b.Length);
      // Type 1 = genérica; Persist 2 = só neste computador.
      var c = new Credencial { Type = 1, TargetName = alvo, UserName = usuario, Blob = p, BlobSize = b.Length, Persist = 2 };
      if (!CredWriteW(ref c, 0)) throw new Win32Exception();
    } finally { Marshal.FreeHGlobal(p); }
  }
  public static string Ler(string alvo) {
    IntPtr p;
    if (!CredReadW(alvo, 1, 0, out p)) {
      int e = Marshal.GetLastWin32Error();
      if (e == 1168) return null;
      throw new Win32Exception(e);
    }
    try {
      var c = (Credencial)Marshal.PtrToStructure(p, typeof(Credencial));
      return Marshal.PtrToStringUni(c.Blob, c.BlobSize / 2);
    } finally { CredFree(p); }
  }
}
'@

function Invoke-Keytool([string]$Senha, [string[]]$Argumentos) {
  # A senha vai por variável de ambiente: na linha de comando outros programas a veriam.
  $env:MF_CHAVE_SENHA = $Senha
  try {
    $ErrorActionPreference = 'Continue'
    $saida = & $Keytool @Argumentos -keystore $arquivo -storetype PKCS12 -storepass:env MF_CHAVE_SENHA 2>&1 | ForEach-Object { "$_" }
    if ($LASTEXITCODE -ne 0) { throw "keytool falhou: $($saida -join ' ')" }
    $saida
  } finally { Remove-Item Env:MF_CHAVE_SENHA -ErrorAction SilentlyContinue }
}

function Get-Senha {
  $s = [CofreWindows]::Ler($Cofre)
  if (-not $s) { throw "Não há senha da chave no Gerenciador de Credenciais ($Cofre)." }
  $s
}

function Show-Chave {
  $linha = Invoke-Keytool (Get-Senha) @('-J-Duser.language=en', '-list', '-v', '-alias', $apelido) | Where-Object { $_ -match 'SHA256:\s*([0-9A-F:]+)' } | Select-Object -First 1
  if ($linha -notmatch 'SHA256:\s*([0-9A-F:]+)') { throw 'Impressão digital não encontrada.' }
  "Arquivo: $arquivo"
  "SHA-256 do certificado: $($Matches[1].Replace(':', '').ToLower())"
}

function Copy-Segredo([string]$Texto) {
  # Fora do histórico (Win+V) e da sincronização da área de transferência.
  Add-Type -AssemblyName System.Windows.Forms
  $d = New-Object System.Windows.Forms.DataObject
  $d.SetText($Texto)
  foreach ($f in 'CanIncludeInClipboardHistory', 'CanUploadToCloudClipboard', 'ExcludeClipboardContentFromMonitorProcessing') {
    $d.SetData($f, (New-Object System.IO.MemoryStream (, [byte[]](0, 0, 0, 0))))
  }
  [System.Windows.Forms.Clipboard]::SetDataObject($d, $true)
}

switch ($Acao) {
  'criar' {
    if (Test-Path $arquivo) { throw "Já existe uma chave em $arquivo. Trocá-la impede atualizar o app instalado." }
    if ([CofreWindows]::Ler($Cofre)) { throw "Já existe uma senha no cofre ($Cofre) sem o arquivo da chave. Recupere a cópia do arquivo antes de criar outra." }
    $b = New-Object byte[] 32
    $r = [System.Security.Cryptography.RandomNumberGenerator]::Create(); $r.GetBytes($b); $r.Dispose()
    $senha = [Convert]::ToBase64String($b).TrimEnd('=').Replace('+', '-').Replace('/', '_')
    New-Item -ItemType Directory -Force $Pasta | Out-Null
    # Só o usuário atual e o sistema leem a pasta.
    $eu = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    & icacls.exe $Pasta /inheritance:r /grant:r "*${eu}:(OI)(CI)F" '*S-1-5-18:(OI)(CI)F' | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Não foi possível restringir o acesso à pasta.' }
    # Senha no cofre antes da chave: uma chave sem senha guardada não serviria.
    [CofreWindows]::Gravar($Cofre, $apelido, $senha)
    Invoke-Keytool $senha @('-genkeypair', '-alias', $apelido, '-keyalg', 'RSA', '-keysize', '4096', '-sigalg', 'SHA256withRSA', '-validity', '18250', '-dname', 'CN=MailFlow') | Out-Null
    Show-Chave
  }
  'conferir' { Show-Chave }
  'copiar-chave' {
    Show-Chave | Out-Null
    Copy-Segredo ([Convert]::ToBase64String([IO.File]::ReadAllBytes($arquivo)))
    'Chave copiada. Cole no segredo ANDROID_KEYSTORE_BASE64.'
  }
  'copiar-senha' {
    Show-Chave | Out-Null
    Copy-Segredo (Get-Senha)
    'Senha copiada. Cole no segredo ANDROID_KEYSTORE_PASSWORD.'
  }
}

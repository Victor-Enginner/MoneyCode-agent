# SPDX-License-Identifier: Apache-2.0
# Diagnóstico do MONSTER, só leitura: processos, saúde, último giro, entradas/abortos e alertas do log.
# Uso: powershell -ExecutionPolicy Bypass -File scripts\diagnostico.ps1   (cole a saída no Codex)
param([int]$Linhas = 3000)
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$Raiz = Split-Path -Parent $PSScriptRoot
$Logs = Join-Path $Raiz 'logs'
function Titulo([string]$t) { Write-Host ""; Write-Host "== $t ==" -ForegroundColor Cyan }
function Cauda([string]$arq, [int]$n) {
    $p = Join-Path $Logs $arq
    if (Test-Path $p) { Get-Content $p -Tail $n -Encoding UTF8 } else { @() }
}

Write-Host "MONSTER - diagnostico $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')" -ForegroundColor Cyan

Titulo 'Processos'
$procs = Get-Process monster-* -ErrorAction SilentlyContinue
if ($procs) { $procs | Select-Object Name, Id, StartTime | Format-Table -AutoSize | Out-String | Write-Host }
else { Write-Host 'nenhum processo monster-* rodando (sistema desligado)' -ForegroundColor Yellow }
$chrome = @(Get-CimInstance Win32_Process -Filter "name='chrome.exe'" -ErrorAction SilentlyContinue |
    Where-Object { $_.CommandLine -match 'remote-debugging-port=9222' })
Write-Host ("Chrome dedicado (CDP 9222): " + $(if ($chrome.Count -gt 0) { 'aberto' } else { 'fechado' }))
if (Test-Path (Join-Path $Logs 'monster-stop.flag')) {
    Write-Host 'logs\monster-stop.flag presente: o watchdog NAO religa nada ate o proximo MONSTER LIVE' -ForegroundColor Yellow
}

Titulo 'Saude (core :8791 e captura :8790)'
try { (Invoke-RestMethod -Uri 'http://127.0.0.1:8791/api/saude' -TimeoutSec 3) | ConvertTo-Json -Depth 5 -Compress | Write-Host }
catch { Write-Host 'core nao responde em 127.0.0.1:8791' -ForegroundColor Yellow }
try { (Invoke-RestMethod -Uri 'http://127.0.0.1:8790/health' -TimeoutSec 3) | ConvertTo-Json -Compress | Write-Host }
catch { Write-Host 'captura nao responde em 127.0.0.1:8790' -ForegroundColor Yellow }

Titulo 'Ultimos giros (capture.log)'
Cauda 'capture.log' 4000 | Select-String -Pattern '\[spin #' | Select-Object -Last 5 |
    ForEach-Object { $_.Line.Substring(0, [Math]::Min(170, $_.Line.Length)) } | Write-Host

Titulo 'Ultimos cliques e recargas (capture.log)'
Cauda 'capture.log' 4000 | Select-String -Pattern '\[click-cdp\]|\[sessao-expirada\]|nao resolvido|não resolvido' |
    Select-Object -Last 10 | ForEach-Object { $_.Line } | Write-Host

$core = Cauda 'core-live.log' $Linhas
Titulo "Entradas e abortos (ultimas $Linhas linhas do core-live.log)"
$core | Select-String -Pattern 'ENTRADA CONFIRMADA|EXECUTOR-ABORT|nenhuma ficha entrou|parte do bot no pano|\[RECONCILE\]|\[VIGIA\]' |
    Select-Object -Last 15 | ForEach-Object { $_.Line.Substring(0, [Math]::Min(190, $_.Line.Length)) } | Write-Host

Titulo 'Contagem de alertas (mesmo trecho)'
$tags = 'ENTRADA CONFIRMADA', 'EXECUTOR-ABORT', 'nenhuma ficha entrou', 'parte do bot no pano', 'GIRO-PERDIDO',
        'FITA-SEM-ENCAIXE', 'MOVIMENTO-EXTERNO', 'EXTRATO-DIVERGENTE', 'VIGIA', 'not resolved'
foreach ($t in $tags) {
    $n = @($core | Select-String -SimpleMatch $t).Count
    Write-Host ('{0,-24} {1,5}' -f $t, $n)
}

Titulo 'Watchdog (ultimas linhas)'
Cauda 'watchdog.log' 6 | Write-Host

Titulo 'Git'
Push-Location $Raiz
try {
    Write-Host ("branch: " + (git rev-parse --abbrev-ref HEAD 2>$null))
    $naoEnviados = @(git log --oneline 'origin/main..main' 2>$null)
    Write-Host ("commits nao enviados ao GitHub: " + $naoEnviados.Count)
    git status --short 2>$null | Write-Host
} finally { Pop-Location }

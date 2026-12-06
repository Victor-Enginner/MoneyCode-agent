# SPDX-License-Identifier: Apache-2.0
# Fase 0 do multimesa: confere, SO LENDO, se a Jogatudo mantem as duas mesas ao vivo
# (Playtech Brasileira + Evolution Immersive) no Chrome dedicado por N minutos.
# Nao clica, nao injeta nada: so le a lista de alvos do CDP (127.0.0.1:9222/json/list).
param(
    [int]$Minutos = 30,
    [int]$IntervaloSeg = 30
)

$RootDir = Split-Path -Parent $PSScriptRoot
$LogDir  = Join-Path $RootDir "logs"
New-Item -ItemType Directory -Force -Path $LogDir | Out-Null
$LogFile = Join-Path $LogDir ("teste-duas-mesas-{0}.log" -f (Get-Date -Format "yyyyMMdd-HHmm"))

function Log($msg) {
    $line = "{0}  {1}" -f (Get-Date -Format "HH:mm:ss"), $msg
    Write-Host $line
    Add-Content -Path $LogFile -Value $line
}

function Get-Targets {
    try { Invoke-RestMethod -Uri "http://127.0.0.1:9222/json/list" -TimeoutSec 3 }
    catch { $null }
}

$total = [math]::Max(1, [math]::Ceiling($Minutos * 60 / $IntervaloSeg))
$ok = 0; $soPlaytech = 0; $soEvolution = 0; $nenhuma = 0; $semChrome = 0
$ultimoEstado = ""

Log "Teste duas mesas: $Minutos min, checagem a cada $IntervaloSeg s. Log: $LogFile"
for ($i = 1; $i -le $total; $i++) {
    $targets = Get-Targets
    if ($null -eq $targets) {
        $semChrome++; $estado = "SEM CHROME (porta 9222 muda)"
    } else {
        $pt = @($targets | Where-Object { $_.url -match "playtech" })
        $ev = @($targets | Where-Object { $_.url -match "evo-games|evolution|evolutiongaming" })
        $temPt = $pt.Count -gt 0; $temEv = $ev.Count -gt 0
        if ($temPt -and $temEv) { $ok++; $estado = "AS DUAS AO VIVO" }
        elseif ($temPt) { $soPlaytech++; $estado = "SO BRASILEIRA (Immersive caiu ou nao abriu)" }
        elseif ($temEv) { $soEvolution++; $estado = "SO IMMERSIVE (Brasileira caiu ou nao abriu)" }
        else { $nenhuma++; $estado = "NENHUMA MESA (sessao caiu?)" }
    }
    # So escreve quando o estado muda, mais um batimento a cada 10 checagens.
    if ($estado -ne $ultimoEstado -or ($i % 10) -eq 0) {
        Log ("[{0}/{1}] {2}" -f $i, $total, $estado)
        if ($null -ne $targets -and $estado -ne $ultimoEstado) {
            $targets | Where-Object { $_.url -match "jogatudo|playtech|evo" } |
                ForEach-Object { Log ("    {0,-7} {1}" -f $_.type, ($_.url -replace '\?.*$', '?...')) }
        }
        $ultimoEstado = $estado
    }
    if ($i -lt $total) { Start-Sleep -Seconds $IntervaloSeg }
}

$pct = [math]::Round(100 * $ok / $total, 1)
Log "RESUMO: as duas ao vivo $ok/$total ($pct%) | so Brasileira $soPlaytech | so Immersive $soEvolution | nenhuma $nenhuma | sem Chrome $semChrome"
if ($total -gt 0 -and $ok -eq $total) { Log "PORTAO DA FASE 0: PASSOU" } else { Log "PORTAO DA FASE 0: NAO PASSOU (ver as quedas acima)" }

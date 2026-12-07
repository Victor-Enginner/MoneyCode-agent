# Manutenção do MONSTER — sem Claude, só você ou o Codex

Para **consertar ou mudar** o sistema. Para operar no dia a dia (ligar, painel, Telegram), veja
[GUIA-DO-OPERADOR.md](GUIA-DO-OPERADOR.md). Estado deste guia: **06/12/2026**.

---

## 1. Primeiro passo de qualquer problema: o diagnóstico

```powershell
powershell -ExecutionPolicy Bypass -File scripts\diagnostico.ps1
```

Ele mostra, sem mexer em nada:
- o que está rodando;
- a saúde da captura;
- o último giro e o saldo;
- as últimas entradas e abortos;
- quantas vezes cada alerta apareceu no log.

Cole a saída no Codex quando pedir ajuda.

---

## 2. Mapa do sistema

| Peça | Processo | Porta | Log | Código |
|---|---|---|---|---|
| Motor (decide, aposta, Console) | `monster-core.exe` | 8791 (`/console`, `/api/*`) | `logs/core-live.log` | `crates/core/src/main.rs` |
| Captura (lê a mesa, clica) | `monster-capture.exe` | 8787 stream · 8790 `/health` | `logs/capture.log` | `sidecar/cmd/capture/`, `sidecar/cdp/` |
| Espelho (foto das mesas no Console) | `monster-espelho.exe` | 8792 | `logs/espelho.log` | `sidecar/cmd/espelho/` |
| Telegram | `monster-telegram.exe` | — | `logs/telegram.log` | `sidecar/telegram/` |
| Watchdog (religa o que cair) | `powershell` | — | `logs/watchdog.log` | `scripts/monster-watch.ps1` |
| Chrome dedicado | `O:\Archives\Eistein\chromium\chrome.exe` | 9222 (CDP) | — | perfil em `O:\Archives\Eistein\chromium-profile` |
| Banco | — | — | — | `monster.db` (SQLite) |

**Caminho de uma aposta:**
1. A mesa mostra o número.
2. `sidecar/cdp/inject.js` (observer dentro do iframe do jogo) lê a fita e emite o giro.
3. A captura repassa para o core.
4. `crates/core/src/dag.rs` + `crates/strategy-native` decidem.
5. `crates/core/src/executor.rs` grava a intenção e pede os cliques à captura.
6. `sidecar/cdp/click.go` acha a ficha e a coluna no pano e clica.
7. O executor confere o bilhete e o saldo.

---

## 3. Ligar, desligar e pôr uma correção no ar

| Quero… | Faço |
|---|---|
| Ligar em dinheiro real | atalho **MONSTER LIVE** (= `start-monster.bat -Live`). Ele **recompila tudo** antes de subir. |
| Desligar tudo | `stop-monster.bat` (aciona o kill switch, espera a aposta em curso, fecha tudo) |
| Parar só as apostas | botão **Parar bot** no Console, `/kill` no Telegram ou `Ctrl+Alt+K` |
| Pôr uma mudança de código no ar | testes verdes (seção 5), depois **MONSTER LIVE** |
| Mudar só o Console (`ui/console`) | `cd ui\console`, `npm run build` e recarregar a página. Não precisa reiniciar. |

O watchdog respeita `logs/monster-stop.flag`: com esse arquivo presente, ele não religa nada. O
`MONSTER LIVE` apaga o arquivo.

---

## 4. Onde mexer em cada coisa

| Quero mudar… | Onde | Como |
|---|---|---|
| Repetições de cada padrão (coluna 3–6, dúzia 4–6, cor 6–12…) | aba **Ajustes** do Console | grava em `config/operacao.json`; vale na hora |
| Valor da ficha (por fora / número) | aba **Ajustes** | idem |
| Ligar/desligar estratégia | aba **Ajustes**, ou `/ligar` e `/desligar` no Telegram | idem |
| Proteções (banca zerada, piso móvel) | `config/risk.toml` e `crates/core/src/money_guard.rs` | precisa de MONSTER LIVE |
| Escada (×3, 5 degraus) | `crates/risk/src/lib.rs` | **não mude o ×3** (AGENTS.md §6) |
| Como cada padrão dispara | `crates/strategy-native/src/lib.rs` | testes no mesmo arquivo |
| Clique não acha alvo na mesa | `sidecar/cdp/click.go` (resolvedor JS dentro do Go) | teste em `sidecar/cdp/resolver_spec/run.js` |
| Fita perde ou inventa giro | `sidecar/cdp/inject.js` · `crates/core/src/timeline_sync.rs` | teste em `sidecar/cdp/inject_spec/run.js` |
| Mesa trava de hora em hora (sessão expirada) | `sidecar/cmd/capture/sessao.go` | `sessao_test.go` |
| Telas do Console | `ui/console/src/telas/*.tsx`, `ui/console/src/App.tsx` | `npm run build` |
| Mensagens do Telegram | `sidecar/telegram/` | `go test ./...` |

**Arquivos que nunca vão para o git** (já estão no `.gitignore`):
- `config/telegram.json` (token);
- `config/paths.ps1`;
- `config/tuning.json` e `config/stake.json`;
- `config/operacao.json` (o modelo versionado é `config/operacao.example.json`);
- `monster.db` e `logs/`.

**Backup:** copie a pasta `config/` e o `monster.db` para outro disco de vez em quando.

---

## 5. Testes (rode TODOS antes de qualquer MONSTER LIVE)

No PowerShell, na raiz do projeto:

```powershell
$env:CARGO_TARGET_DIR="target\test"; cargo test --workspace
```
```powershell
cd sidecar; go vet ./...; go test ./...; cd ..
```
```powershell
node sidecar\cdp\inject_spec\run.js; node sidecar\cdp\resolver_spec\run.js
```
```powershell
cd ui\console; npm run build; cd ..\..
```

Resultado esperado em 06/12/2026:
- Rust: **206 testes** passando;
- Go: `ok`;
- especificações JS: `INJECT_SPEC_OK` e `RESOLVER_SPEC_OK`;
- Console: `built`.

O `CARGO_TARGET_DIR=target\test` é obrigatório com o bot ligado. Sem ele, o `cargo test` tenta
sobrescrever o `monster-core.exe` em uso e falha com `failed to remove file`.

---

## 6. Ler o log do core (`logs/core-live.log`)

| Etiqueta | Significa | O que fazer |
|---|---|---|
| `[DAG] ... verdict=Some(Place)` | o motor decidiu entrar | nada |
| `[OBSERVANDO]` | padrão a 1 repetição do gatilho | nada |
| `[EXECUTOR Live] ENTRADA CONFIRMADA` | aposta feita, bilhete conferido | nada |
| `[EXEC-DIAG] nenhuma ficha entrou` | cliques não viraram ficha; entrada abortada sem gastar | se repetir: alguém clicou junto? (seção 7.1) |
| `[EXEC-DIAG] parte do bot no pano: X de Y` | só parte das fichas entrou | idem |
| `[EXECUTOR-ABORT] ... click target not resolved` | o resolvedor não achou a coluna/ficha | seção 7.2 |
| `[GIRO-PERDIDO]` | passou tempo demais sem giro; o bot não entra às cegas | se for frequente: seção 7.3 |
| `[FITA-SEM-ENCAIXE]` | a fita lida não continua o histórico; nada gravado | normal após reinício; frequente: seção 7.3 |
| `[MOVIMENTO-EXTERNO]` | o saldo mudou sem aposta do bot (você apostou, sacou ou depositou) | nada |
| `[EXTRATO-DIVERGENTE]` | o saldo não bateu com o resultado do bot | normal quando você aposta junto |
| `[VIGIA] BANCA ZERADA` | banca abaixo do mínimo; executor parado | depositar; o bot se rearma sozinho |
| `[GALE]`, `[LADDER]` | subida/zeragem da escada | nada |
| `[SOMBRA]` | estratégia só observada, **sem dinheiro** | nada |

No `logs/capture.log`:
- `[click-cdp] target=col:2 -> (x, y) dom_found=true`: o clique achou o alvo.
- `[sessao-expirada]`: a captura recarregou a aba da mesa sozinha.
- `[errors] kind=cdp_event_drop`: rajada de eventos durante recarga; sem efeito.

---

## 7. Problemas conhecidos e como foram resolvidos (até 06/12/2026)

### 7.1 Bilhete faltando com o clique certo (`dom_found=true`)
O seletor de ficha da mesa é um só para o bot e para você. Se você clica no meio da sequência do
bot, a ficha dele some ou sai com o valor errado.
- **Solução:** espere a faixa amarela **"BOT APOSTANDO — NÃO TOQUE NA MESA"** sumir do Console antes de apostar.
- **Não é bug.** Não mexa no executor por causa disso.

### 7.2 Coluna/zero "not resolved" com a mesa em janela pequena
Corrigido em `83b914b`: as tolerâncias do resolvedor agora são proporcionais ao tamanho do rótulo
`2to1`. Se voltar:
1. Rode `node sidecar\cdp\resolver_spec\run.js`.
2. Meça os rótulos ao vivo (posição e altura).
3. Adicione um caso novo no spec **antes** de mudar `click.go`.

### 7.3 Giros perdidos / fita furada
Corrigido em `3fa2ad5`: números de um dígito (< 4 px) eram descartados na janela pequena. Se a
fita voltar a perder números, compare as leituras seguidas de `fita=[...]` no `capture.log`: o
número que some de uma leitura para outra é a pista.

### 7.4 Mesa parada a cada ~60 min (tela cinza com carinha triste)
É a sessão do jogo expirando: o iframe vai para `/pt-BR/casino`. Corrigido em `e97df7d`: a captura
recarrega só a aba quando o iframe sai do jogo **e** a mesa fica 45 s sem girar, com no máximo uma
recarga a cada 90 s. Confirmado ao vivo em 06/12 às 18:18 (a mesa voltou em ~30 s). O watchdog
continua de reserva: ele reabre o Chrome após 5 min parada.

### 7.5 Classificador do Claude Code bloqueia parar/ligar o bot
Só vale quando um LLM opera a máquina: quem roda o MONSTER LIVE e o `stop-monster.bat` é você.

---

## 8. Regras que não se quebram

1. **Dinheiro em centavos inteiros** (`u64`/`i64`). Nunca `f64` para valor.
2. **Escada ×3**, nunca ×2.
3. **O bot nunca retira ficha da mesa** (ADR 0007). Nada de UNDO/clear no caminho de entrada.
4. **Clique só em coordenada resolvida no pano.** Alvo não achado → aborta (409), nunca clica no escuro.
5. **Intenção gravada antes do clique**; `UNIQUE(strategy_id, spin_id)`.
6. **Congelamento desde 14/11:** sem regra de aposta nova "no calor". Mudança de regra exige
   backtest com o histórico do `monster.db` e um ADR em `docs/adr/`.
7. **Suíte inteira verde** (seção 5) antes de cada MONSTER LIVE.
8. **Commits pequenos** (`fix(capture): ...`, `feat(ui): ...`) e nunca com arquivo de segredo.

---

## 9. Como pedir ao Codex (modelo de prompt)

```
Leia AGENTS.md e docs/runbooks/MANUTENCAO.md antes de tudo.
Problema: <o que você viu, com horário>.
Saída do diagnóstico: <cole aqui a saída de scripts\diagnostico.ps1>.
Trecho do log: <cole as linhas do logs\core-live.log / capture.log perto do horário>.
Regras: siga a seção 8 do MANUTENCAO.md. Primeiro escreva um teste que reproduz o problema e
falha; depois corrija; depois rode TODA a seção 5 e me mostre a saída. Não mude a escada, não
adicione dependência, não toque em config/*.json com segredo. Commit pequeno no final.
```

Se o Codex propuser mexer em algo da seção 8, recuse e peça outra saída.

---

## 10. Pendências (o que ficou para depois)

- **Commits ainda não enviados ao GitHub:** confira com `git log --oneline origin/main..main` e envie com `git push`.
- **Fase 0 de duas mesas (Immersive/Evolution):** refazer o teste com as correções no ar. O
  adaptador da Evolution precisa de sessão própria e id da mesa em cada evento
  (`docs/estudos/2026-12-06-evolution-immersive.md`).
- **Linhas contaminadas no banco:** ~15 giros da Evolution e ~7 giros fantasmas (`live-…-0-11`) de 06/12 madrugada.
  - Afetam só o histórico de 200/500 giros e o mapa de calor.
  - Apagar só com backup do `monster.db` antes.
- **Espelho no celular:** o Console buscaria a foto pelo core (proxy), porque o `:8792` só escuta em loopback.

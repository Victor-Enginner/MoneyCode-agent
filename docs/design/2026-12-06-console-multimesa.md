# MONSTER Multimesa + Console de Operação — desenho

Data: 06/12/2026. Decisões do operador: **duas mesas ao mesmo tempo**, **painel novo primeiro**, **acesso só pelo PC** (celular depois), **só apostas por fora** (coluna, dúzia, cor, alto/baixo, par/ímpar, número repetido → colunas), banca inicial **R$ 80**.

## 1. Mesas alvo

| Mesa | Provedora | Fichas | Estado hoje |
|---|---|---|---|
| Roleta Brasileira | Playtech | 0,10 · 0,20 · 0,50 · 1 · 5 · 10 · 20 · 50 | Operando (MONSTER atual) |
| Immersive Roulette | Evolution | 0,10 · 0,50 · 1 · 5 · 25 · 100 | Nada pronto: página, mensagens e fichas diferentes. Página: `jogatudo.com/pt-BR/game/evolution-live.immersive-roulette` (iframe `…/frontend/evo/r2/`) |

A Immersive **não tem ficha de 0,20**. Coluna a 0,20 vira 2 × 0,10, e a escada ×3 continua decomponível (0,60 = 0,50 + 0,10; 1,80 = 1 + 0,50 + 3 × 0,10).

## 2. Arquitetura

```
                 ┌──────────── Console (React + Vite + TS) ────────────┐
                 │ Operação · Mesa · Ajustes · Análise · Saúde         │
                 └───────┬───────────────────────────────┬─────────────┘
                   HTTP (polling 4 Hz)               HTTP (polling 4 Hz)
                 ┌───────▼────────┐                ┌──────▼─────────┐
                 │ core: brasileira│               │ core: immersive │
                 │ :8791           │               │ :8792           │
                 └───┬────────┬────┘               └───┬────────┬────┘
              captura│   reserva de banca          captura│     │
          ┌──────────▼─┐   ┌──▼──────────────────────────▼──┐ ┌▼───────────┐
          │ sidecar    │   │ SQLite WAL (monster.db)         │ │ sidecar    │
          │ playtech   │   │ spins/intents por mesa          │ │ evolution  │
          │ :8787      │   │ bank_reservations (coordenador) │ │ :8788      │
          └────┬───────┘   └─────────────────────────────────┘ └────┬───────┘
               └───────── Chrome dedicado: 2 abas da Jogatudo ───────┘
```

- **Um core por mesa.** Reaproveita o motor atual (testado, ~190 testes) sem reescrever o loop de 1.700 linhas. Cada core tem porta, sidecar, sessão e escadas próprias, e uma coluna `table_id` no banco.
- **Coordenador de banca no SQLite.** A tabela `bank_reservations` é compartilhada (WAL aguenta os dois processos). Antes de abrir um ciclo, o core reserva, numa transação, o **pior caso do ciclo** (todos os degraus da escada). Só entra se `saldo − reservas das outras mesas ≥ pior caso`. A reserva cai no green ou no estouro. **Gale em andamento nunca é barrado**: a reserva foi feita na abertura do ciclo.
- **Conferência de saldo multimesa.** As duas mesas tiram do mesmo saldo da Jogatudo. A variação de saldo explicada por apostas da outra mesa (pelo ledger compartilhado) deixa de contar como "movimento externo".
- **Sidecar por provedora.** Adaptador `playtech` (o atual) e adaptador `evolution` (novo), cada um com:
  - leitura do número e do estado da rodada ("Place your bets" / "Bets closing" / fechada);
  - leitura do saldo e do bilhete;
  - resolução de alvos de clique e rack de fichas.
- **Configuração única do operador:** `config/operacao.json`, lida pelos dois cores e editada pela aba Ajustes. Substitui a mistura atual de `tuning.json`, `stake.json`, constantes no código e o `risk.toml` que ninguém lê (achado A7 da varredura).

## 3. Console de Operação (frontend novo)

React + Vite + TypeScript + Tailwind, build estático servido pelo core da Brasileira (`:8791/console`). O painel atual continua em `/` até o novo ser aprovado.

| Tela | Conteúdo |
|---|---|
| **Operação** | Cartão por mesa: estado (observando, entrada, gale n, pausada, sem sinal), banca compartilhada e reservas, P&L do dia por mesa, ciclos abertos com degrau e próximo valor. Kill geral e por mesa |
| **Mesa** | Timeline da sessão, estatística no formato da provedora, escada de cada estratégia, **rastro de decisão por giro** (quais padrões dispararam, qual venceu, quais gates barraram e por quê) e diagnóstico de clique (`[EXEC-DIAG]`: bilhete e saldo por cobertura) |
| **Ajustes** (destaque) | Mesas ligadas/desligadas, ficha base por tipo (coluna/dúzia, 1:1), gale máximo por tipo, estratégias por fora com faixas de repetição, stop loss / piso, banca de referência. Mostra o **custo do ciclo inteiro** para cada escolha, antes de salvar |
| **Análise** | Green por degrau, estouros, P&L por estratégia e por mesa, divergências de extrato, giros perdidos |
| **Saúde** | Fontes (fita / WS), sidecars, watchdog, latência do giro ao clique |

O rastro de decisão é o "framework de análise": cada giro vira um registro consultável (`decisions` + `exec_diag`) com o motivo de entrar ou não entrar.

## 4. Fases e portões

| Fase | Entrega | Portão para avançar |
|---|---|---|
| **0** | Commitar as correções de 17/11 (mesa aberta, fichas agrupadas, gale que repete). Testar se a Jogatudo deixa **as duas mesas abertas ao mesmo tempo** na mesma conta | Duas abas ao vivo por 30 min sem derrubar a sessão |
| **1** | `operacao.json` + API de Ajustes + Console (Operação, Mesa, Ajustes, Saúde) na Brasileira | Paridade com o painel atual; Ajustes persistem e valem no próximo giro |
| **2** | Adaptador Evolution: estudo da página ao vivo (só leitura), captura, estado da rodada, saldo/bilhete, fichas | 200 giros lidos sem erro; 50 entradas em **dry-run** com bilhete exato |
| **3** | Core por mesa + coordenador de banca + Console multimesa | 2 h das duas mesas em dry-run; depois live com R$ 80 |
| **4** | Celular | Depois de tudo estável |

## 5. Riscos

1. **Jogatudo ou Evolution podem derrubar a sessão** com dois jogos ao vivo abertos na mesma conta. Isso se testa na Fase 0, antes de construir a Fase 3.
2. **Banca de R$ 80 com duas mesas:** o pior caso de coluna é ~R$ 49,70 por mesa. O coordenador vai segurar a segunda mesa com frequência até a banca crescer. É proteção, não defeito.
3. **A página da Evolution** é desconhecida até o estudo ao vivo. Prazo e viabilidade da Fase 2 dependem dele.
4. **O jogo é −EV:** o multimesa aumenta o volume, e com ele a perda esperada. O ganho real é a disciplina e o controle de risco.

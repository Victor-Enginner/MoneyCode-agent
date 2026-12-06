# ADR 0009: Espelho das mesas no Console (processo próprio, só leitura)

- **Status:** aceito (2026-12-06), pedido do operador: "as duas telas direto ali dentro no console, na aba Mesa".

## Problema

O operador quer ver as mesas dentro do Console, entre a timeline e o mapa de calor.

A mesa não pode ser embutida em `<iframe>`, por três motivos:
- é de outro domínio;
- a sessão logada está só no Chrome dedicado;
- o Console abre em outro navegador.

## Decisão

- **`monster-espelho`** (`sidecar/cmd/espelho`): um processo Go separado, em `127.0.0.1:8792`.
  - `GET /espelho/<mesa>.jpg` tira, sob demanda, a foto da aba da mesa (`Page.captureScreenshot`).
  - A foto é recortada no iframe do jogo e reduzida a no máximo 760 px.
  - Cache de 0,9 s e uma foto por mesa por vez.
  - Mesa sem aba aberta: 404. Chrome fora do ar: 503.
- **Conexão CDP própria e curta por foto**, direto na aba (`/json/list`). Nada de auto-attach, nada de script injetado, nenhum clique.
- **Console:** o painel "Mesas ao vivo" na aba Mesa busca 1 foto por segundo por mesa, e só com a aba do navegador visível. Sem foto, mostra o motivo:
  - aba fechada;
  - espelho fora do ar;
  - imagem parada há N s (escurecida).

  Nunca mostra uma imagem velha como se fosse atual (§10).
- **Supervisão:**
  - `start-monster.ps1` compila e sobe o espelho;
  - o watchdog o reinicia se cair;
  - `stop-monster.bat` encerra.

  Se o espelho falhar, o bot sobe igual: ele não está no caminho de aposta.

## Por que não dentro da captura

- A captura (`monster-capture`) tem uma única conexão CDP, por onde passam os eventos da mesa e os cliques.
- Uma foto de ~15–100 KB nessa conexão atrasaria cliques dentro do orçamento de 3 s (§2) e enche o canal de eventos (que já descarta eventos sob carga: `cdp_event_drop`).
- Uma falha do espelho também não pode derrubar a captura (§1.7). Processo separado isola as duas coisas.

## Custo

- ~90 ms por foto, só enquanto alguém olha a aba Mesa.
- Sem dependência nova: usa `gorilla/websocket`, que o sidecar já tem.
- Celular (Fase 4): o Console precisará buscar a foto pelo core (proxy), já que `:8792` só escuta em loopback.

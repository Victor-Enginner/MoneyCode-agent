// SPDX-License-Identifier: Apache-2.0
// Tela Operação: um cartão por mesa (ao vivo ou desligada), banca compartilhada e proteções.
import { usePoll, type Ajustes, type SaudeResp, type Tick } from '../api';
import { ago, brl, DASH, ESTADO_INFO } from '../fmt';
import { Bola, Painel, Stat, Vazio } from '../ui';

export default function Operacao(props: { tick: Tick | null; saude: SaudeResp | null }) {
  const aj = usePoll<Ajustes>('/api/ajustes', 15000);
  const mesas = aj.data?.mesas ?? [];
  const op = aj.data?.operacao;

  return (
    <div className="grid gap-4 xl:grid-cols-[1fr_340px]">
      <div className="grid gap-4 lg:grid-cols-2">
        {mesas.length === 0 && (
          <Painel titulo="Mesas">
            <Vazio>{aj.error ? `Não consegui ler /api/ajustes (${aj.error}).` : 'Carregando mesas…'}</Vazio>
          </Painel>
        )}
        {mesas.map((m) => {
          const ligada = op?.mesas.find((x) => x.id === m.id)?.ligada ?? false;
          // Fase 1: só a Brasileira tem core próprio; o tick é dela.
          const aoVivo = ligada && m.id === 'brasileira';
          return aoVivo ? (
            <CartaoAoVivo key={m.id} nome={m.nome} provedora={m.provedora} tick={props.tick} saude={props.saude} />
          ) : (
            <Painel key={m.id} titulo={`${m.nome} · ${m.provedora}`}>
              <div className="flex min-h-40 flex-col items-center justify-center gap-2 text-center">
                <span className="text-xs font-semibold uppercase tracking-[0.15em] text-muted">Desligada</span>
                <p className="max-w-xs text-xs text-muted">
                  {m.pronta
                    ? 'Ligue em Ajustes para o bot operar nesta mesa.'
                    : 'Ainda sem adaptador de captura e clique. Entra na Fase 2 (estudo da página ao vivo).'}
                </p>
              </div>
            </Painel>
          );
        })}
      </div>

      <div className="grid content-start gap-4">
        <Painel titulo="Banca compartilhada">
          <div className="grid grid-cols-2 gap-3">
            <Stat rotulo="Saldo na mesa" valor={brl(props.tick?.session.bankroll_cents)} grande />
            <Stat
              rotulo="P&L da sessão"
              valor={brl(props.tick?.session.pnl_cents, true)}
              tom={(props.tick?.session.pnl_cents ?? 0) < 0 ? 'bad' : (props.tick?.session.pnl_cents ?? 0) > 0 ? 'ok' : undefined}
              grande
            />
            <Stat rotulo="Reservado por ciclos" valor={DASH} />
            <Stat rotulo="Divergências de extrato" valor={props.tick?.session.divergence_count ?? DASH} />
          </div>
          <p className="mt-3 text-[11px] leading-relaxed text-muted">
            A reserva de banca entre mesas chega na Fase 3. Até lá, uma mesa só.
          </p>
        </Painel>
        <Painel titulo="Proteções">
          {aj.data ? (
            <ul className="grid gap-1.5 text-xs">
              <li className="flex justify-between gap-2">
                <span className="text-muted">Banca zerada para tudo abaixo de</span>
                <span className="num">{brl(aj.data.protecao.banca_zerada_cents)}</span>
              </li>
              <li className="flex justify-between gap-2">
                <span className="text-muted">Volta a operar a partir de</span>
                <span className="num">{brl(aj.data.protecao.rearma_cents)}</span>
              </li>
              <li className="flex justify-between gap-2">
                <span className="text-muted">Piso móvel liga em</span>
                <span className="num">{brl(aj.data.protecao.piso_liga_cents)}</span>
              </li>
              <li className="flex justify-between gap-2">
                <span className="text-muted">Piso protege do melhor valor</span>
                <span className="num">{aj.data.protecao.piso_pct}%</span>
              </li>
              <li className="flex justify-between gap-2">
                <span className="text-muted">Stop win</span>
                <span className="num">{aj.data.protecao.stop_win ? 'ligado' : 'sem stop win'}</span>
              </li>
            </ul>
          ) : (
            <Vazio>{DASH}</Vazio>
          )}
        </Painel>
      </div>
    </div>
  );
}

function CartaoAoVivo(props: { nome: string; provedora: string; tick: Tick | null; saude: SaudeResp | null }) {
  const t = props.tick;
  const s = t?.session;
  const estado = ESTADO_INFO[s?.state ?? ''];
  const passo = t?.ladder.current_step ?? 0;
  const proximo = passo > 0 ? t?.ladder.rows.find((r) => r.step === passo + 1) : undefined;
  const janela = s?.remaining_window_ms ?? null;
  return (
    <Painel
      titulo={`${props.nome} · ${props.provedora}`}
      extra={
        <span className={`text-xs font-semibold ${estado?.cor ?? 'text-muted'}`}>
          <span aria-hidden>{estado?.glifo ?? '●'} </span>
          {estado?.rotulo ?? s?.state ?? DASH}
        </span>
      }
    >
      <div className="grid grid-cols-3 gap-3">
        <Stat rotulo="Aposta na mesa" valor={brl(s?.table_bet_cents)} />
        <Stat rotulo="Cobertura" valor={s?.active_cover_label ?? DASH} />
        <Stat rotulo="Janela" valor={janela === null ? DASH : `${(janela / 1000).toFixed(1)} s`} tom={janela !== null && janela < 2000 ? 'bad' : undefined} />
        <Stat rotulo="Degrau" valor={passo > 0 ? `${passo} de ${t?.ladder.max_steps ?? DASH}` : 'sem ciclo'} tom={passo >= 3 ? 'warn' : undefined} />
        <Stat rotulo="Próximo gale (por cobertura)" valor={proximo ? brl(proximo.stake_per_cover_cents) : DASH} />
        <Stat rotulo="Último resultado" valor={brl(s?.last_win_cents, true)} tom={(s?.last_win_cents ?? 0) < 0 ? 'bad' : (s?.last_win_cents ?? 0) > 0 ? 'ok' : undefined} />
      </div>
      {s?.banner_detail && <p className="mt-3 rounded border border-line bg-panel-2 px-2 py-1.5 text-xs">{s.banner_detail}</p>}
      <div className="mt-3">
        <div className="mb-1.5 flex items-center justify-between text-[10px] uppercase tracking-[0.1em] text-muted">
          <span>Últimos giros (mais recente à esquerda)</span>
          <span>{t?.spins[0] ? ago(t.spins[0].ts) : DASH}</span>
        </div>
        <div className="flex flex-wrap gap-1.5">
          {(t?.spins ?? []).slice(0, 14).map((g) => (
            <Bola key={g.spin_id} n={g.number} marcado={g.triggered_matcher} pequena />
          ))}
          {(t?.spins.length ?? 0) === 0 && <span className="text-xs text-muted">{DASH}</span>}
        </div>
      </div>
      {props.saude && props.saude.saude.captura !== 'ok' && (
        <p className="mt-3 text-xs text-warn" role="status">
          Captura {props.saude.saude.captura}: o bot não entra sem leitura viva da mesa.
        </p>
      )}
    </Painel>
  );
}

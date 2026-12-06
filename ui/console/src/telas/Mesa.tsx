// SPDX-License-Identifier: Apache-2.0
// Tela Mesa: timeline, mesas ao vivo, mapa de calor, escada viva e rastro de decisão por giro (por que entrou ou não).
import { useState } from 'react';
import type { Tick } from '../api';
import { brl, corNumero, DASH, hora } from '../fmt';
import { Bola, Painel, Vazio } from '../ui';
import EspelhoMesas from './EspelhoMesas';

const ABAS = ['Decisões', 'Fichas', 'Órfãos', 'Erros'] as const;

const DECISAO: Record<string, { rotulo: string; cor: string }> = {
  placed: { rotulo: 'ENTROU', cor: 'text-info border-info/50' },
  won: { rotulo: 'GREEN', cor: 'text-ok border-ok/50' },
  lost: { rotulo: 'RED', cor: 'text-bad border-bad/50' },
  skipped: { rotulo: 'PASSOU', cor: 'text-muted border-line-2' },
  aborted: { rotulo: 'ABORTOU', cor: 'text-warn border-warn/50' },
  orphan: { rotulo: 'ÓRFÃ', cor: 'text-warn border-warn/50' },
};

export default function Mesa(props: { tick: Tick | null }) {
  const t = props.tick;
  const [aba, setAba] = useState<(typeof ABAS)[number]>('Decisões');
  const [soEntradas, setSoEntradas] = useState(false);
  const heat = t?.heat;
  const maxHeat = heat ? Math.max(1, ...heat.counts) : 1;
  const decisoes = (t?.decisions ?? []).filter((d) => !soEntradas || d.decision !== 'skipped');

  return (
    <div className="grid gap-4 xl:grid-cols-[440px_1fr]">
      <div className="grid content-start gap-4">
        <Painel titulo="Timeline da sessão" extra={<span className="text-[10px] text-muted">● amarelo = disparou padrão</span>}>
          <div className="grid grid-cols-10 gap-1.5">
            {(t?.spins ?? []).map((g) => (
              <Bola key={g.spin_id} n={g.number} marcado={g.triggered_matcher} />
            ))}
          </div>
          {(t?.spins.length ?? 0) === 0 && <Vazio>Nenhum giro nesta sessão.</Vazio>}
        </Painel>

        <EspelhoMesas />

        <Painel titulo={`Mapa de calor · ${heat?.spins ?? DASH} giros`}>
          {heat ? (
            <div className="grid grid-cols-[auto_repeat(12,1fr)] gap-1">
              <div className="row-span-3 flex items-center">
                <Celula n={0} c={heat.counts[0] ?? 0} max={maxHeat} alto />
              </div>
              {[3, 2, 1].map((linha) =>
                Array.from({ length: 12 }, (_, i) => i * 3 + linha).map((n) => <Celula key={n} n={n} c={heat.counts[n] ?? 0} max={maxHeat} />),
              )}
            </div>
          ) : (
            <Vazio>{DASH}</Vazio>
          )}
        </Painel>

        <Painel titulo="Escada (coluna/dúzia)">
          <table className="num w-full text-xs">
            <thead>
              <tr className="text-left text-[10px] uppercase tracking-wider text-muted">
                <th className="pb-1 font-medium">Degrau</th>
                <th className="pb-1 text-right font-medium">Ficha/cob.</th>
                <th className="pb-1 text-right font-medium">Exposição</th>
                <th className="pb-1 text-right font-medium">Perda acum.</th>
              </tr>
            </thead>
            <tbody>
              {(t?.ladder.rows ?? []).map((r) => (
                <tr key={r.step} className={r.active ? 'bg-warn/15 text-warn' : ''}>
                  <td className="py-0.5">{r.active ? `▶ ${r.step}` : r.step}</td>
                  <td className="py-0.5 text-right">{brl(r.stake_per_cover_cents)}</td>
                  <td className="py-0.5 text-right">{brl(r.exposure_cents)}</td>
                  <td className="py-0.5 text-right">{brl(r.cum_loss_cents)}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <p className="mt-2 text-[11px] text-muted">Sem a ficha de proteção do 0. O custo real do ciclo, com o 0, está em Ajustes.</p>
        </Painel>
      </div>

      <Painel
        titulo="Rastro de decisão"
        extra={
          <div className="flex items-center gap-1" role="tablist" aria-label="Registros">
            {ABAS.map((a) => (
              <button
                key={a}
                type="button"
                role="tab"
                aria-selected={aba === a}
                onClick={() => setAba(a)}
                className={`rounded px-2 py-0.5 text-[11px] font-semibold ${aba === a ? 'bg-fg text-bg' : 'text-muted hover:text-fg'}`}
              >
                {a}
                {a === 'Órfãos' && (t?.orphans.length ?? 0) > 0 && <span className="ml-1 text-warn">{t?.orphans.length}</span>}
              </button>
            ))}
          </div>
        }
      >
        {aba === 'Decisões' && (
          <>
            <label className="mb-2 flex w-fit cursor-pointer items-center gap-2 text-xs text-muted">
              <input type="checkbox" checked={soEntradas} onChange={(e) => setSoEntradas(e.target.checked)} className="accent-current" />
              Esconder os giros em que só observou
            </label>
            <ol className="grid gap-1">
              {decisoes.map((d) => {
                const info = DECISAO[d.decision] ?? { rotulo: d.decision.toUpperCase(), cor: 'text-muted border-line-2' };
                return (
                  <li key={d.id} className="grid grid-cols-[64px_76px_1fr] items-start gap-2 border-b border-line/60 py-1.5 text-xs last:border-0">
                    <span className="num text-muted">{hora(d.ts)}</span>
                    <span className={`num w-fit rounded border px-1.5 text-[10px] font-bold ${info.cor}`}>{info.rotulo}</span>
                    <div className="min-w-0">
                      <div className="font-semibold">{d.strategy_id}</div>
                      <div className="text-muted">{d.reason ?? DASH}</div>
                    </div>
                  </li>
                );
              })}
            </ol>
            {decisoes.length === 0 && <Vazio>Nenhuma decisão registrada.</Vazio>}
          </>
        )}
        {aba === 'Fichas' && (
          <Tabela
            cab={['Entrada', 'Cobertura', 'Valor', 'Confirmada', 'Latência']}
            linhas={(t?.fills ?? []).map((f) => [
              `#${f.intent_id}`,
              f.cover,
              brl(f.stake_cents),
              f.acked ? 'sim' : 'NÃO',
              f.latency_ms === null ? DASH : `${f.latency_ms} ms`,
            ])}
          />
        )}
        {aba === 'Órfãos' && (
          <Tabela
            cab={['Entrada', 'Estratégia', 'Valor', 'Situação']}
            linhas={(t?.orphans ?? []).map((o) => [`#${o.intent_id}`, o.strategy_id, brl(o.stake_cents), o.reconcile_status])}
          />
        )}
        {aba === 'Erros' && (
          <Tabela cab={['Hora', 'Tipo', 'Detalhe']} linhas={(t?.errors ?? []).map((e) => [hora(e.ts), e.kind, e.detail])} />
        )}
      </Painel>
    </div>
  );
}

function Celula(props: { n: number; c: number; max: number; alto?: boolean }) {
  const forca = props.c / props.max;
  return (
    <div
      className={`relative flex ${props.alto ? 'h-full min-h-24 w-7' : 'h-7'} flex-col items-center justify-center overflow-hidden rounded-sm text-[10px] ${corNumero(props.n)}`}
      title={`${props.n}: ${props.c} vezes`}
    >
      <span className="absolute bottom-0 left-0 h-[3px] bg-warn" style={{ width: `${Math.round(forca * 100)}%` }} aria-hidden />
      <span className="num relative font-semibold">{props.n}</span>
      <span className="num relative text-[9px] opacity-90">{props.c}</span>
    </div>
  );
}

function Tabela(props: { cab: string[]; linhas: (string | number)[][] }) {
  if (props.linhas.length === 0) return <Vazio>Nada registrado.</Vazio>;
  return (
    <div className="overflow-x-auto">
      <table className="num w-full text-xs">
        <thead>
          <tr className="text-left text-[10px] uppercase tracking-wider text-muted">
            {props.cab.map((c) => (
              <th key={c} className="pb-1 pr-3 font-medium">
                {c}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {props.linhas.map((l, i) => (
            <tr key={i} className="border-t border-line/60 align-top">
              {l.map((v, j) => (
                <td key={j} className="break-all py-1 pr-3">
                  {v}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

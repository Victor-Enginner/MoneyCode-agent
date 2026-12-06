// SPDX-License-Identifier: Apache-2.0
// Contratos das APIs do core (:8791) e hooks de leitura. Campo sem fonte = null, e a tela mostra "—".
import { useCallback, useEffect, useRef, useState } from 'react';

export type Led = 'ok' | 'warn' | 'bad' | 'off';
export type BetKind = 'coluna' | 'duzia' | 'um_pra_um' | 'numero';

export interface Tick {
  seq: number;
  session: {
    state: string;
    uptime_sec: number | null;
    bankroll_cents: number | null;
    pnl_cents: number | null;
    table_bet_cents: number | null;
    last_win_cents: number | null;
    active_cover_label: string | null;
    cover_numbers: number[];
    exposure_cents: number | null;
    remaining_window_ms: number | null;
    banner_detail: string | null;
    divergence_count: number;
    /** O bot está clicando agora (rótulo da entrada); null = mãos livres na mesa. */
    betting_now?: string | null;
  };
  spins: { spin_id: string; number: number; column: number; dozen: number; ts: number; source: string; triggered_matcher: boolean }[];
  ladder: {
    current_step: number | null;
    max_steps: number | null;
    rows: { step: number; stake_per_cover_cents: number; exposure_cents: number; cum_loss_cents: number; active: boolean }[];
  };
  decisions: { id: number; spin_id: string; ts: number; strategy_id: string; confidence: number | null; decision: string; reason: string | null }[];
  fills: { id: number; intent_id: number; cover: string; stake_cents: number; acked: boolean; latency_ms: number | null }[];
  orphans: { intent_id: number; spin_id: string; strategy_id: string; stake_cents: number; reconcile_status: string }[];
  errors: { id: number; kind: string; detail: string; ts: number }[];
  heat: { spins: number; counts: number[] } | null;
}

export interface Faixa {
  min: number;
  max: number;
}

export interface Padroes {
  coluna: Faixa;
  duzia: Faixa;
  cor: Faixa;
  alto_baixo: Faixa;
  par_impar: Faixa;
  disabled: string[];
}

export interface Operacao {
  v: number;
  mesas: { id: string; ligada: boolean }[];
  fichas: { por_fora_cents: number; numero_cents: number };
  apenas_por_fora: boolean;
  padroes: Padroes;
}

export interface Degrau {
  degrau: number;
  ficha_cents: number;
  total_cents: number;
  acumulado_cents: number;
  exposicao_cents: number;
}

export interface Ciclo {
  tipo: BetKind;
  degraus: Degrau[];
  pior_caso_cents: number;
  alcance: number;
}

export interface Ajustes {
  operacao: Operacao;
  mesas: { id: string; nome: string; provedora: string; fichas_cents: number[]; pronta: boolean }[];
  estrategias: { id: string; nome: string; tipo: BetKind; desligada_pelo_operador: boolean; ativa: boolean }[];
  fichas_permitidas: number[];
  custos: Record<string, Ciclo[]>;
  sequencias_padrao: Omit<Padroes, 'disabled'>;
  banca_cents: number;
  max_exposure_pct: number;
  protecao: { banca_zerada_cents: number; rearma_cents: number; piso_liga_cents: number; piso_pct: number; stop_win: boolean };
}

export interface SaudeResp {
  core: { modo: 'live' | 'dry-run'; parado: boolean; uptime_sec: number };
  saude: {
    medido_em: number;
    sidecar: { status: string; total_spins: number; last_event_at: number } | null;
    chrome: { playtech: number; evolution: number } | null;
    ultimo_giro_ts: number | null;
    captura: 'ok' | 'parado' | 'degradado' | 'fora';
  };
}

/** Lê uma rota em intervalo fixo. `stale` liga quando a última leitura boa passou de 3 intervalos. */
export function usePoll<T>(url: string | null, everyMs: number) {
  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [lastOk, setLastOk] = useState<number | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const busy = useRef(false);

  const load = useCallback(async () => {
    if (!url || busy.current) return;
    busy.current = true;
    const ctl = new AbortController();
    const timer = window.setTimeout(() => ctl.abort(), Math.max(1500, everyMs * 2));
    try {
      const r = await fetch(url, { signal: ctl.signal, cache: 'no-store' });
      if (!r.ok) throw new Error(`HTTP ${r.status}`);
      setData((await r.json()) as T);
      setError(null);
      setLastOk(Date.now());
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      window.clearTimeout(timer);
      busy.current = false;
    }
  }, [url, everyMs]);

  useEffect(() => {
    if (!url) return;
    void load();
    const id = window.setInterval(() => {
      setNow(Date.now());
      void load();
    }, everyMs);
    return () => window.clearInterval(id);
  }, [url, everyMs, load]);

  const stale = lastOk === null ? error !== null : now - lastOk > everyMs * 3 + 1000;
  return { data, error, stale, reload: load };
}

export interface PostResult<T> {
  ok: boolean;
  status: number;
  body: T & { ok?: boolean; error?: string; warning?: string | null };
}

export async function postJson<T>(url: string, payload: unknown): Promise<PostResult<T>> {
  const r = await fetch(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  });
  const body = (await r.json().catch(() => ({ ok: false, error: `HTTP ${r.status}` }))) as PostResult<T>['body'];
  return { ok: r.ok && body.ok !== false, status: r.status, body };
}

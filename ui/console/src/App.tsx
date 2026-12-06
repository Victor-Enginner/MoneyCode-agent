// SPDX-License-Identifier: Apache-2.0
// Casca do Console: barra de estado, kill switch sempre à vista e as quatro telas (rota por hash).
import { useEffect, useRef, useState } from 'react';
import { postJson, usePoll, type SaudeResp, type Tick } from './api';
import { brl, ESTADO_INFO } from './fmt';
import Operacao from './telas/Operacao';
import Mesa from './telas/Mesa';
import Ajustes from './telas/Ajustes';
import Saude from './telas/Saude';

const TELAS = [
  { id: 'operacao', nome: 'Operação' },
  { id: 'mesa', nome: 'Mesa' },
  { id: 'ajustes', nome: 'Ajustes' },
  { id: 'saude', nome: 'Saúde' },
] as const;
type TelaId = (typeof TELAS)[number]['id'];

function telaDoHash(): TelaId {
  const h = window.location.hash.replace(/^#\/?/, '');
  return (TELAS.find((t) => t.id === h)?.id ?? 'operacao') as TelaId;
}

// Segura o aviso um pouco depois do último clique: a ficha ainda anima no pano e o operador
// precisa de um instante para ver que pode voltar a apostar.
const AVISO_SEGURA_MS = 1500;

/** Rótulo da entrada que o bot está clicando agora, mantido por AVISO_SEGURA_MS após terminar. */
function useApostandoAgora(rotulo: string | null | undefined): string | null {
  const [visivel, setVisivel] = useState<string | null>(null);
  const ultimo = useRef<string | null>(null);
  useEffect(() => {
    if (rotulo) {
      ultimo.current = rotulo;
      setVisivel(rotulo);
      return;
    }
    if (!ultimo.current) return;
    const id = window.setTimeout(() => {
      ultimo.current = null;
      setVisivel(null);
    }, AVISO_SEGURA_MS);
    return () => window.clearTimeout(id);
  }, [rotulo]);
  return visivel;
}

const CAPTURA: Record<string, { rotulo: string; cor: string }> = {
  ok: { rotulo: 'Captura ok', cor: 'bg-ok' },
  parado: { rotulo: 'Fita parada', cor: 'bg-warn' },
  degradado: { rotulo: 'Captura degradada', cor: 'bg-warn' },
  fora: { rotulo: 'Captura fora', cor: 'bg-bad' },
};

export default function App() {
  const [tela, setTela] = useState<TelaId>(telaDoHash);
  const tick = usePoll<Tick>('/api/tick', 250);
  const saude = usePoll<SaudeResp>('/api/saude', 2000);
  const [acao, setAcao] = useState<string | null>(null);
  const [confirmaRetomar, setConfirmaRetomar] = useState(false);

  useEffect(() => {
    const on = () => setTela(telaDoHash());
    window.addEventListener('hashchange', on);
    return () => window.removeEventListener('hashchange', on);
  }, []);

  useEffect(() => {
    if (!confirmaRetomar) return;
    const id = window.setTimeout(() => setConfirmaRetomar(false), 4000);
    return () => window.clearTimeout(id);
  }, [confirmaRetomar]);

  const s = tick.data?.session;
  const offline = tick.stale || (tick.data === null && tick.error !== null);
  const estado = offline ? { rotulo: 'Core offline', glifo: '✖', cor: 'text-bad' } : ESTADO_INFO[s?.state ?? ''] ?? { rotulo: s?.state ?? '—', glifo: '●', cor: 'text-muted' };
  const parado = saude.data?.core.parado ?? false;
  const cap = saude.data ? CAPTURA[saude.data.saude.captura] : null;
  const apostando = useApostandoAgora(offline ? null : s?.betting_now);

  async function comando(rota: 'kill' | 'resume') {
    setAcao(rota === 'kill' ? 'Parando…' : 'Retomando…');
    try {
      const r = await postJson<object>(`/api/${rota}`, {});
      setAcao(r.ok ? (rota === 'kill' ? 'Executor parado. A captura continua.' : 'Executor retomado.') : `Falhou: ${r.body.error ?? r.status}`);
      void saude.reload();
    } catch {
      setAcao('Core não respondeu.');
    }
    setConfirmaRetomar(false);
  }

  return (
    <div className="fui-grid flex min-h-full flex-col">
      <header className="border-b border-line bg-bg/95">
        <div className="flex flex-wrap items-center gap-x-6 gap-y-2 px-4 py-2.5">
          <div className="flex items-baseline gap-2">
            <span className="text-sm font-bold tracking-[0.25em]">MONSTER</span>
            <span className="text-[10px] uppercase tracking-[0.2em] text-muted">Console</span>
          </div>
          <div className={`flex items-center gap-1.5 text-xs font-semibold ${estado.cor}`} aria-live="polite">
            <span aria-hidden>{estado.glifo}</span>
            {estado.rotulo}
          </div>
          {saude.data && (
            <span
              className={`num rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase ${
                saude.data.core.modo === 'live' ? 'border-bad/60 text-bad' : 'border-info/60 text-info'
              }`}
            >
              {saude.data.core.modo === 'live' ? 'Dinheiro real' : 'Dry-run'}
            </span>
          )}
          {cap && (
            <a href="#/saude" className="flex items-center gap-1.5 text-xs text-muted hover:text-fg">
              <span className={`h-2 w-2 rounded-full ${cap.cor}`} aria-hidden />
              {cap.rotulo}
            </a>
          )}
          <div className="ml-auto flex items-center gap-5">
            <div className="text-right">
              <div className="text-[10px] uppercase tracking-[0.1em] text-muted">Banca</div>
              <div className="num text-sm">{brl(s?.bankroll_cents)}</div>
            </div>
            <div className="text-right">
              <div className="text-[10px] uppercase tracking-[0.1em] text-muted">P&amp;L sessão</div>
              <div className={`num text-sm ${(s?.pnl_cents ?? 0) < 0 ? 'text-bad' : (s?.pnl_cents ?? 0) > 0 ? 'text-ok' : ''}`}>
                {brl(s?.pnl_cents, true)}
              </div>
            </div>
            {parado ? (
              <button
                type="button"
                onClick={() => (confirmaRetomar ? void comando('resume') : setConfirmaRetomar(true))}
                className={`rounded border px-3 py-1.5 text-xs font-bold uppercase tracking-wider ${
                  confirmaRetomar ? 'border-warn bg-warn/20 text-warn' : 'border-ok/60 text-ok hover:bg-ok/10'
                }`}
              >
                {confirmaRetomar ? 'Confirmar retomada' : 'Retomar'}
              </button>
            ) : (
              <button
                type="button"
                onClick={() => void comando('kill')}
                className="rounded border border-bad bg-bad/15 px-3 py-1.5 text-xs font-bold uppercase tracking-wider text-bad hover:bg-bad/25"
                title="Para o executor na hora. A captura continua viva."
              >
                ■ Parar bot
              </button>
            )}
          </div>
        </div>
        <nav className="flex gap-1 px-3" aria-label="Telas">
          {TELAS.map((t) => {
            const ativo = tela === t.id;
            const destaque = t.id === 'ajustes';
            return (
              <a
                key={t.id}
                href={`#/${t.id}`}
                aria-current={ativo ? 'page' : undefined}
                className={`-mb-px border-b-2 px-3 py-2 text-xs font-semibold uppercase tracking-[0.12em] ${
                  ativo
                    ? destaque
                      ? 'border-warn text-warn'
                      : 'border-fg text-fg'
                    : destaque
                      ? 'border-transparent text-warn/80 hover:text-warn'
                      : 'border-transparent text-muted hover:text-fg'
                }`}
              >
                {destaque && <span aria-hidden>⚙ </span>}
                {t.nome}
              </a>
            );
          })}
        </nav>
      </header>

      {apostando && (
        <div className="border-b-2 border-warn bg-warn/15 px-4 py-3 text-warn" role="alert" aria-live="assertive">
          <div className="text-base font-bold uppercase tracking-[0.15em]">✋ Bot apostando — não toque na mesa</div>
          <div className="num mt-0.5 text-xs text-fg">
            {apostando} · espere as fichas dele aparecerem no pano para colocar as suas
          </div>
        </div>
      )}
      {acao && (
        <div className="flex items-center justify-between border-b border-line bg-panel-2 px-4 py-1.5 text-xs" role="status">
          <span>{acao}</span>
          <button type="button" className="text-muted hover:text-fg" onClick={() => setAcao(null)} aria-label="Fechar aviso">
            ✕
          </button>
        </div>
      )}
      {offline && (
        <div className="border-b border-bad/40 bg-bad/10 px-4 py-2 text-xs text-bad" role="alert">
          O core em 127.0.0.1:8791 não responde{tick.error ? ` (${tick.error})` : ''}. Os números abaixo são da última leitura.
        </div>
      )}

      <main className="flex-1 p-4">
        {tela === 'operacao' && <Operacao tick={tick.data} saude={saude.data} />}
        {tela === 'mesa' && <Mesa tick={tick.data} />}
        {tela === 'ajustes' && <Ajustes bancaAoVivo={s?.bankroll_cents ?? null} />}
        {tela === 'saude' && <Saude saude={saude.data} erro={saude.error} tick={tick.data} />}
      </main>
    </div>
  );
}

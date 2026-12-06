// SPDX-License-Identifier: Apache-2.0
// Tela Ajustes: tudo que o operador configura (mesas, ficha, estratégias, faixas), com o custo do
// ciclo inteiro e o alcance da banca ANTES de salvar. Grava em config/operacao.json via POST /api/ajustes.
import { useCallback, useEffect, useMemo, useState } from 'react';
import { postJson, type Ajustes as AjustesDto, type BetKind, type Ciclo, type Faixa, type Operacao } from '../api';
import { brl, DASH, ficha, TIPO_NOME } from '../fmt';
import { Interruptor, Painel, Vazio } from '../ui';

const FAIXA_DE: Record<string, keyof Omit<Operacao['padroes'], 'disabled'>> = {
  quebra_permanencia_coluna: 'coluna',
  quebra_permanencia_duzia: 'duzia',
  quebra_cor_6x: 'cor',
  quebra_alto_baixo_6x: 'alto_baixo',
  quebra_par_impar_6x: 'par_impar',
};

const ORDEM_TIPOS: BetKind[] = ['coluna', 'duzia', 'um_pra_um', 'numero'];

export default function Ajustes(props: { bancaAoVivo: number | null }) {
  const [aj, setAj] = useState<AjustesDto | null>(null);
  const [rascunho, setRascunho] = useState<Operacao | null>(null);
  const [erroLeitura, setErroLeitura] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  const [retorno, setRetorno] = useState<{ ok: boolean; texto: string } | null>(null);
  const [bancaRef, setBancaRef] = useState<number>(() => (props.bancaAoVivo && props.bancaAoVivo > 0 ? props.bancaAoVivo : 8000));

  const carregar = useCallback(
    async (banca: number, resetaRascunho: boolean) => {
      try {
        const r = await fetch(`/api/ajustes?banca=${Math.max(0, Math.round(banca))}`, { cache: 'no-store' });
        if (!r.ok) throw new Error(`HTTP ${r.status}`);
        const d = (await r.json()) as AjustesDto;
        setAj(d);
        if (resetaRascunho) setRascunho(structuredClone(d.operacao));
        setErroLeitura(null);
      } catch (e) {
        setErroLeitura(e instanceof Error ? e.message : String(e));
      }
    },
    [],
  );

  useEffect(() => {
    void carregar(bancaRef, true);
    // só no primeiro carregamento; a banca de referência recarrega abaixo sem tocar no rascunho
  }, []);

  useEffect(() => {
    const id = window.setTimeout(() => void carregar(bancaRef, false), 350);
    return () => window.clearTimeout(id);
  }, [bancaRef, carregar]);

  const sujo = useMemo(() => aj !== null && rascunho !== null && JSON.stringify(aj.operacao) !== JSON.stringify(rascunho), [aj, rascunho]);

  if (!aj || !rascunho) {
    return (
      <Painel titulo="Ajustes">
        <Vazio>{erroLeitura ? `Não consegui ler /api/ajustes (${erroLeitura}).` : 'Carregando…'}</Vazio>
      </Painel>
    );
  }

  const r = rascunho;
  const ciclos = aj.custos[String(r.fichas.por_fora_cents)] ?? [];
  const desligada = (id: string) => r.padroes.disabled.includes(id);
  const muda = (f: (o: Operacao) => void) =>
    setRascunho((atual) => {
      if (!atual) return atual;
      const novo = structuredClone(atual);
      f(novo);
      return novo;
    });

  async function salvar() {
    setSalvando(true);
    setRetorno(null);
    try {
      const res = await postJson<AjustesDto>('/api/ajustes', r);
      if (res.ok) {
        setRetorno({ ok: true, texto: res.body.warning ? `Salvo, com aviso: ${res.body.warning}` : 'Salvo. Vale a partir do próximo giro.' });
        await carregar(bancaRef, true);
      } else {
        setRetorno({ ok: false, texto: res.body.error ?? `Recusado (HTTP ${res.status}).` });
      }
    } catch {
      setRetorno({ ok: false, texto: 'O core não respondeu. Nada foi salvo.' });
    } finally {
      setSalvando(false);
    }
  }

  return (
    <div className="grid gap-4 pb-16">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-lg font-semibold">Ajustes</h1>
          <p className="text-xs text-muted">Tudo que o bot usa para decidir. Nada muda até você salvar.</p>
        </div>
        <label className="flex items-center gap-2 text-xs text-muted">
          Banca de referência para as contas
          <span className="num flex items-center rounded border border-line-2 bg-panel-2 px-2">
            R$
            <input
              type="number"
              min={0}
              step={10}
              value={Math.round(bancaRef / 100)}
              onChange={(e) => setBancaRef(Math.max(0, Number(e.target.value) || 0) * 100)}
              className="w-20 bg-transparent px-1 py-1 text-right text-fg outline-none"
              aria-label="Banca de referência em reais"
            />
          </span>
          {props.bancaAoVivo !== null && props.bancaAoVivo > 0 && (
            <button type="button" className="rounded border border-line-2 px-2 py-1 hover:text-fg" onClick={() => setBancaRef(props.bancaAoVivo ?? 0)}>
              usar a da mesa ({brl(props.bancaAoVivo)})
            </button>
          )}
        </label>
      </div>

      <div className="grid gap-4 lg:grid-cols-2">
        <Painel titulo="Mesas">
          <ul className="grid gap-2">
            {aj.mesas.map((m) => {
              const ligada = r.mesas.find((x) => x.id === m.id)?.ligada ?? false;
              return (
                <li key={m.id} className="flex items-center justify-between gap-3 rounded border border-line bg-panel-2 px-3 py-2">
                  <div>
                    <div className="text-sm font-semibold">{m.nome}</div>
                    <div className="text-[11px] text-muted">
                      {m.provedora} · fichas <span className="num">{m.fichas_cents.map(ficha).join(' · ')}</span>
                      {!m.pronta && <span className="text-warn"> · sem adaptador (Fase 2)</span>}
                    </div>
                  </div>
                  <Interruptor
                    ligado={ligada}
                    rotulo={`Mesa ${m.nome}`}
                    desabilitado={!m.pronta}
                    motivo={m.pronta ? undefined : 'Entra na Fase 2'}
                    onChange={(v) =>
                      muda((o) => {
                        const x = o.mesas.find((y) => y.id === m.id);
                        if (x) x.ligada = v;
                      })
                    }
                  />
                </li>
              );
            })}
          </ul>
        </Painel>

        <Painel titulo="O que o bot aposta">
          <div className="flex items-center justify-between gap-3 rounded border border-line bg-panel-2 px-3 py-2">
            <div>
              <div className="text-sm font-semibold">Só apostas por fora</div>
              <div className="text-[11px] text-muted">Colunas, dúzias e 1:1. Estratégias de número ficam desligadas.</div>
            </div>
            <Interruptor ligado={r.apenas_por_fora} rotulo="Só apostas por fora" onChange={(v) => muda((o) => void (o.apenas_por_fora = v))} />
          </div>
          {!r.apenas_por_fora && (
            <div className="mt-3">
              <div className="mb-1 text-[11px] text-muted">Lucro alvo por ciclo de número</div>
              <Fichas valores={aj.fichas_permitidas} atual={r.fichas.numero_cents} onChange={(v) => muda((o) => void (o.fichas.numero_cents = v))} rotulo="Lucro alvo de número" />
            </div>
          )}
        </Painel>
      </div>

      <Painel titulo="Ficha de entrada por fora" destaque>
        <div className="mb-3 flex flex-wrap items-center gap-3">
          <Fichas valores={aj.fichas_permitidas} atual={r.fichas.por_fora_cents} onChange={(v) => muda((o) => void (o.fichas.por_fora_cents = v))} rotulo="Ficha por cobertura" />
          <span className="text-[11px] text-muted">por cobertura · o 1:1 usa no mínimo 0,40 · trocar a ficha passa pelo Monte Carlo ao salvar</span>
        </div>
        <div className="grid gap-3 md:grid-cols-3">
          {ciclos.map((c) => (
            <CartaoCiclo key={c.tipo} c={c} banca={bancaRef} pct={aj.max_exposure_pct} />
          ))}
        </div>
      </Painel>

      <Painel titulo="Estratégias">
        <div className="grid gap-4 lg:grid-cols-2">
          {ORDEM_TIPOS.map((tipo) => {
            const lista = aj.estrategias.filter((e) => e.tipo === tipo);
            const travado = tipo === 'numero' && r.apenas_por_fora;
            return (
              <div key={tipo} className={travado ? 'opacity-60' : ''}>
                <h3 className="mb-1.5 flex items-center justify-between text-xs font-semibold">
                  {TIPO_NOME[tipo]}
                  {travado && <span className="text-[10px] font-normal text-muted">travado por “só por fora”</span>}
                </h3>
                <ul className="grid gap-1">
                  {lista.map((e) => {
                    const faixa = FAIXA_DE[e.id];
                    return (
                      <li key={e.id} className="flex flex-wrap items-center gap-3 rounded border border-line bg-panel-2 px-3 py-1.5">
                        <Interruptor
                          ligado={!desligada(e.id) && !travado}
                          rotulo={e.nome}
                          desabilitado={travado}
                          onChange={(v) =>
                            muda((o) => {
                              o.padroes.disabled = v ? o.padroes.disabled.filter((d) => d !== e.id) : [...o.padroes.disabled, e.id];
                            })
                          }
                        />
                        <span className="min-w-0 flex-1 text-xs">{e.nome}</span>
                        {faixa && (
                          <EditorFaixa
                            faixa={r.padroes[faixa]}
                            padrao={aj.sequencias_padrao[faixa]}
                            nome={e.nome}
                            onChange={(f) => muda((o) => void (o.padroes[faixa] = f))}
                          />
                        )}
                      </li>
                    );
                  })}
                </ul>
              </div>
            );
          })}
        </div>
        <p className="mt-3 text-[11px] text-muted">
          A faixa é quantas repetições seguidas do mesmo lado o bot espera para entrar contra (mín.) e até quando ainda entra (máx.).
        </p>
      </Painel>

      <div className="sticky bottom-0 -mx-4 flex flex-wrap items-center justify-end gap-3 border-t border-line bg-bg/95 px-4 py-2.5">
        {retorno && (
          <span className={`mr-auto text-xs ${retorno.ok ? 'text-ok' : 'text-bad'}`} role={retorno.ok ? 'status' : 'alert'}>
            {retorno.texto}
          </span>
        )}
        {!retorno && sujo && <span className="mr-auto text-xs text-warn">Alterações não salvas</span>}
        <button
          type="button"
          disabled={!sujo || salvando}
          onClick={() => {
            setRascunho(structuredClone(aj.operacao));
            setRetorno(null);
          }}
          className="rounded border border-line-2 px-3 py-1.5 text-xs font-semibold text-muted hover:text-fg disabled:opacity-40"
        >
          Descartar
        </button>
        <button
          type="button"
          disabled={!sujo || salvando}
          onClick={() => void salvar()}
          className="rounded border border-warn bg-warn/15 px-4 py-1.5 text-xs font-bold uppercase tracking-wider text-warn hover:bg-warn/25 disabled:opacity-40"
        >
          {salvando ? 'Salvando…' : 'Salvar'}
        </button>
      </div>
    </div>
  );
}

function Fichas(props: { valores: number[]; atual: number; onChange: (v: number) => void; rotulo: string }) {
  return (
    <div className="flex gap-1" role="radiogroup" aria-label={props.rotulo}>
      {props.valores.map((v) => (
        <button
          key={v}
          type="button"
          role="radio"
          aria-checked={props.atual === v}
          onClick={() => props.onChange(v)}
          className={`num rounded border px-2.5 py-1 text-xs font-semibold ${
            props.atual === v ? 'border-warn bg-warn/15 text-warn' : 'border-line-2 text-muted hover:text-fg'
          }`}
        >
          {ficha(v)}
        </button>
      ))}
    </div>
  );
}

function CartaoCiclo(props: { c: Ciclo; banca: number; pct: number }) {
  const { c } = props;
  const total = c.degraus.length;
  const curto = c.alcance < total;
  const perdaNoAlcance = c.degraus.find((d) => d.degrau === c.alcance)?.acumulado_cents ?? 0;
  return (
    <div className="rounded border border-line bg-panel-2 p-3">
      <div className="mb-2 flex items-baseline justify-between gap-2">
        <h3 className="text-xs font-semibold">{TIPO_NOME[c.tipo]}</h3>
        <span className={`num text-xs font-semibold ${c.alcance === 0 ? 'text-bad' : curto ? 'text-warn' : 'text-ok'}`}>
          {c.alcance === 0 ? 'banca não cobre' : `aguenta ${c.alcance} de ${total}`}
        </span>
      </div>
      <table className="num w-full text-[11px]">
        <thead>
          <tr className="text-left text-[10px] uppercase text-muted">
            <th className="font-medium">Degrau</th>
            <th className="text-right font-medium">Ficha</th>
            <th className="text-right font-medium">Aposta</th>
            <th className="text-right font-medium">Acumulado</th>
          </tr>
        </thead>
        <tbody>
          {c.degraus.map((d) => (
            <tr key={d.degrau} className={d.degrau > c.alcance ? 'text-muted line-through decoration-bad/60' : ''}>
              <td>{d.degrau}</td>
              <td className="text-right">{ficha(d.ficha_cents)}</td>
              <td className="text-right">{brl(d.total_cents)}</td>
              <td className="text-right">{brl(d.acumulado_cents)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="mt-2 text-[11px] leading-relaxed text-muted">
        {c.alcance === 0
          ? `Com ${brl(props.banca)} o primeiro degrau já passa da trava de exposição (${Math.round(props.pct * 100)}% da banca).`
          : curto
            ? `Com ${brl(props.banca)}, a trava de ${Math.round(props.pct * 100)}% corta no degrau ${c.alcance}. Estouro nesse ponto: ${brl(perdaNoAlcance)}.`
            : `Ciclo inteiro coberto. Pior caso: ${brl(c.pior_caso_cents)}.`}
      </p>
    </div>
  );
}

function EditorFaixa(props: { faixa: Faixa; padrao: Faixa | undefined; nome: string; onChange: (f: Faixa) => void }) {
  const f = props.faixa;
  const campo = (k: 'min' | 'max') => (
    <input
      type="number"
      min={2}
      max={20}
      value={f[k]}
      onChange={(e) => props.onChange({ ...f, [k]: Math.max(0, Math.trunc(Number(e.target.value) || 0)) })}
      className="num w-11 rounded border border-line-2 bg-bg px-1 py-0.5 text-right text-xs"
      aria-label={`${props.nome}: repetições ${k === 'min' ? 'mínimas' : 'máximas'}`}
    />
  );
  const invalido = f.min < 2 || f.max < f.min;
  return (
    <span className="flex items-center gap-1 text-[11px] text-muted" title={props.padrao ? `Padrão: ${props.padrao.min} a ${props.padrao.max}` : undefined}>
      entra de {campo('min')} a {campo('max')}
      {invalido && <span className="text-bad">inválido</span>}
      {!invalido && props.padrao && (props.padrao.min !== f.min || props.padrao.max !== f.max) && <span className="text-info">≠ padrão</span>}
      {!props.padrao && DASH}
    </span>
  );
}

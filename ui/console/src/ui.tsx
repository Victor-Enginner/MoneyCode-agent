// SPDX-License-Identifier: Apache-2.0
// Peças visuais do Console: painel, estatística, interruptor e bola de número.
import type { ReactNode } from 'react';
import { corNumero, DASH } from './fmt';

export function Painel(props: { titulo: string; extra?: ReactNode; children: ReactNode; className?: string; destaque?: boolean }) {
  return (
    <section
      className={`rounded-md border bg-panel ${props.destaque ? 'border-warn/50' : 'border-line'} ${props.className ?? ''}`}
      aria-label={props.titulo}
    >
      <header className="flex items-center justify-between gap-3 border-b border-line px-3 py-2">
        <h2 className="text-[11px] font-semibold uppercase tracking-[0.12em] text-muted">{props.titulo}</h2>
        {props.extra}
      </header>
      <div className="p-3">{props.children}</div>
    </section>
  );
}

export function Stat(props: { rotulo: string; valor: ReactNode; tom?: 'ok' | 'bad' | 'warn' | 'info'; grande?: boolean }) {
  const cor = props.tom ? { ok: 'text-ok', bad: 'text-bad', warn: 'text-warn', info: 'text-info' }[props.tom] : 'text-fg';
  return (
    <div className="min-w-0">
      <div className="text-[10px] uppercase tracking-[0.1em] text-muted">{props.rotulo}</div>
      <div className={`num truncate ${props.grande ? 'text-xl' : 'text-sm'} ${cor}`}>{props.valor ?? DASH}</div>
    </div>
  );
}

export function Interruptor(props: {
  ligado: boolean;
  onChange: (v: boolean) => void;
  rotulo: string;
  desabilitado?: boolean;
  motivo?: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={props.ligado}
      aria-label={props.rotulo}
      title={props.motivo}
      disabled={props.desabilitado}
      onClick={() => props.onChange(!props.ligado)}
      className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${
        props.ligado ? 'border-ok/60 bg-ok/25' : 'border-line-2 bg-panel-2'
      }`}
    >
      <span
        className={`inline-block h-3.5 w-3.5 rounded-full transition-transform ${
          props.ligado ? 'translate-x-[18px] bg-ok' : 'translate-x-[2px] bg-muted'
        }`}
      />
    </button>
  );
}

export function Bola(props: { n: number; marcado?: boolean; pequena?: boolean }) {
  const tam = props.pequena ? 'h-6 w-6 text-[11px]' : 'h-8 w-8 text-sm';
  return (
    <span
      className={`num relative inline-flex ${tam} items-center justify-center rounded-full font-semibold ${corNumero(props.n)}`}
      title={props.marcado ? `${props.n} · disparou padrão` : String(props.n)}
    >
      {props.n}
      {props.marcado && <span className="absolute -right-0.5 -top-0.5 h-2 w-2 rounded-full bg-warn ring-2 ring-bg" aria-hidden />}
    </span>
  );
}

export function Vazio(props: { children: ReactNode }) {
  return <p className="py-4 text-center text-xs text-muted">{props.children}</p>;
}

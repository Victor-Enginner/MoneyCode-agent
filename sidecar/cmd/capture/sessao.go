// SPDX-License-Identifier: Apache-2.0
// Sessão da mesa expirada: ~60 min depois de abrir, o jogo manda o iframe para o lobby do cassino,
// que não abre dentro de iframe (tela cinza). Detecta isso e recarrega SÓ a página da mesa, em segundos,
// em vez de o watchdog esperar 5 min e reabrir o Chrome (que perdia giros e encolhia a janela).

package main

import (
	"context"
	"log"
	"net/url"
	"strings"
	"sync"
	"time"

	"monster/sidecar/cdp"
)

// RecargaCooldown evita recarregar em laço se o site insistir no redirecionamento.
const RecargaCooldown = 90 * time.Second

// SemGiroMinimo: só recarrega se a mesa também parou de girar (giro a cada ~37 s).
// Um iframe do cassino com a mesa girando normal não é sessão expirada.
const SemGiroMinimo = 45 * time.Second

// iframeForaDaMesa diz se um iframe da página da mesa deixou de ser o jogo:
// página de erro do Chrome, ou o próprio domínio do cassino dentro do iframe (o jogo é sempre de outro domínio).
func iframeForaDaMesa(iframeURL, paginaURL string) bool {
	u := strings.ToLower(strings.TrimSpace(iframeURL))
	if strings.HasPrefix(u, "chrome-error://") {
		return true
	}
	fi, err := url.Parse(u)
	if err != nil || fi.Host == "" {
		return false
	}
	pg, err := url.Parse(strings.ToLower(paginaURL))
	if err != nil || pg.Host == "" {
		return false
	}
	return strings.TrimPrefix(fi.Host, "www.") == strings.TrimPrefix(pg.Host, "www.")
}

// paginaDaMesa reconhece a aba do jogo (ex.: jogatudo.com/pt-BR/game/playtech-brasileira...).
func paginaDaMesa(targetType, rawURL string) bool {
	return targetType == "page" && strings.Contains(strings.ToLower(rawURL), "/game/")
}

// Recarregador guarda a sessão CDP da página da mesa e decide quando recarregá-la.
type Recarregador struct {
	mu         sync.Mutex
	pageSid    string
	pageURL    string
	ultimaVez  time.Time
	recarregas int
	// suspeitaDesde: quando um iframe da mesa caiu fora do jogo (zero = sem suspeita).
	suspeitaDesde time.Time
}

// RegistraPagina guarda a sessão e a URL da aba da mesa (attachedToTarget/targetInfoChanged).
func (r *Recarregador) RegistraPagina(sid, rawURL string) {
	r.mu.Lock()
	defer r.mu.Unlock()
	if sid != "" {
		r.pageSid = sid
	}
	if rawURL != "" {
		r.pageURL = rawURL
	}
}

// Avalia recebe a URL nova de um iframe e marca a suspeita de sessão expirada (true = suspeita nova).
func (r *Recarregador) Avalia(iframeURL string, agora time.Time) bool {
	r.mu.Lock()
	defer r.mu.Unlock()
	if !iframeForaDaMesa(iframeURL, r.pageURL) || !r.suspeitaDesde.IsZero() {
		return false
	}
	r.suspeitaDesde = agora
	return true
}

// Pronta devolve a sessão da página a recarregar ("" = nada a fazer): suspeita marcada,
// mesa sem giro há SemGiroMinimo e fora do cooldown. Limpa a suspeita ao recarregar.
func (r *Recarregador) Pronta(agora time.Time, ultimoGiroMs int64) string {
	r.mu.Lock()
	defer r.mu.Unlock()
	if r.pageSid == "" || r.suspeitaDesde.IsZero() {
		return ""
	}
	if ultimoGiroMs > r.suspeitaDesde.UnixMilli() {
		// A mesa girou depois da suspeita: o iframe não era o jogo caindo.
		r.suspeitaDesde = time.Time{}
		return ""
	}
	if ultimoGiroMs > 0 && agora.Sub(time.UnixMilli(ultimoGiroMs)) < SemGiroMinimo {
		return ""
	}
	if !r.ultimaVez.IsZero() && agora.Sub(r.ultimaVez) < RecargaCooldown {
		return ""
	}
	r.ultimaVez = agora
	r.suspeitaDesde = time.Time{}
	r.recarregas++
	return r.pageSid
}

// Recargas informa quantas recargas já foram pedidas (log/diagnóstico).
func (r *Recarregador) Recargas() int {
	r.mu.Lock()
	defer r.mu.Unlock()
	return r.recarregas
}

// marcaSuspeita registra o iframe fora do jogo; o laço periódico decide a recarga.
func marcaSuspeita(r *Recarregador, iframeURL string) {
	if r.Avalia(iframeURL, time.Now()) {
		log.Printf("[sessao-expirada] iframe saiu do jogo (url=%s) — recarrego a mesa se ela ficar %s sem girar", iframeURL, SemGiroMinimo)
	}
}

// vigiaSessao confere a cada 5 s se a suspeita virou mesa parada e recarrega só a aba da mesa.
// Page.reload espera resposta, por isso roda fora do laço de eventos.
func vigiaSessao(ctx context.Context, client *cdp.Client, r *Recarregador, hub *Hub) {
	t := time.NewTicker(5 * time.Second)
	defer t.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case agora := <-t.C:
			sid := r.Pronta(agora, hub.lastEventAt.Load())
			if sid == "" {
				continue
			}
			log.Printf("[sessao-expirada] mesa parada com o iframe fora do jogo — recarregando a página da mesa (recarga #%d)", r.Recargas())
			if err := client.Send(sid, "Page.reload", map[string]any{"ignoreCache": false}); err != nil {
				log.Printf("[errors] kind=sessao_recarga detail=%v", err)
			}
		}
	}
}

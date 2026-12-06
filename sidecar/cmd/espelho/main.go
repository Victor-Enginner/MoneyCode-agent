// SPDX-License-Identifier: Apache-2.0
// Espelho das mesas: foto SÓ LEITURA da aba de cada mesa no Chrome dedicado, servida ao Console
// em 127.0.0.1:8792/espelho/<mesa>.jpg. Conexão CDP própria e curta por foto, sob demanda (só tira
// foto quando alguém pede): nunca toca na conexão da captura, nunca clica, nunca injeta script.
package main

import (
	"context"
	"encoding/base64"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"log"
	"math"
	"net/http"
	"strings"
	"sync"
	"time"

	"github.com/gorilla/websocket"
)

// Mesa ligada ao espelho: o id da URL do Console e o trecho que identifica a aba no Chrome.
type Mesa struct {
	ID     string
	Padrao string
}

// Mesas conhecidas. A ordem é a do Console.
var Mesas = []Mesa{
	{ID: "brasileira", Padrao: "playtech-brasileira"},
	{ID: "immersive", Padrao: "immersive-roulette"},
}

// Aba é o pedaço de /json/list que interessa.
type Aba struct {
	Type  string `json:"type"`
	URL   string `json:"url"`
	WSURL string `json:"webSocketDebuggerUrl"`
}

// EscolheAba devolve a aba (page) da mesa, ou nil se ela não está aberta.
func EscolheAba(abas []Aba, padrao string) *Aba {
	for i := range abas {
		if abas[i].Type == "page" && strings.Contains(abas[i].URL, padrao) && abas[i].WSURL != "" {
			return &abas[i]
		}
	}
	return nil
}

// Retangulo do iframe do jogo na página, em px CSS do documento.
type Retangulo struct {
	X float64 `json:"x"`
	Y float64 `json:"y"`
	W float64 `json:"w"`
	H float64 `json:"h"`
}

// LarguraMax é a largura da foto entregue ao Console: o suficiente para ler o pano.
const LarguraMax = 760

// Recorte monta o clip do Page.captureScreenshot: só o jogo, reduzido para no máximo LarguraMax.
// Sem iframe visível (tela de carregamento), devolve nil e a foto sai da página inteira.
func Recorte(r *Retangulo) map[string]any {
	if r == nil || r.W < 200 || r.H < 120 {
		return nil
	}
	escala := math.Min(1, LarguraMax/r.W)
	return map[string]any{
		"x": math.Max(0, r.X), "y": math.Max(0, r.Y),
		"width": r.W, "height": r.H, "scale": escala,
	}
}

// Maior iframe visível da página = o jogo.
const jsRetangulo = `(() => {
  let best = null;
  for (const f of document.querySelectorAll('iframe')) {
    const r = f.getBoundingClientRect();
    if (r.width * r.height > (best ? best.w * best.h : 0)) best = { x: r.left + scrollX, y: r.top + scrollY, w: r.width, h: r.height };
  }
  return best;
})()`

type foto struct {
	jpg  []byte
	em   time.Time
	erro string
}

type espelho struct {
	cdpBase string
	frescor time.Duration
	mu      sync.Mutex
	travas  map[string]*sync.Mutex
	cache   map[string]foto
	http    *http.Client
}

func novoEspelho(cdpBase string) *espelho {
	e := &espelho{
		cdpBase: strings.TrimRight(cdpBase, "/"),
		frescor: 900 * time.Millisecond,
		travas:  map[string]*sync.Mutex{},
		cache:   map[string]foto{},
		http:    &http.Client{Timeout: 2 * time.Second},
	}
	for _, m := range Mesas {
		e.travas[m.ID] = &sync.Mutex{}
	}
	return e
}

func (e *espelho) abas() ([]Aba, error) {
	resp, err := e.http.Get(e.cdpBase + "/json/list")
	if err != nil {
		return nil, err
	}
	defer resp.Body.Close()
	var abas []Aba
	if err := json.NewDecoder(resp.Body).Decode(&abas); err != nil {
		return nil, err
	}
	return abas, nil
}

// chamada CDP mínima numa conexão de página (sem sessão flatten: a conexão já é da aba).
type cdpConn struct {
	ws *websocket.Conn
	id int64
}

func (c *cdpConn) call(method string, params map[string]any, out any) error {
	c.id++
	if err := c.ws.WriteJSON(map[string]any{"id": c.id, "method": method, "params": params}); err != nil {
		return err
	}
	for {
		var msg struct {
			ID     int64           `json:"id"`
			Result json.RawMessage `json:"result"`
			Error  *struct {
				Message string `json:"message"`
			} `json:"error"`
		}
		if err := c.ws.ReadJSON(&msg); err != nil {
			return err
		}
		if msg.ID != c.id {
			continue // evento de outro domínio: ignorado
		}
		if msg.Error != nil {
			return fmt.Errorf("%s: %s", method, msg.Error.Message)
		}
		if out != nil {
			return json.Unmarshal(msg.Result, out)
		}
		return nil
	}
}

func (e *espelho) fotografa(ctx context.Context, m Mesa) ([]byte, error) {
	abas, err := e.abas()
	if err != nil {
		return nil, fmt.Errorf("chrome fora do ar: %w", err)
	}
	aba := EscolheAba(abas, m.Padrao)
	if aba == nil {
		return nil, errSemAba
	}
	ws, _, err := websocket.DefaultDialer.DialContext(ctx, aba.WSURL, nil)
	if err != nil {
		return nil, err
	}
	defer ws.Close()
	_ = ws.SetReadDeadline(time.Now().Add(4 * time.Second))
	_ = ws.SetWriteDeadline(time.Now().Add(4 * time.Second))
	c := &cdpConn{ws: ws}

	var ev struct {
		Result struct {
			Value *Retangulo `json:"value"`
		} `json:"result"`
	}
	_ = c.call("Runtime.evaluate", map[string]any{"expression": jsRetangulo, "returnByValue": true}, &ev)
	params := map[string]any{"format": "jpeg", "quality": 60}
	if clip := Recorte(ev.Result.Value); clip != nil {
		params["clip"] = clip
	}
	var shot struct {
		Data string `json:"data"`
	}
	if err := c.call("Page.captureScreenshot", params, &shot); err != nil {
		return nil, err
	}
	return base64.StdEncoding.DecodeString(shot.Data)
}

var errSemAba = errors.New("mesa sem aba aberta no Chrome")

func (e *espelho) obtem(ctx context.Context, m Mesa) foto {
	trava := e.travas[m.ID]
	trava.Lock() // uma foto por mesa por vez: pedidos simultâneos reaproveitam a mesma
	defer trava.Unlock()
	e.mu.Lock()
	f, ok := e.cache[m.ID]
	e.mu.Unlock()
	if ok && time.Since(f.em) < e.frescor {
		return f
	}
	jpg, err := e.fotografa(ctx, m)
	f = foto{jpg: jpg, em: time.Now()}
	if err != nil {
		f.erro = err.Error()
	}
	e.mu.Lock()
	e.cache[m.ID] = f
	e.mu.Unlock()
	return f
}

func cabecalhos(w http.ResponseWriter) {
	w.Header().Set("Cache-Control", "no-store")
	w.Header().Set("Access-Control-Allow-Origin", "*")
}

func (e *espelho) handleFoto(w http.ResponseWriter, r *http.Request) {
	cabecalhos(w)
	id := strings.TrimSuffix(strings.TrimPrefix(r.URL.Path, "/espelho/"), ".jpg")
	var mesa *Mesa
	for i := range Mesas {
		if Mesas[i].ID == id {
			mesa = &Mesas[i]
		}
	}
	if mesa == nil {
		http.Error(w, "mesa desconhecida", http.StatusNotFound)
		return
	}
	f := e.obtem(r.Context(), *mesa)
	if f.erro != "" || len(f.jpg) == 0 {
		status := http.StatusServiceUnavailable
		if f.erro == errSemAba.Error() {
			status = http.StatusNotFound
		}
		http.Error(w, f.erro, status)
		return
	}
	w.Header().Set("Content-Type", "image/jpeg")
	w.Header().Set("X-Foto-Em", fmt.Sprint(f.em.UnixMilli()))
	_, _ = w.Write(f.jpg)
}

func main() {
	cdp := flag.String("cdp", "http://127.0.0.1:9222", "porta de debug do Chrome dedicado")
	addr := flag.String("addr", "127.0.0.1:8792", "endereço do espelho (só loopback)")
	flag.Parse()
	if !strings.HasPrefix(*addr, "127.0.0.1:") {
		log.Fatalf("[espelho] recusado: %s não é loopback", *addr)
	}
	e := novoEspelho(*cdp)
	mux := http.NewServeMux()
	mux.HandleFunc("/espelho/", e.handleFoto)
	mux.HandleFunc("/health", func(w http.ResponseWriter, _ *http.Request) {
		cabecalhos(w)
		_, _ = fmt.Fprint(w, `{"status":"ok"}`)
	})
	srv := &http.Server{Addr: *addr, Handler: mux, ReadHeaderTimeout: 3 * time.Second, WriteTimeout: 10 * time.Second}
	log.Printf("[espelho] servindo em http://%s/espelho/<mesa>.jpg (cdp %s)", *addr, *cdp)
	if err := srv.ListenAndServe(); err != nil {
		log.Fatalf("[espelho] %v", err)
	}
}

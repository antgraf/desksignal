package ipc

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http"
	"strings"
	"sync"
	"time"

	"desksignal/s0-sms-spike/internal/bridge"
	"desksignal/s0-sms-spike/internal/session"
)

// SMSBackend is the subset of Bridge the HTTP layer needs (mocked in tests).
type SMSBackend interface {
	Status() bridge.StatusSnapshot
	Subscribe(buffer int) chan bridge.Event
	Unsubscribe(ch chan bridge.Event)
	StartPairQR(ctx context.Context) (string, error)
	StartPairGaia(ctx context.Context) error
	Connect(ctx context.Context) error
	Disconnect()
	Unpair() error
	SetCookiesJSON(data []byte) (map[string]string, error)
}

// Server is the localhost JSON HTTP + SSE interface.
type Server struct {
	Token   string
	Backend SMSBackend

	mu     sync.Mutex
	server *http.Server
	ln     net.Listener
}

func New(token string, backend SMSBackend) *Server {
	return &Server{Token: token, Backend: backend}
}

func (s *Server) Handler() http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("GET /health", s.handleHealth)
	mux.HandleFunc("GET /status", s.auth(s.handleStatus))
	mux.HandleFunc("GET /events", s.auth(s.handleEvents))
	mux.HandleFunc("POST /pair/qr", s.auth(s.handlePairQR))
	mux.HandleFunc("POST /pair/gaia", s.auth(s.handlePairGaia))
	mux.HandleFunc("POST /cookies", s.auth(s.handleCookies))
	mux.HandleFunc("POST /connect", s.auth(s.handleConnect))
	mux.HandleFunc("POST /disconnect", s.auth(s.handleDisconnect))
	mux.HandleFunc("POST /unpair", s.auth(s.handleUnpair))
	return mux
}

// ListenAndServe binds 127.0.0.1:port (0 = ephemeral) and serves until ctx cancel.
func (s *Server) ListenAndServe(ctx context.Context, addr string) (string, error) {
	if addr == "" {
		addr = "127.0.0.1:0"
	}
	ln, err := net.Listen("tcp", addr)
	if err != nil {
		return "", err
	}
	if host, _, err := net.SplitHostPort(ln.Addr().String()); err == nil && host != "127.0.0.1" && host != "localhost" && host != "::1" {
		_ = ln.Close()
		return "", fmt.Errorf("refusing non-loopback bind %s", ln.Addr())
	}

	srv := &http.Server{
		Handler:           s.Handler(),
		ReadHeaderTimeout: 10 * time.Second,
	}
	s.mu.Lock()
	s.server = srv
	s.ln = ln
	s.mu.Unlock()

	go func() {
		<-ctx.Done()
		shutdownCtx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		_ = srv.Shutdown(shutdownCtx)
	}()

	go func() {
		_ = srv.Serve(ln)
	}()

	return "http://" + ln.Addr().String(), nil
}

func (s *Server) Addr() string {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.ln == nil {
		return ""
	}
	return s.ln.Addr().String()
}

func (s *Server) auth(next http.HandlerFunc) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		tok := bearerToken(r)
		if tok == "" || tok != s.Token {
			writeErr(w, http.StatusUnauthorized, "unauthorized")
			return
		}
		next(w, r)
	}
}

func bearerToken(r *http.Request) string {
	if h := r.Header.Get("Authorization"); strings.HasPrefix(h, "Bearer ") {
		return strings.TrimPrefix(h, "Bearer ")
	}
	if t := r.Header.Get("X-DeskSignal-Token"); t != "" {
		return t
	}
	return r.URL.Query().Get("token")
}

func (s *Server) handleHealth(w http.ResponseWriter, _ *http.Request) {
	writeJSON(w, http.StatusOK, map[string]any{"ok": true})
}

func (s *Server) handleStatus(w http.ResponseWriter, _ *http.Request) {
	writeJSON(w, http.StatusOK, s.Backend.Status())
}

func (s *Server) handlePairQR(w http.ResponseWriter, r *http.Request) {
	url, err := s.Backend.StartPairQR(r.Context())
	if err != nil {
		writeErr(w, http.StatusBadRequest, err.Error())
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"ok": true, "qr_url": url})
}

func (s *Server) handlePairGaia(w http.ResponseWriter, r *http.Request) {
	if err := s.Backend.StartPairGaia(r.Context()); err != nil {
		writeErr(w, http.StatusBadRequest, err.Error())
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"ok": true, "note": "watch /events for emoji then paired"})
}

func (s *Server) handleCookies(w http.ResponseWriter, r *http.Request) {
	body, err := io.ReadAll(io.LimitReader(r.Body, 1<<20))
	if err != nil {
		writeErr(w, http.StatusBadRequest, err.Error())
		return
	}
	cookies, err := s.Backend.SetCookiesJSON(body)
	if err != nil {
		writeErr(w, http.StatusBadRequest, err.Error())
		return
	}
	names := make([]string, 0, len(cookies))
	for n := range cookies {
		names = append(names, n)
	}
	missing := session.MissingRequiredCookies(cookies)
	writeJSON(w, http.StatusOK, map[string]any{
		"ok":      true,
		"count":   len(cookies),
		"names":   names,
		"missing": missing,
		"gaia_ok": len(missing) == 0,
		"hints":   session.CookieHints(cookies),
		"note":    "accepted flat map, Chrome-extension array, Copy-as-cURL, or DevTools TSV; values not echoed. Gaia needs SID,HSID,SSID,OSID,APISID,SAPISID",
	})
}

func (s *Server) handleConnect(w http.ResponseWriter, r *http.Request) {
	if err := s.Backend.Connect(r.Context()); err != nil {
		writeErr(w, http.StatusBadRequest, err.Error())
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"ok": true})
}

func (s *Server) handleDisconnect(w http.ResponseWriter, _ *http.Request) {
	s.Backend.Disconnect()
	writeJSON(w, http.StatusOK, map[string]any{"ok": true})
}

func (s *Server) handleUnpair(w http.ResponseWriter, _ *http.Request) {
	if err := s.Backend.Unpair(); err != nil {
		writeErr(w, http.StatusInternalServerError, err.Error())
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"ok": true})
}

func (s *Server) handleEvents(w http.ResponseWriter, r *http.Request) {
	flusher, ok := w.(http.Flusher)
	if !ok {
		writeErr(w, http.StatusInternalServerError, "streaming unsupported")
		return
	}

	useSSE := !strings.Contains(r.Header.Get("Accept"), "application/x-ndjson")
	if useSSE {
		w.Header().Set("Content-Type", "text/event-stream")
		w.Header().Set("Cache-Control", "no-cache")
		w.Header().Set("Connection", "keep-alive")
	} else {
		w.Header().Set("Content-Type", "application/x-ndjson")
	}
	w.WriteHeader(http.StatusOK)
	flusher.Flush()

	ch := s.Backend.Subscribe(64)
	defer s.Backend.Unsubscribe(ch)

	// Immediate status snapshot so clients sync without a separate poll race.
	statusEvt := bridge.NewEvent("status", statusData(s.Backend.Status()))
	if err := writeStreamEvent(w, flusher, useSSE, statusEvt); err != nil {
		return
	}

	ticker := time.NewTicker(15 * time.Second)
	defer ticker.Stop()

	for {
		select {
		case <-r.Context().Done():
			return
		case evt, ok := <-ch:
			if !ok {
				return
			}
			if err := writeStreamEvent(w, flusher, useSSE, evt); err != nil {
				return
			}
		case <-ticker.C:
			ping := bridge.NewEvent("ping", nil)
			if err := writeStreamEvent(w, flusher, useSSE, ping); err != nil {
				return
			}
		}
	}
}

func statusData(s bridge.StatusSnapshot) map[string]any {
	return map[string]any{
		"state":           s.State,
		"paired":          s.Paired,
		"connected":       s.Connected,
		"needs_reauth":    s.NeedsReauth,
		"phone_id":        s.PhoneID,
		"session_on_disk": s.SessionOnDisk,
		"last_error":      s.LastError,
		"libgm_version":   s.LibgmVersion,
	}
}

func writeStreamEvent(w http.ResponseWriter, flusher http.Flusher, sse bool, evt bridge.Event) error {
	payload, err := json.Marshal(evt)
	if err != nil {
		return err
	}
	if sse {
		if _, err := fmt.Fprintf(w, "event: %s\ndata: %s\n\n", evt.Type, payload); err != nil {
			return err
		}
	} else {
		if _, err := w.Write(payload); err != nil {
			return err
		}
		if _, err := w.Write([]byte("\n")); err != nil {
			return err
		}
	}
	flusher.Flush()
	return nil
}

func writeJSON(w http.ResponseWriter, code int, v any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(code)
	_ = json.NewEncoder(w).Encode(v)
}

func writeErr(w http.ResponseWriter, code int, msg string) {
	writeJSON(w, code, map[string]any{"ok": false, "error": msg})
}

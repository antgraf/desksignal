package main

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"flag"
	"fmt"
	"os"
	"os/signal"
	"path/filepath"
	"syscall"
	"time"

	"github.com/rs/zerolog"

	"desksignal/s0-sms-spike/internal/bridge"
	"desksignal/s0-sms-spike/internal/ipc"
	"desksignal/s0-sms-spike/internal/netcheck"
	"desksignal/s0-sms-spike/internal/session"
)

func main() {
	var (
		dataDir    = flag.String("data-dir", envOr("DESKSIGNAL_DATA_DIR", filepath.Join(".", "data")), "directory for encrypted session + cookies")
		token      = flag.String("token", envOr("DESKSIGNAL_SMS_TOKEN", ""), "loopback auth token (random if empty)")
		listen     = flag.String("listen", envOr("DESKSIGNAL_SMS_LISTEN", "127.0.0.1:0"), "loopback listen address")
		autoConnect = flag.Bool("auto-connect", true, "connect if a paired session exists on disk")
		netCheckOnly = flag.Bool("netcheck", false, "probe Google endpoints and exit")
		logLevel   = flag.String("log-level", "info", "debug|info|warn|error")
	)
	flag.Parse()

	level, err := zerolog.ParseLevel(*logLevel)
	if err != nil {
		fatalf("bad log-level: %v", err)
	}
	log := zerolog.New(zerolog.ConsoleWriter{Out: os.Stderr, TimeFormat: time.Stamp}).
		Level(level).With().Timestamp().Logger()

	if *netCheckOnly {
		ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
		defer cancel()
		results := netcheck.Probe(ctx, netcheck.DefaultEndpoints())
		enc := json.NewEncoder(os.Stdout)
		enc.SetIndent("", "  ")
		_ = enc.Encode(results)
		if !netcheck.AllOK(results) {
			os.Exit(2)
		}
		return
	}

	if *token == "" {
		*token = randomToken()
	}

	store, err := session.NewStore(*dataDir)
	if err != nil {
		fatalf("data-dir: %v", err)
	}

	b, err := bridge.New(store, log)
	if err != nil {
		fatalf("bridge: %v", err)
	}
	defer b.Close()

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	// Best-effort reachability probe at startup (non-fatal).
	go func() {
		nctx, cancel := context.WithTimeout(ctx, 20*time.Second)
		defer cancel()
		results := netcheck.Probe(nctx, netcheck.DefaultEndpoints())
		ok := netcheck.AllOK(results)
		log.Info().Bool("all_ok", ok).Interface("endpoints", summarize(results)).Msg("google endpoint netcheck")
	}()

	if *autoConnect {
		st := b.Status()
		if st.Paired || st.SessionOnDisk {
			if err := b.Connect(ctx); err != nil {
				log.Warn().Err(err).Msg("auto-connect failed; use /pair/qr or /pair/gaia")
			} else {
				log.Info().Msg("restored session and connected")
			}
		}
	}

	srv := ipc.New(*token, b)
	baseURL, err := srv.ListenAndServe(ctx, *listen)
	if err != nil {
		fatalf("listen: %v", err)
	}

	boot := map[string]any{
		"ok":            true,
		"base_url":      baseURL,
		"token":         *token,
		"data_dir":      store.Path(),
		"libgm_version": bridge.LibgmModuleVersion,
		"endpoints": map[string]string{
			"health":     baseURL + "/health",
			"status":     baseURL + "/status",
			"events":     baseURL + "/events",
			"pair_qr":    baseURL + "/pair/qr",
			"pair_gaia":  baseURL + "/pair/gaia",
			"cookies":    baseURL + "/cookies",
			"connect":    baseURL + "/connect",
			"disconnect": baseURL + "/disconnect",
			"unpair":     baseURL + "/unpair",
		},
	}
	enc := json.NewEncoder(os.Stdout)
	enc.SetIndent("", "  ")
	_ = enc.Encode(boot)
	log.Info().Str("url", baseURL).Msg("DeskSignal SMS spike listening (loopback only)")

	<-ctx.Done()
	log.Info().Msg("shutting down")
}

func summarize(results []netcheck.Result) []map[string]any {
	out := make([]map[string]any, 0, len(results))
	for _, r := range results {
		m := map[string]any{"name": r.Name, "ok": r.OK, "status": r.StatusCode, "ms": r.LatencyMS}
		if r.Error != "" {
			m["error"] = r.Error
		}
		out = append(out, m)
	}
	return out
}

func randomToken() string {
	b := make([]byte, 24)
	_, _ = rand.Read(b)
	return hex.EncodeToString(b)
}

func envOr(key, fallback string) string {
	if v := os.Getenv(key); v != "" {
		return v
	}
	return fallback
}

func fatalf(format string, args ...any) {
	fmt.Fprintf(os.Stderr, format+"\n", args...)
	os.Exit(1)
}

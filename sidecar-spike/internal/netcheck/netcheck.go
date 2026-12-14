package netcheck

import (
	"context"
	"crypto/tls"
	"fmt"
	"net"
	"net/http"
	"time"
)

// Endpoint is a Google Messages / Tachyon host the sidecar must reach.
type Endpoint struct {
	Name string
	URL  string
}

// DefaultEndpoints are the hosts libgm talks to for QR + Gaia + long-poll.
func DefaultEndpoints() []Endpoint {
	return []Endpoint{
		{Name: "messages.google.com", URL: "https://messages.google.com/web/config"},
		{Name: "instantmessaging-pa.googleapis.com", URL: "https://instantmessaging-pa.googleapis.com"},
		{Name: "instantmessaging-pa.clients6.google.com", URL: "https://instantmessaging-pa.clients6.google.com"},
		{Name: "support.google.com (QR base)", URL: "https://support.google.com/messages/?p=web_computer"},
	}
}

// Result is one probe outcome.
type Result struct {
	Name       string `json:"name"`
	URL        string `json:"url"`
	OK         bool   `json:"ok"`
	StatusCode int    `json:"status_code,omitempty"`
	LatencyMS  int64  `json:"latency_ms"`
	Error      string `json:"error,omitempty"`
}

// Probe hits each endpoint with a short HTTPS GET/HEAD. Non-2xx still counts as
// reachable if TCP+TLS succeeded (some endpoints reject unauthenticated GETs).
func Probe(ctx context.Context, endpoints []Endpoint) []Result {
	client := &http.Client{
		Timeout: 10 * time.Second,
		Transport: &http.Transport{
			Proxy: http.ProxyFromEnvironment,
			DialContext: (&net.Dialer{
				Timeout: 5 * time.Second,
			}).DialContext,
			TLSHandshakeTimeout: 5 * time.Second,
			TLSClientConfig:     &tls.Config{MinVersion: tls.VersionTLS12},
		},
		CheckRedirect: func(req *http.Request, via []*http.Request) error {
			if len(via) >= 5 {
				return fmt.Errorf("too many redirects")
			}
			return nil
		},
	}

	out := make([]Result, 0, len(endpoints))
	for _, ep := range endpoints {
		out = append(out, probeOne(ctx, client, ep))
	}
	return out
}

func probeOne(ctx context.Context, client *http.Client, ep Endpoint) Result {
	start := time.Now()
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, ep.URL, nil)
	if err != nil {
		return Result{Name: ep.Name, URL: ep.URL, Error: err.Error()}
	}
	req.Header.Set("User-Agent", "DeskSignal-S0-Netcheck/0.1")
	resp, err := client.Do(req)
	lat := time.Since(start)
	if err != nil {
		return Result{Name: ep.Name, URL: ep.URL, LatencyMS: lat.Milliseconds(), Error: err.Error()}
	}
	defer resp.Body.Close()
	// Any HTTP response means the endpoint is network-reachable from this host.
	return Result{
		Name:       ep.Name,
		URL:        ep.URL,
		OK:         true,
		StatusCode: resp.StatusCode,
		LatencyMS:  lat.Milliseconds(),
	}
}

// AllOK reports whether every probe succeeded at the transport layer.
func AllOK(results []Result) bool {
	for _, r := range results {
		if !r.OK {
			return false
		}
	}
	return true
}

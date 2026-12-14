package ipc

import (
	"bufio"
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"
	"time"

	"desksignal/s0-sms-spike/internal/bridge"
	"desksignal/s0-sms-spike/internal/session"
)

type fakeBackend struct {
	mu     sync.Mutex
	status bridge.StatusSnapshot
	subs   map[chan bridge.Event]struct{}

	qrCalls   int
	gaiaCalls int
	connectN  int
	unpairN   int
}

func newFake() *fakeBackend {
	return &fakeBackend{
		status: bridge.StatusSnapshot{
			State:        "unpaired",
			LibgmVersion: bridge.LibgmModuleVersion,
			UpdatedAt:    time.Now().UTC(),
		},
		subs: make(map[chan bridge.Event]struct{}),
	}
}

func (f *fakeBackend) Status() bridge.StatusSnapshot {
	f.mu.Lock()
	defer f.mu.Unlock()
	return f.status
}

func (f *fakeBackend) Subscribe(buffer int) chan bridge.Event {
	ch := make(chan bridge.Event, buffer)
	f.mu.Lock()
	f.subs[ch] = struct{}{}
	f.mu.Unlock()
	return ch
}

func (f *fakeBackend) Unsubscribe(ch chan bridge.Event) {
	f.mu.Lock()
	if _, ok := f.subs[ch]; ok {
		delete(f.subs, ch)
		close(ch)
	}
	f.mu.Unlock()
}

func (f *fakeBackend) emit(evt bridge.Event) {
	f.mu.Lock()
	defer f.mu.Unlock()
	for ch := range f.subs {
		select {
		case ch <- evt:
		default:
		}
	}
}

func (f *fakeBackend) StartPairQR(ctx context.Context) (string, error) {
	f.mu.Lock()
	f.qrCalls++
	f.status.State = "pairing"
	f.mu.Unlock()
	url := "https://support.google.com/messages/?p=web_computer#?c=testdata"
	f.emit(bridge.NewEvent("qr", map[string]any{"url": url}))
	go func() {
		time.Sleep(20 * time.Millisecond)
		f.mu.Lock()
		f.status.State = "paired"
		f.status.Paired = true
		f.status.PhoneID = "fake-phone"
		f.mu.Unlock()
		f.emit(bridge.NewEvent("paired", map[string]any{"phone_id": "fake-phone"}))
		f.emit(bridge.NewEvent("message_in", map[string]any{
			"id":   "m1",
			"from": "+15551212",
			"text": "Your code is 123456",
		}))
	}()
	return url, nil
}

func (f *fakeBackend) StartPairGaia(ctx context.Context) error {
	f.mu.Lock()
	f.gaiaCalls++
	f.status.State = "pairing"
	f.mu.Unlock()
	f.emit(bridge.NewEvent("emoji", map[string]any{"emoji": "🌮🚀"}))
	return nil
}

func (f *fakeBackend) Connect(ctx context.Context) error {
	f.mu.Lock()
	f.connectN++
	f.status.Connected = true
	f.status.Paired = true
	f.status.State = "paired"
	f.mu.Unlock()
	return nil
}

func (f *fakeBackend) Disconnect() {
	f.mu.Lock()
	f.status.Connected = false
	f.mu.Unlock()
}

func (f *fakeBackend) Unpair() error {
	f.mu.Lock()
	f.unpairN++
	f.status = bridge.StatusSnapshot{State: "unpaired", LibgmVersion: bridge.LibgmModuleVersion}
	f.mu.Unlock()
	f.emit(bridge.NewEvent("unpaired", nil))
	return nil
}

func (f *fakeBackend) SetCookiesJSON(data []byte) (map[string]string, error) {
	return session.ParseCookiesJSON(data)
}

func TestPostCookiesChromeArray(t *testing.T) {
	fake := newFake()
	srv := New("tok", fake)
	ts := httptest.NewServer(srv.Handler())
	defer ts.Close()

	body := `[{"name":"SAPISID","value":"secret","domain":".google.com"},{"name":"SSID","value":"s","domain":".google.com"}]`
	req, _ := http.NewRequest(http.MethodPost, ts.URL+"/cookies", strings.NewReader(body))
	req.Header.Set("Authorization", "Bearer tok")
	req.Header.Set("Content-Type", "application/json")
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != 200 {
		b, _ := io.ReadAll(resp.Body)
		t.Fatalf("status %d %s", resp.StatusCode, b)
	}
	var out map[string]any
	if err := json.NewDecoder(resp.Body).Decode(&out); err != nil {
		t.Fatal(err)
	}
	if out["count"].(float64) != 2 {
		t.Fatalf("out=%#v", out)
	}
	// Ensure cookie values are not echoed.
	enc, _ := json.Marshal(out)
	if strings.Contains(string(enc), "secret") {
		t.Fatal("cookie value leaked in response")
	}
}

func TestAuthRequired(t *testing.T) {
	srv := New("secret-token", newFake())
	req := httptest.NewRequest(http.MethodGet, "/status", nil)
	rr := httptest.NewRecorder()
	srv.Handler().ServeHTTP(rr, req)
	if rr.Code != http.StatusUnauthorized {
		t.Fatalf("want 401, got %d", rr.Code)
	}
}

func TestStatusAndPairQRFlow(t *testing.T) {
	fake := newFake()
	srv := New("secret-token", fake)
	ts := httptest.NewServer(srv.Handler())
	defer ts.Close()

	req, _ := http.NewRequest(http.MethodGet, ts.URL+"/status", nil)
	req.Header.Set("Authorization", "Bearer secret-token")
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != 200 {
		t.Fatalf("status %d", resp.StatusCode)
	}
	var st bridge.StatusSnapshot
	if err := json.NewDecoder(resp.Body).Decode(&st); err != nil {
		t.Fatal(err)
	}
	if st.State != "unpaired" {
		t.Fatalf("state=%s", st.State)
	}

	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	eventsURL := ts.URL + "/events"
	ereq, _ := http.NewRequestWithContext(ctx, http.MethodGet, eventsURL, nil)
	ereq.Header.Set("Authorization", "Bearer secret-token")
	ereq.Header.Set("Accept", "text/event-stream")
	eresp, err := http.DefaultClient.Do(ereq)
	if err != nil {
		t.Fatal(err)
	}
	defer eresp.Body.Close()

	seen := make(chan string, 16)
	go func() {
		sc := bufio.NewScanner(eresp.Body)
		for sc.Scan() {
			line := sc.Text()
			if strings.HasPrefix(line, "event: ") {
				seen <- strings.TrimPrefix(line, "event: ")
			}
		}
	}()

	// Wait for initial status snapshot.
	select {
	case ev := <-seen:
		if ev != "status" {
			t.Fatalf("first event=%s want status", ev)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("timeout waiting for status event")
	}

	preq, _ := http.NewRequest(http.MethodPost, ts.URL+"/pair/qr", nil)
	preq.Header.Set("X-DeskSignal-Token", "secret-token")
	presp, err := http.DefaultClient.Do(preq)
	if err != nil {
		t.Fatal(err)
	}
	defer presp.Body.Close()
	body, _ := io.ReadAll(presp.Body)
	if presp.StatusCode != 200 {
		t.Fatalf("pair/qr %d %s", presp.StatusCode, body)
	}

	want := map[string]bool{"qr": false, "paired": false, "message_in": false}
	deadline := time.After(3 * time.Second)
	for !want["qr"] || !want["paired"] || !want["message_in"] {
		select {
		case ev := <-seen:
			if _, ok := want[ev]; ok {
				want[ev] = true
			}
		case <-deadline:
			t.Fatalf("missing events: %#v", want)
		}
	}

	if fake.qrCalls != 1 {
		t.Fatalf("qrCalls=%d", fake.qrCalls)
	}
}

func TestNeedsReauthEventPropagates(t *testing.T) {
	fake := newFake()
	srv := New("tok", fake)
	ts := httptest.NewServer(srv.Handler())
	defer ts.Close()

	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	req, _ := http.NewRequestWithContext(ctx, http.MethodGet, ts.URL+"/events", nil)
	req.Header.Set("Authorization", "Bearer tok")
	req.Header.Set("Accept", "application/x-ndjson")
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()

	got := make(chan bridge.Event, 8)
	go func() {
		dec := json.NewDecoder(resp.Body)
		for {
			var evt bridge.Event
			if err := dec.Decode(&evt); err != nil {
				return
			}
			got <- evt
		}
	}()

	select {
	case evt := <-got:
		if evt.Type != "status" {
			t.Fatalf("got %s", evt.Type)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("timeout waiting for status")
	}

	fake.emit(bridge.NewEvent("needs_reauth", map[string]any{"reason": "revoked"}))

	deadline := time.After(2 * time.Second)
	for {
		select {
		case evt := <-got:
			if evt.Type == "needs_reauth" {
				if evt.Data["reason"] != "revoked" {
					t.Fatalf("data=%#v", evt.Data)
				}
				return
			}
		case <-deadline:
			t.Fatal("did not see needs_reauth")
		}
	}
}

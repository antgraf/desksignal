package bridge

import (
	"context"
	"testing"
	"time"

	"github.com/rs/zerolog"

	"desksignal/s0-sms-spike/internal/session"
)

func TestLiveContextSurvivesRequestCancel(t *testing.T) {
	store, err := session.NewStore(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	b, err := New(store, zerolog.Nop())
	if err != nil {
		t.Fatal(err)
	}
	defer b.Close()

	reqCtx, reqCancel := context.WithCancel(context.Background())
	live, liveCancel := b.liveContext()
	defer liveCancel()

	// Simulate IPC: HTTP handler returns and cancels r.Context().
	reqCancel()
	select {
	case <-reqCtx.Done():
	default:
		t.Fatal("request ctx should be done")
	}

	select {
	case <-live.Done():
		t.Fatal("live pairing ctx must not cancel when request ctx cancels")
	case <-time.After(50 * time.Millisecond):
	}

	b.Close()
	select {
	case <-live.Done():
	case <-time.After(time.Second):
		t.Fatal("live ctx should cancel when bridge Close cancels bgCtx")
	}
}

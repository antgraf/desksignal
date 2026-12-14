package netcheck

import (
	"testing"
)

func TestAllOK(t *testing.T) {
	if AllOK([]Result{{OK: true}, {OK: false}}) {
		t.Fatal("expected false")
	}
	if !AllOK([]Result{{OK: true}, {OK: true}}) {
		t.Fatal("expected true")
	}
}

func TestDefaultEndpointsNonEmpty(t *testing.T) {
	eps := DefaultEndpoints()
	if len(eps) < 3 {
		t.Fatalf("expected google endpoints, got %d", len(eps))
	}
	for _, ep := range eps {
		if ep.URL == "" || ep.Name == "" {
			t.Fatalf("invalid endpoint %#v", ep)
		}
	}
}

package session

import (
	"os"
	"path/filepath"
	"testing"

	"go.mau.fi/mautrix-gmessages/pkg/libgm"
)

func TestStoreRoundTrip(t *testing.T) {
	dir := t.TempDir()
	store, err := NewStore(dir)
	if err != nil {
		t.Fatal(err)
	}

	auth, loaded, err := store.Load()
	if err != nil {
		t.Fatal(err)
	}
	if loaded {
		t.Fatal("expected no session on empty dir")
	}
	if auth == nil || auth.RequestCrypto == nil {
		t.Fatal("expected fresh AuthData")
	}

	auth.TachyonAuthToken = []byte("spike-token")
	if err := store.Save(auth); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(store.SessionPath()); err != nil {
		t.Fatalf("session file missing: %v", err)
	}

	store2, err := NewStore(dir)
	if err != nil {
		t.Fatal(err)
	}
	loadedAuth, loaded, err := store2.Load()
	if err != nil {
		t.Fatal(err)
	}
	if !loaded {
		t.Fatal("expected loaded session")
	}
	if string(loadedAuth.TachyonAuthToken) != "spike-token" {
		t.Fatalf("token mismatch: %q", loadedAuth.TachyonAuthToken)
	}

	// Key must persist across Clear so re-pair keeps same key file.
	keyBefore, err := store2.loadOrCreateKey()
	if err != nil {
		t.Fatal(err)
	}
	if err := store2.Clear(); err != nil {
		t.Fatal(err)
	}
	_, loaded, err = store2.Load()
	if err != nil {
		t.Fatal(err)
	}
	if loaded {
		t.Fatal("expected cleared session")
	}
	keyAfter, err := store2.loadOrCreateKey()
	if err != nil {
		t.Fatal(err)
	}
	if string(keyBefore) != string(keyAfter) {
		t.Fatal("session key should survive Clear")
	}
}

func TestEncryptDecryptCorrupt(t *testing.T) {
	key := make([]byte, keySize)
	for i := range key {
		key[i] = byte(i)
	}
	ct, err := encrypt(key, []byte(`{"ok":true}`))
	if err != nil {
		t.Fatal(err)
	}
	ct[len(ct)-1] ^= 0xff
	if _, err := decrypt(key, ct); err == nil {
		t.Fatal("expected decrypt failure on tampered ciphertext")
	}
}

func TestCookiesRoundTrip(t *testing.T) {
	store, err := NewStore(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]string{"SAPISID": "abc", "SID": "xyz"}
	if err := store.SaveCookies(want); err != nil {
		t.Fatal(err)
	}
	got, err := store.LoadCookies()
	if err != nil {
		t.Fatal(err)
	}
	if got["SAPISID"] != "abc" || got["SID"] != "xyz" {
		t.Fatalf("cookies mismatch: %#v", got)
	}
	if filepath.Base(store.CookiesPath()) != "cookies.json" {
		t.Fatal("unexpected cookies path")
	}
}

func TestFreshAuthDataIsValid(t *testing.T) {
	a := libgm.NewAuthData()
	if a.RefreshKey == nil || a.RequestCrypto == nil {
		t.Fatal("NewAuthData incomplete")
	}
}

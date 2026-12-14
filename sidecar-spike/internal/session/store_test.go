package session

import (
	"os"
	"path/filepath"
	"strings"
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

func TestParseCookiesChromeExtensionArray(t *testing.T) {
	raw := []byte(`[
	  {"domain":".google.com","name":"SAPISID","value":"sap-val","path":"/","secure":true},
	  {"domain":".google.com","name":"SSID","value":"ssid-val","path":"/","httpOnly":true},
	  {"domain":"messages.google.com","name":"OSID","value":"osid-val","path":"/"}
	]`)
	got, err := ParseCookiesJSON(raw)
	if err != nil {
		t.Fatal(err)
	}
	if got["SAPISID"] != "sap-val" || got["SSID"] != "ssid-val" || got["OSID"] != "osid-val" {
		t.Fatalf("got %#v", got)
	}
	missing := MissingRequiredCookies(got)
	if len(missing) == 0 {
		t.Fatal("expected missing SID/HSID/APISID")
	}
}

func TestGaiaCookieSubset(t *testing.T) {
	in := map[string]string{"SID": "a", "HSID": "b", "SSID": "c", "OSID": "d", "APISID": "e", "SAPISID": "f", "_ga": "noise", "NID": "noise"}
	out := GaiaCookieSubset(in)
	if out["_ga"] != "" || out["NID"] != "" {
		t.Fatalf("noise leaked: %#v", out)
	}
	if err := ValidateGaiaCookies(out); err != nil {
		t.Fatal(err)
	}
}

func TestValidateGaiaCookies(t *testing.T) {
	incomplete := map[string]string{"SAPISID": "x", "SSID": "y", "OSID": "z"}
	if err := ValidateGaiaCookies(incomplete); err == nil {
		t.Fatal("expected validation error")
	}
	complete := map[string]string{
		"SID": "a", "HSID": "b", "SSID": "c", "OSID": "d", "APISID": "e", "SAPISID": "f",
	}
	if err := ValidateGaiaCookies(complete); err != nil {
		t.Fatal(err)
	}
}

func TestParseCurlCookies(t *testing.T) {
	raw := `curl 'https://messages.google.com/web/config' -H 'cookie: SID=sid; HSID=hsid; SSID=ssid; OSID=osid; APISID=api; SAPISID=sap'`
	got, err := ParseCookiesJSON([]byte(raw))
	if err != nil {
		t.Fatal(err)
	}
	if got["SID"] != "sid" || got["SAPISID"] != "sap" {
		t.Fatalf("%#v", got)
	}
	if err := ValidateGaiaCookies(got); err != nil {
		t.Fatal(err)
	}
}

func TestParseDevToolsTSV(t *testing.T) {
	raw := strings.Join([]string{
		"SID\tsid-val\t.google.com\t/\t2027-01-01T00:00:00.000Z\t10\t\t\t\t\t\tHigh\t",
		"HSID\thsid-val\t.google.com\t/\t2027-01-01T00:00:00.000Z\t10\t✓\t\t\t\t\tHigh\t",
		"SSID\tssid-val\t.google.com\t/\t2027-01-01T00:00:00.000Z\t10\t✓\t\t\t\t\tHigh\t",
		"APISID\tapi-val\t.google.com\t/\t2027-01-01T00:00:00.000Z\t10\t\t\t\t\t\tHigh\t",
		"SAPISID\tsap-val\t.google.com\t/\t2027-01-01T00:00:00.000Z\t10\t\t✓\t\t\t\tHigh\t",
		"OSID\tplay-osid\tplay.google.com\t/\t2027-01-01T00:00:00.000Z\t10\t✓\t✓\t\t\t\tMedium\t",
		"OSID\tmsg-osid\tmessages.google.com\t/\t2027-01-01T00:00:00.000Z\t10\t✓\t✓\t\t\t\tMedium\t",
	}, "\n")
	got, err := ParseCookiesJSON([]byte(raw))
	if err != nil {
		t.Fatal(err)
	}
	if got["OSID"] != "msg-osid" {
		t.Fatalf("prefer messages OSID, got %q", got["OSID"])
	}
	if err := ValidateGaiaCookies(got); err != nil {
		t.Fatal(err)
	}
}

func TestParseCookiesFlatMap(t *testing.T) {
	got, err := ParseCookiesJSON([]byte(`{"SAPISID":"a","SSID":"b"}`))
	if err != nil {
		t.Fatal(err)
	}
	if got["SAPISID"] != "a" {
		t.Fatal(got)
	}
}

func TestParseCookiesRejectsGarbage(t *testing.T) {
	if _, err := ParseCookiesJSON([]byte(`"nope"`)); err == nil {
		t.Fatal("expected error")
	}
}

func TestLoadCookiesChromeArrayFromDisk(t *testing.T) {
	store, err := NewStore(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	raw := []byte(`[{"name":"SAPISID","value":"x","domain":".google.com"}]`)
	got, err := store.SaveCookiesRaw(raw)
	if err != nil {
		t.Fatal(err)
	}
	if got["SAPISID"] != "x" {
		t.Fatal(got)
	}
	loaded, err := store.LoadCookies()
	if err != nil {
		t.Fatal(err)
	}
	if loaded["SAPISID"] != "x" {
		t.Fatal(loaded)
	}
}

func TestFreshAuthDataIsValid(t *testing.T) {
	a := libgm.NewAuthData()
	if a.RefreshKey == nil || a.RequestCrypto == nil {
		t.Fatal("NewAuthData incomplete")
	}
}

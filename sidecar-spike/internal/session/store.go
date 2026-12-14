package session

import (
	"bytes"
	"crypto/aes"
	"crypto/cipher"
	"crypto/rand"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"

	"go.mau.fi/mautrix-gmessages/pkg/libgm"
)

// RequiredGaiaCookies are the cookies mautrix/libgm expect for SignInGaia.
// See https://docs.mau.fi/bridges/go/gmessages/authentication.html
var RequiredGaiaCookies = []string{"SID", "HSID", "SSID", "OSID", "APISID", "SAPISID"}

const (
	sessionFileName = "session.enc"
	keyFileName     = "session.key"
	keySize         = 32
)

// Store persists AuthData with AES-256-GCM encryption at rest.
type Store struct {
	dir string
	mu  sync.Mutex
}

func NewStore(dataDir string) (*Store, error) {
	if err := os.MkdirAll(dataDir, 0o700); err != nil {
		return nil, fmt.Errorf("create data dir: %w", err)
	}
	return &Store{dir: dataDir}, nil
}

func (s *Store) Path() string { return s.dir }

func (s *Store) SessionPath() string {
	return filepath.Join(s.dir, sessionFileName)
}

func (s *Store) keyPath() string {
	return filepath.Join(s.dir, keyFileName)
}

func (s *Store) loadOrCreateKey() ([]byte, error) {
	path := s.keyPath()
	data, err := os.ReadFile(path)
	if err == nil {
		if len(data) != keySize {
			return nil, fmt.Errorf("session key has wrong length %d", len(data))
		}
		return data, nil
	}
	if !errors.Is(err, os.ErrNotExist) {
		return nil, err
	}
	key := make([]byte, keySize)
	if _, err := io.ReadFull(rand.Reader, key); err != nil {
		return nil, err
	}
	if err := os.WriteFile(path, key, 0o600); err != nil {
		return nil, err
	}
	return key, nil
}

// Load returns AuthData from disk, or a fresh AuthData if none exists.
func (s *Store) Load() (*libgm.AuthData, bool, error) {
	s.mu.Lock()
	defer s.mu.Unlock()

	path := s.SessionPath()
	ciphertext, err := os.ReadFile(path)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return libgm.NewAuthData(), false, nil
		}
		return nil, false, err
	}
	key, err := s.loadOrCreateKey()
	if err != nil {
		return nil, false, err
	}
	plain, err := decrypt(key, ciphertext)
	if err != nil {
		return nil, false, fmt.Errorf("decrypt session: %w", err)
	}
	auth := libgm.NewAuthData()
	if err := json.Unmarshal(plain, auth); err != nil {
		return nil, false, fmt.Errorf("decode session: %w", err)
	}
	return auth, true, nil
}

// Save encrypts and writes AuthData.
func (s *Store) Save(auth *libgm.AuthData) error {
	s.mu.Lock()
	defer s.mu.Unlock()

	key, err := s.loadOrCreateKey()
	if err != nil {
		return err
	}
	plain, err := json.Marshal(auth)
	if err != nil {
		return err
	}
	ciphertext, err := encrypt(key, plain)
	if err != nil {
		return err
	}
	tmp := s.SessionPath() + ".tmp"
	if err := os.WriteFile(tmp, ciphertext, 0o600); err != nil {
		return err
	}
	return os.Rename(tmp, s.SessionPath())
}

// Clear deletes the encrypted session (keeps the key so re-pair can reuse it).
func (s *Store) Clear() error {
	s.mu.Lock()
	defer s.mu.Unlock()
	err := os.Remove(s.SessionPath())
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	return err
}

// CookiesPath is where Gaia pairing looks for browser cookies.
func (s *Store) CookiesPath() string {
	return filepath.Join(s.dir, "cookies.json")
}

func (s *Store) LoadCookies() (map[string]string, error) {
	data, err := os.ReadFile(s.CookiesPath())
	if err != nil {
		return nil, err
	}
	return ParseCookiesJSON(data)
}

func (s *Store) SaveCookies(cookies map[string]string) error {
	data, err := json.MarshalIndent(cookies, "", "  ")
	if err != nil {
		return err
	}
	return os.WriteFile(s.CookiesPath(), data, 0o600)
}

// SaveCookiesRaw writes a cookies export as-is (map or Chrome-extension array),
// after validating it parses.
func (s *Store) SaveCookiesRaw(data []byte) (map[string]string, error) {
	cookies, err := ParseCookiesJSON(data)
	if err != nil {
		return nil, err
	}
	if err := os.WriteFile(s.CookiesPath(), data, 0o600); err != nil {
		return nil, err
	}
	return cookies, nil
}

// cookieObject is one entry from Cookie-Editor / EditThisCookie style exports.
type cookieObject struct {
	Name   string `json:"name"`
	Value  string `json:"value"`
	Domain string `json:"domain"`
}

// ParseCookiesJSON accepts:
//  1. flat map: {"SID":"...","SAPISID":"..."}
//  2. Chrome extension array: [{"name":"SID","value":"...","domain":".google.com",...}, ...]
//  3. a browser "Copy as cURL" command containing a Cookie header (mautrix-style)
func ParseCookiesJSON(data []byte) (map[string]string, error) {
	trimmed := bytes.TrimSpace(data)
	if len(trimmed) == 0 {
		return nil, errors.New("cookies JSON is empty")
	}

	switch trimmed[0] {
	case '{':
		var cookies map[string]string
		if err := json.Unmarshal(trimmed, &cookies); err != nil {
			return nil, fmt.Errorf("parse cookie map: %w", err)
		}
		if len(cookies) == 0 {
			return nil, errors.New("cookie map is empty")
		}
		return cookies, nil
	case '[':
		var objs []cookieObject
		if err := json.Unmarshal(trimmed, &objs); err != nil {
			return nil, fmt.Errorf("parse cookie array: %w", err)
		}
		cookies := make(map[string]string, len(objs))
		for _, c := range objs {
			if c.Name == "" {
				continue
			}
			cookies[c.Name] = c.Value
		}
		if len(cookies) == 0 {
			return nil, errors.New("cookie array had no name/value entries")
		}
		return cookies, nil
	default:
		if cookies, ok := parseCurlCookies(string(trimmed)); ok {
			return cookies, nil
		}
		return nil, errors.New("cookies must be a JSON object map, Chrome-extension array, or a Copy-as-cURL command with a Cookie header")
	}
}

var (
	curlCookieHeader = regexp.MustCompile(`(?i)(?:-H|--header)\s+['"]Cookie:\s*([^'"]+)['"]`)
	curlCookieHeader2 = regexp.MustCompile(`(?i)(?:-H|--header)\s+\$?'Cookie:\s*([^']+)'`)
	curlCookieB      = regexp.MustCompile(`(?i)(?:-b|--cookie)\s+['"]([^'"]+)['"]`)
)

func parseCurlCookies(raw string) (map[string]string, bool) {
	var header string
	if m := curlCookieHeader.FindStringSubmatch(raw); len(m) == 2 {
		header = m[1]
	} else if m := curlCookieHeader2.FindStringSubmatch(raw); len(m) == 2 {
		header = m[1]
	} else if m := curlCookieB.FindStringSubmatch(raw); len(m) == 2 {
		header = m[1]
	} else {
		return nil, false
	}
	cookies := parseCookieHeader(header)
	return cookies, len(cookies) > 0
}

func parseCookieHeader(header string) map[string]string {
	out := make(map[string]string)
	for _, part := range strings.Split(header, ";") {
		part = strings.TrimSpace(part)
		if part == "" {
			continue
		}
		name, val, ok := strings.Cut(part, "=")
		if !ok || name == "" {
			continue
		}
		out[strings.TrimSpace(name)] = strings.TrimSpace(val)
	}
	return out
}

// MissingRequiredCookies lists Gaia-required cookie names that are absent.
func MissingRequiredCookies(cookies map[string]string) []string {
	var missing []string
	for _, name := range RequiredGaiaCookies {
		if v, ok := cookies[name]; !ok || strings.TrimSpace(v) == "" {
			missing = append(missing, name)
		}
	}
	return missing
}

// CookieHints returns soft warnings (non-fatal) for Gaia pairing readiness.
func CookieHints(cookies map[string]string) []string {
	var hints []string
	if _, ok := cookies["__Secure-1PSIDTS"]; !ok {
		hints = append(hints, "optional __Secure-1PSIDTS missing — include it if Google still returns 401 after a full SID/HSID/APISID export")
	}
	return hints
}

// ValidateGaiaCookies returns an error if required cookies for SignInGaia are missing.
func ValidateGaiaCookies(cookies map[string]string) error {
	missing := MissingRequiredCookies(cookies)
	if len(missing) == 0 {
		return nil
	}
	return fmt.Errorf("incomplete Google cookies for Gaia (missing %s). Export while logged in via a private window at https://accounts.google.com/AccountChooser?continue=https://messages.google.com/web/config — need SID, HSID, SSID, OSID, APISID, SAPISID (Cookie-Editor export of only messages.google.com is not enough). Or use QR pairing (POST /pair/qr) which needs no cookies", strings.Join(missing, ", "))
}

func encrypt(key, plain []byte) ([]byte, error) {
	block, err := aes.NewCipher(key)
	if err != nil {
		return nil, err
	}
	gcm, err := cipher.NewGCM(block)
	if err != nil {
		return nil, err
	}
	nonce := make([]byte, gcm.NonceSize())
	if _, err := io.ReadFull(rand.Reader, nonce); err != nil {
		return nil, err
	}
	return gcm.Seal(nonce, nonce, plain, nil), nil
}

func decrypt(key, ciphertext []byte) ([]byte, error) {
	block, err := aes.NewCipher(key)
	if err != nil {
		return nil, err
	}
	gcm, err := cipher.NewGCM(block)
	if err != nil {
		return nil, err
	}
	ns := gcm.NonceSize()
	if len(ciphertext) < ns {
		return nil, errors.New("ciphertext too short")
	}
	nonce, data := ciphertext[:ns], ciphertext[ns:]
	return gcm.Open(nil, nonce, data, nil)
}

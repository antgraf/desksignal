package session

import (
	"crypto/aes"
	"crypto/cipher"
	"crypto/rand"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"sync"

	"go.mau.fi/mautrix-gmessages/pkg/libgm"
)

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

// SaveCookiesJSON writes a cookies.json helper file (plaintext map for Gaia prep).
func (s *Store) CookiesPath() string {
	return filepath.Join(s.dir, "cookies.json")
}

func (s *Store) LoadCookies() (map[string]string, error) {
	data, err := os.ReadFile(s.CookiesPath())
	if err != nil {
		return nil, err
	}
	var cookies map[string]string
	if err := json.Unmarshal(data, &cookies); err != nil {
		return nil, err
	}
	return cookies, nil
}

func (s *Store) SaveCookies(cookies map[string]string) error {
	data, err := json.MarshalIndent(cookies, "", "  ")
	if err != nil {
		return err
	}
	return os.WriteFile(s.CookiesPath(), data, 0o600)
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

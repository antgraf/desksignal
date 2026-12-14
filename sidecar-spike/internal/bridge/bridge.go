package bridge

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"github.com/google/uuid"
	"github.com/rs/zerolog"
	"github.com/skip2/go-qrcode"
	"go.mau.fi/mautrix-gmessages/pkg/libgm"
	"go.mau.fi/mautrix-gmessages/pkg/libgm/events"
	"go.mau.fi/mautrix-gmessages/pkg/libgm/gmproto"
	"go.mau.fi/util/exhttp"

	"desksignal/s0-sms-spike/internal/session"
)

// LibgmModuleVersion is the pinned go.mau.fi/mautrix-gmessages module version.
const LibgmModuleVersion = "v0.2611.0"

// Bridge wraps libgm behind a small IPC-friendly API.
type Bridge struct {
	log   zerolog.Logger
	store *session.Store

	mu     sync.Mutex
	auth   *libgm.AuthData
	client *libgm.Client
	status StatusSnapshot

	subsMu sync.Mutex
	subs   map[chan Event]struct{}

	pairCancel context.CancelFunc
	bgCtx      context.Context
	bgCancel   context.CancelFunc
}

func New(store *session.Store, log zerolog.Logger) (*Bridge, error) {
	auth, loaded, err := store.Load()
	if err != nil {
		return nil, err
	}
	bg, cancel := context.WithCancel(context.Background())
	b := &Bridge{
		log:   log,
		store: store,
		auth:  auth,
		subs:  make(map[chan Event]struct{}),
		status: StatusSnapshot{
			State:         "unpaired",
			SessionOnDisk: loaded,
			UpdatedAt:     time.Now().UTC(),
			LibgmVersion:  LibgmModuleVersion,
		},
		bgCtx:    bg,
		bgCancel: cancel,
	}
	if loaded && auth.Browser != nil && auth.TachyonAuthToken != nil {
		b.status.State = "paired"
		b.status.Paired = true
		if auth.Mobile != nil {
			b.status.PhoneID = auth.Mobile.GetSourceID()
		}
	}
	return b, nil
}

func (b *Bridge) Close() {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.pairCancel != nil {
		b.pairCancel()
		b.pairCancel = nil
	}
	if b.client != nil {
		b.client.Disconnect()
		b.client = nil
	}
	if b.bgCancel != nil {
		b.bgCancel()
	}
}

func (b *Bridge) Status() StatusSnapshot {
	b.mu.Lock()
	defer b.mu.Unlock()
	s := b.status
	if b.client != nil {
		s.Connected = b.client.IsConnected()
		s.Paired = b.client.IsLoggedIn() || (b.auth != nil && b.auth.Browser != nil)
	}
	s.SessionOnDisk = fileExists(b.store.SessionPath())
	s.UpdatedAt = time.Now().UTC()
	s.LibgmVersion = LibgmModuleVersion
	return s
}

func (b *Bridge) Subscribe(buffer int) chan Event {
	if buffer < 16 {
		buffer = 16
	}
	ch := make(chan Event, buffer)
	b.subsMu.Lock()
	b.subs[ch] = struct{}{}
	b.subsMu.Unlock()
	return ch
}

func (b *Bridge) Unsubscribe(ch chan Event) {
	b.subsMu.Lock()
	if _, ok := b.subs[ch]; ok {
		delete(b.subs, ch)
		close(ch)
	}
	b.subsMu.Unlock()
}

func (b *Bridge) emit(evt Event) {
	b.subsMu.Lock()
	defer b.subsMu.Unlock()
	for ch := range b.subs {
		select {
		case ch <- evt:
		default:
			b.log.Warn().Str("type", evt.Type).Msg("dropping event; subscriber slow")
		}
	}
}

func (b *Bridge) setStatus(mut func(*StatusSnapshot)) {
	b.mu.Lock()
	mut(&b.status)
	b.status.UpdatedAt = time.Now().UTC()
	snap := b.status
	b.mu.Unlock()
	b.emit(NewEvent("status", map[string]any{
		"state":          snap.State,
		"paired":         snap.Paired,
		"connected":      snap.Connected,
		"needs_reauth":   snap.NeedsReauth,
		"phone_id":       snap.PhoneID,
		"session_on_disk": snap.SessionOnDisk,
		"last_error":     snap.LastError,
	}))
}

func (b *Bridge) ensureClient() *libgm.Client {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.client != nil {
		return b.client
	}
	cli := libgm.NewClient(b.auth, nil, b.log.With().Str("component", "libgm").Logger(), exhttp.SensibleClientSettings)
	cli.SetEventHandler(b.onLibgmEvent)
	b.client = cli
	return cli
}

func (b *Bridge) resetClient() {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.client != nil {
		b.client.Disconnect()
		b.client = nil
	}
}

// liveContext returns a cancelable child of the process-lifetime bgCtx.
// Pairing/connect must NOT use the HTTP request context: POST handlers return
// immediately and would cancel SignInGaia / QR long-poll with "context canceled".
func (b *Bridge) liveContext() (context.Context, context.CancelFunc) {
	return context.WithCancel(b.bgCtx)
}

// Connect restores a persisted session and starts long-poll.
// The request ctx is ignored for the long-poll lifetime; use Disconnect/Close to stop.
func (b *Bridge) Connect(_ context.Context) error {
	auth := b.auth
	if auth == nil || auth.Browser == nil || auth.TachyonAuthToken == nil {
		return fmt.Errorf("no paired session on disk")
	}
	cli := b.ensureClient()
	ctx, cancel := b.liveContext()
	b.mu.Lock()
	if b.pairCancel != nil {
		b.pairCancel()
	}
	b.pairCancel = cancel
	b.mu.Unlock()
	if err := cli.Connect(ctx); err != nil {
		cancel()
		b.setStatus(func(s *StatusSnapshot) {
			s.State = "needs_reauth"
			s.NeedsReauth = true
			s.LastError = err.Error()
		})
		b.emit(NewEvent("needs_reauth", map[string]any{"reason": "connect_failed", "error": err.Error()}))
		return err
	}
	b.setStatus(func(s *StatusSnapshot) {
		s.State = "paired"
		s.Paired = true
		s.Connected = true
		s.NeedsReauth = false
		s.LastError = ""
	})
	return nil
}

// StartPairQR begins QR pairing. Emits qr + paired / needs_reauth events.
// parent is ignored for lifetime (kept for API compatibility with IPC).
func (b *Bridge) StartPairQR(_ context.Context) (string, error) {
	b.mu.Lock()
	if b.status.State == "pairing" {
		b.mu.Unlock()
		return "", fmt.Errorf("pairing already in progress")
	}
	if b.pairCancel != nil {
		b.pairCancel()
		b.pairCancel = nil
	}
	// Fresh crypto material for a new pair attempt.
	b.auth = libgm.NewAuthData()
	if b.client != nil {
		b.client.Disconnect()
		b.client = nil
	}
	b.mu.Unlock()

	cli := b.ensureClient()
	ctx, cancel := b.liveContext()
	b.mu.Lock()
	b.pairCancel = cancel
	b.mu.Unlock()

	b.setStatus(func(s *StatusSnapshot) {
		s.State = "pairing"
		s.NeedsReauth = false
		s.LastError = ""
		s.Paired = false
	})

	qrURL, err := cli.StartLogin(ctx)
	if err != nil {
		cancel()
		b.setStatus(func(s *StatusSnapshot) {
			s.State = "error"
			s.LastError = err.Error()
		})
		return "", err
	}

	qrPath := filepath.Join(b.store.Path(), "pair-qr.png")
	if err := qrcode.WriteFile(qrURL, qrcode.Medium, 512, qrPath); err != nil {
		b.log.Warn().Err(err).Msg("failed to write QR PNG; URL still usable")
		qrPath = ""
	}

	b.emit(NewEvent("qr", map[string]any{
		"url":      qrURL,
		"png_path": qrPath,
		"deprecated": true,
		"how": "QR login appears removed from current Google Messages (Device pairing has no scanner — only messages.google.com + emoji). Do not open qr_url in a browser. Prefer POST /pair/gaia with a full SID/HSID/APISID cookie set.",
	}))
	return qrURL, nil
}

// SetCookiesJSON stores a flat-map or Chrome-extension cookie export for Gaia pairing.
func (b *Bridge) SetCookiesJSON(data []byte) (map[string]string, error) {
	cookies, err := b.store.SaveCookiesRaw(data)
	if err != nil {
		return nil, err
	}
	b.emit(NewEvent("cookies_saved", map[string]any{
		"count":    len(cookies),
		"hints":    session.CookieHints(cookies),
		"missing":  session.MissingRequiredCookies(cookies),
		"names":    cookieNames(cookies),
		"gaia_ok":  session.ValidateGaiaCookies(cookies) == nil,
	}))
	return cookies, nil
}

func cookieNames(cookies map[string]string) []string {
	names := make([]string, 0, len(cookies))
	for n := range cookies {
		names = append(names, n)
	}
	return names
}

// StartPairGaia begins Google-account emoji pairing. Requires cookies on AuthData.
// parent is ignored for lifetime (kept for API compatibility with IPC).
func (b *Bridge) StartPairGaia(_ context.Context) error {
	cookies, err := b.store.LoadCookies()
	if err != nil {
		return fmt.Errorf("load cookies.json: %w (export Google Messages web cookies first; Cookie-Editor array or flat map both OK)", err)
	}
	if len(cookies) == 0 {
		return fmt.Errorf("cookies.json is empty")
	}
	if err := session.ValidateGaiaCookies(cookies); err != nil {
		return err
	}
	if hints := session.CookieHints(cookies); len(hints) > 0 {
		b.log.Warn().Strs("hints", hints).Int("cookie_count", len(cookies)).Msg("cookies may be incomplete for Gaia")
	}

	b.mu.Lock()
	if b.status.State == "pairing" {
		b.mu.Unlock()
		return fmt.Errorf("pairing already in progress")
	}
	if b.pairCancel != nil {
		b.pairCancel()
		b.pairCancel = nil
	}
	b.auth = libgm.NewAuthData()
	b.auth.SetCookies(cookies)
	if b.client != nil {
		b.client.Disconnect()
		b.client = nil
	}
	b.mu.Unlock()

	cli := b.ensureClient()
	ctx, cancel := b.liveContext()
	b.mu.Lock()
	b.pairCancel = cancel
	b.mu.Unlock()

	b.setStatus(func(s *StatusSnapshot) {
		s.State = "pairing"
		s.NeedsReauth = false
		s.LastError = ""
		s.Paired = false
	})

	go func() {
		// Narrow cookie jar to Gaia essentials (avoid odd third-party cookies).
		b.mu.Lock()
		if b.auth != nil {
			b.auth.SetCookies(session.GaiaCookieSubset(b.auth.Cookies))
		}
		b.mu.Unlock()

		// mautrix does FetchConfig before StartGaiaPairing so cookies can refresh.
		if err := cli.FetchConfig(ctx); err != nil {
			msg := explainGaiaErr(err)
			b.log.Err(err).Msg("gaia FetchConfig failed")
			b.setStatus(func(s *StatusSnapshot) {
				s.State = "error"
				s.LastError = msg
			})
			b.emit(NewEvent("error", map[string]any{"message": msg, "phase": "gaia_config"}))
			return
		}
		// libgm builds device id as messages-web-{SessionID}. A nil UUID becomes
		// all zeros and Google may reject SignInGaia with permission denied.
		if b.auth != nil && b.auth.SessionID == uuid.Nil {
			b.auth.SessionID = uuid.New()
			b.log.Info().Str("session_id", b.auth.SessionID.String()).Msg("generated SessionID after config lacked device id")
		}
		email := ""
		if cli.Config != nil && cli.Config.GetDeviceInfo() != nil {
			email = cli.Config.GetDeviceInfo().GetEmail()
		}
		b.emit(NewEvent("gaia_config", map[string]any{
			"email":            email,
			"session_id":       b.auth.SessionID.String(),
			"has_device_info":  cli.Config != nil && cli.Config.GetDeviceInfo() != nil,
			"note":             "Confirm this email matches the Google account signed into Messages on the phone",
		}))

		err := cli.DoGaiaPairing(ctx, func(emoji string) {
			b.emit(NewEvent("emoji", map[string]any{"emoji": emoji}))
		})
		if err != nil {
			msg := explainGaiaErr(err)
			b.log.Err(err).Str("config_email", email).Msg("gaia pairing failed")
			b.setStatus(func(s *StatusSnapshot) {
				s.State = "error"
				s.LastError = msg
			})
			b.emit(NewEvent("error", map[string]any{
				"message":      msg,
				"phase":        "gaia_pair",
				"config_email": email,
			}))
		}
	}()
	return nil
}

func explainGaiaErr(err error) string {
	switch {
	case errors.Is(err, events.ErrCallerNoPermission):
		return "Google rejected Gaia SignIn (HTTP 403: caller does not have permission). " +
			"Cookies worked for /web/config but SignInGaia was refused. Check: " +
			"(1) Phone Messages → profile → Device pairing is in Google Account pairing mode " +
			"(not QR-only; use “Switch to Google Account pairing” if shown). " +
			"(2) Same Google account on phone and in the gaia_config email event. " +
			"(3) Unpair all web/tablet devices, keep Messages open on Wi‑Fi, retry with a brand-new " +
			"Firefox private AccountChooser→/web/config cookie capture. " +
			"(4) If first-party messages.google.com emoji works but this keeps 403-ing, " +
			"Google may be blocking unofficial clients for this account — S0 Gaia path blocked."
	case errors.Is(err, events.ErrInvalidCredentials):
		return "Google rejected cookies (invalid credentials). Re-export a fresh set; do not reuse rotated Chrome cookies."
	case errors.Is(err, libgm.ErrNoDevicesFound):
		return "No phone devices found for Gaia pairing. On the phone open Google Messages, ensure you're signed into the same Google account, and that device/account pairing is available."
	default:
		return err.Error()
	}
}

// Disconnect tears down the live client without wiping the session file.
func (b *Bridge) Disconnect() {
	b.mu.Lock()
	if b.pairCancel != nil {
		b.pairCancel()
		b.pairCancel = nil
	}
	if b.client != nil {
		b.client.Disconnect()
		b.client = nil
	}
	b.mu.Unlock()
	b.setStatus(func(s *StatusSnapshot) {
		s.Connected = false
		if s.State == "pairing" {
			s.State = "unpaired"
		}
	})
}

// Unpair clears session on disk and disconnects.
func (b *Bridge) Unpair() error {
	b.Disconnect()
	if err := b.store.Clear(); err != nil {
		return err
	}
	b.mu.Lock()
	b.auth = libgm.NewAuthData()
	b.mu.Unlock()
	b.setStatus(func(s *StatusSnapshot) {
		s.State = "unpaired"
		s.Paired = false
		s.Connected = false
		s.NeedsReauth = false
		s.PhoneID = ""
		s.SessionOnDisk = false
		s.LastError = ""
	})
	b.emit(NewEvent("unpaired", nil))
	return nil
}

func (b *Bridge) persist() {
	b.mu.Lock()
	auth := b.auth
	b.mu.Unlock()
	if auth == nil {
		return
	}
	if err := b.store.Save(auth); err != nil {
		b.log.Err(err).Msg("failed to persist session")
		b.emit(NewEvent("error", map[string]any{"message": err.Error(), "phase": "persist"}))
		return
	}
	b.setStatus(func(s *StatusSnapshot) {
		s.SessionOnDisk = true
	})
}

func (b *Bridge) onLibgmEvent(raw any) {
	switch evt := raw.(type) {
	case *events.PairSuccessful:
		phoneID := evt.PhoneID
		b.setStatus(func(s *StatusSnapshot) {
			s.State = "paired"
			s.Paired = true
			s.NeedsReauth = false
			s.PhoneID = phoneID
			s.LastError = ""
		})
		b.persist()
		b.emit(NewEvent("paired", map[string]any{"phone_id": phoneID}))

	case *events.AuthTokenRefreshed:
		b.persist()
		b.emit(NewEvent("auth_token_refreshed", nil))

	case *events.ClientReady:
		b.setStatus(func(s *StatusSnapshot) {
			s.State = "paired"
			s.Paired = true
			s.Connected = true
		})
		b.emit(NewEvent("ready", map[string]any{"session_id": evt.SessionID}))

	case *events.BrowserActive:
		b.emit(NewEvent("browser_active", map[string]any{"session_id": evt.SessionID}))

	case *libgm.WrappedMessage:
		if evt.IsOld {
			return
		}
		b.emit(NewEvent("message_in", messagePayload(evt.Message)))

	case *gmproto.RevokePairData:
		b.handleRevocation("revoked", fmt.Sprintf("pair revoked: %v", evt.GetRevokedDevice()))

	case *events.GaiaLoggedOut:
		b.handleRevocation("gaia_logged_out", "Google Messages session logged out")

	case *events.ListenFatalError:
		msg := evt.Error.Error()
		if looksLikeAuthFailure(msg) {
			b.handleRevocation("listen_fatal_auth", msg)
			return
		}
		b.setStatus(func(s *StatusSnapshot) {
			s.LastError = msg
			s.Connected = false
		})
		b.emit(NewEvent("error", map[string]any{"message": msg, "phase": "listen"}))

	case *events.ListenTemporaryError:
		b.emit(NewEvent("listen_temporary_error", map[string]any{"error": evt.Error.Error()}))

	case *events.ListenRecovered:
		b.emit(NewEvent("listen_recovered", nil))

	case *events.PhoneNotResponding:
		b.emit(NewEvent("phone_not_responding", nil))

	case *events.PhoneRespondingAgain:
		b.emit(NewEvent("phone_responding_again", nil))

	default:
		b.log.Debug().Type("evt", raw).Msg("unhandled libgm event")
	}
}

func (b *Bridge) handleRevocation(reason, detail string) {
	b.resetClient()
	_ = b.store.Clear()
	b.mu.Lock()
	b.auth = libgm.NewAuthData()
	b.mu.Unlock()
	b.setStatus(func(s *StatusSnapshot) {
		s.State = "needs_reauth"
		s.NeedsReauth = true
		s.Paired = false
		s.Connected = false
		s.SessionOnDisk = false
		s.LastError = detail
	})
	b.emit(NewEvent("needs_reauth", map[string]any{
		"reason": reason,
		"detail": detail,
	}))
}

func messagePayload(msg *gmproto.Message) map[string]any {
	text := extractText(msg)
	from := ""
	if p := msg.GetSenderParticipant(); p != nil {
		from = firstNonEmpty(p.GetFormattedNumber(), p.GetFullName(), p.GetFirstName())
		if from == "" && p.GetID() != nil {
			from = p.GetID().GetNumber()
		}
	}
	return map[string]any{
		"id":              msg.GetMessageID(),
		"conversation_id": msg.GetConversationID(),
		"participant_id":  msg.GetParticipantID(),
		"from":            from,
		"text":            text,
		"timestamp_ms":    msg.GetTimestamp(),
		"subject":         msg.GetSubject(),
	}
}

func extractText(msg *gmproto.Message) string {
	var parts []string
	for _, info := range msg.GetMessageInfo() {
		if mc := info.GetMessageContent(); mc != nil {
			if c := mc.GetContent(); c != "" {
				parts = append(parts, c)
			}
		}
	}
	return strings.Join(parts, "\n")
}

func firstNonEmpty(vals ...string) string {
	for _, v := range vals {
		if strings.TrimSpace(v) != "" {
			return v
		}
	}
	return ""
}

func looksLikeAuthFailure(msg string) bool {
	l := strings.ToLower(msg)
	return strings.Contains(l, "invalid authentication") ||
		strings.Contains(l, "permission") ||
		strings.Contains(l, "unauthenticated") ||
		strings.Contains(l, "not logged in") ||
		strings.Contains(l, "no auth token")
}

func fileExists(path string) bool {
	_, err := os.Stat(path)
	return err == nil
}

package bridge

import "time"

// Event is the JSON shape emitted on GET /events and used by SmsBridge consumers.
type Event struct {
	Type string         `json:"type"`
	TS   time.Time      `json:"ts"`
	Data map[string]any `json:"data,omitempty"`
}

func NewEvent(typ string, data map[string]any) Event {
	return Event{Type: typ, TS: time.Now().UTC(), Data: data}
}

// StatusSnapshot is returned by GET /status.
type StatusSnapshot struct {
	State         string    `json:"state"` // unpaired | pairing | paired | needs_reauth | error
	Paired        bool      `json:"paired"`
	Connected     bool      `json:"connected"`
	NeedsReauth   bool      `json:"needs_reauth"`
	PhoneID       string    `json:"phone_id,omitempty"`
	SessionOnDisk bool      `json:"session_on_disk"`
	LastError     string    `json:"last_error,omitempty"`
	UpdatedAt     time.Time `json:"updated_at"`
	LibgmVersion  string    `json:"libgm_version"`
}

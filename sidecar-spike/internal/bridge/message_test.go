package bridge

import (
	"testing"

	"go.mau.fi/mautrix-gmessages/pkg/libgm/gmproto"
)

func TestExtractTextAndPayload(t *testing.T) {
	msg := &gmproto.Message{
		MessageID:      "mid-1",
		ConversationID: "cid-1",
		ParticipantID:  "pid-1",
		Timestamp:      1700000000000,
		MessageInfo: []*gmproto.MessageInfo{
			{Data: &gmproto.MessageInfo_MessageContent{
				MessageContent: &gmproto.MessageContent{Content: "Hello"},
			}},
			{Data: &gmproto.MessageInfo_MessageContent{
				MessageContent: &gmproto.MessageContent{Content: "World"},
			}},
		},
		SenderParticipant: &gmproto.Participant{
			FormattedNumber: "+15550001111",
			FullName:        "Test User",
		},
	}
	if got := extractText(msg); got != "Hello\nWorld" {
		t.Fatalf("text=%q", got)
	}
	p := messagePayload(msg)
	if p["from"] != "+15550001111" {
		t.Fatalf("from=%v", p["from"])
	}
	if p["text"] != "Hello\nWorld" {
		t.Fatalf("text=%v", p["text"])
	}
	if p["id"] != "mid-1" {
		t.Fatalf("id=%v", p["id"])
	}
}

func TestLooksLikeAuthFailure(t *testing.T) {
	if !looksLikeAuthFailure("Request had invalid authentication credentials") {
		t.Fatal("expected auth failure")
	}
	if looksLikeAuthFailure("temporary network blip") {
		t.Fatal("expected non-auth")
	}
}

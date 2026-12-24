namespace DeskSignal.Messages;

/// <param name="Text">Full text from a notification. When <paramref name="Source"/> is "list" it can be shortened.</param>
/// <param name="Source">"notification" or "list".</param>
public sealed record IncomingMessage(string ConversationId, string From, string Text, string Source, DateTimeOffset ReceivedAt);

public sealed record Conversation(string ConversationId, string Name, string Snippet, bool Unread, bool Muted, string Time, string AccountPath);

/// <param name="Kind">"sms", "rcs" or null when the page does not say.</param>
/// <param name="Status">"sending", "sent", "delivered", "read", "failed" or null.</param>
/// <param name="Time">The time as Google Messages displays it.</param>
public sealed record Message(string MessageId, bool Outgoing, string Text, string? Kind, string? Status, string Time);

/// <param name="Status">
/// "sent", "delivered", "read", "accepted" (in the thread, no delivery status shown), "failed", or
/// "unknown": it may have been sent, so check the conversation and never resend automatically.
/// </param>
public sealed record SendResult(string Status, string? MessageId, string? Kind, string? ConversationId);

/// <summary>Only pass back after the user confirms this exact saved contact.</summary>
public sealed record ContactConfirmation(string Recipient, string ThreadPath);

/// <summary>The helper refused or could not finish a request. For sends, nothing was sent.</summary>
public sealed class MessagesException(string code, string message, string? recipient = null, ContactConfirmation? confirmation = null) : Exception(message)
{
    public string Code { get; } = code;

    /// <summary>For "recipient_unverified": the name shown on the conversation that opened.</summary>
    public string? Recipient { get; } = recipient;

    /// <summary>Absent for conflicts and unidentifiable recipients. Never retry those automatically.</summary>
    public ContactConfirmation? Confirmation { get; } = confirmation;
}

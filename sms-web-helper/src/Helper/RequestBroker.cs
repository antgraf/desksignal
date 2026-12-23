using System.Text.Json.Nodes;

namespace DeskSignal.Messages.Helper;

/// <summary>
/// Hands requests to the page one at a time and guarantees each gets exactly one reply.
/// A send that was handed over but never answered is "unknown", because it may have left. Not thread-safe.
/// </summary>
internal sealed class RequestBroker(Action<JsonObject> reply, Action<JsonObject> toPage, TimeProvider time)
{
    public static readonly TimeSpan Timeout = TimeSpan.FromSeconds(120);
    private static readonly HashSet<string> PageMethods = ["conversations.list", "messages.list", "send"];

    private sealed record Request(int PageId, JsonNode? ClientId, string Method, JsonObject Params);

    private readonly Queue<Request> _waiting = new();
    private Request? _active;
    private long _activeSince;
    private int _lastPageId;

    public static bool Handles(string method) => PageMethods.Contains(method);

    public void Submit(JsonNode? clientId, string method, JsonObject parameters)
    {
        _waiting.Enqueue(new Request(++_lastPageId, clientId, method, parameters));
        StartNext();
    }

    public void OnPageReply(JsonObject message)
    {
        if (_active is not { } active || message["id"] is not JsonValue id || !id.TryGetValue(out int pageId) || pageId != active.PageId) return;
        _active = null;
        var key = message.ContainsKey("error") ? "error" : "result";
        reply(new JsonObject { ["id"] = active.ClientId?.DeepClone(), [key] = message[key]?.DeepClone() });
        StartNext();
    }

    /// <summary>The page was replaced or crashed, so no pending request will be answered by it.</summary>
    public void Interrupt()
    {
        AbandonActive("The page reloaded before this finished.");
        while (_waiting.TryDequeue(out var request)) Fail(request, "interrupted", "The page reloaded before this started. Nothing was sent.");
    }

    public void CheckTimeout()
    {
        if (_active is null || time.GetElapsedTime(_activeSince) < Timeout) return;
        AbandonActive("The page did not answer in time.");
        StartNext();
    }

    private void StartNext()
    {
        if (_active is not null || !_waiting.TryDequeue(out var next)) return;
        _active = next;
        _activeSince = time.GetTimestamp();
        try
        {
            toPage(new JsonObject { ["id"] = next.PageId, ["method"] = next.Method, ["params"] = next.Params.DeepClone() });
        }
        catch (Exception)
        {
            // The browser is failing. It may still have taken the request, so the usual rule for sends applies.
            AbandonActive("The browser did not accept the request.");
            StartNext();
        }
    }

    private void AbandonActive(string reason)
    {
        if (_active is not { } active) return;
        _active = null;
        if (active.Method != "send") { Fail(active, "interrupted", reason); return; }
        reply(new JsonObject
        {
            ["id"] = active.ClientId?.DeepClone(),
            ["result"] = new JsonObject
            {
                ["status"] = "unknown", ["messageId"] = null, ["kind"] = null,
                ["conversationId"] = active.Params["conversationId"]?.DeepClone(),
            },
        });
    }

    private void Fail(Request request, string code, string message) => reply(Replies.Error(request.ClientId, code, message));
}

internal static class Replies
{
    public static JsonObject Error(JsonNode? id, string code, string message) =>
        new() { ["id"] = id?.DeepClone(), ["error"] = new JsonObject { ["code"] = code, ["message"] = message } };

    public static JsonObject Result(JsonNode? id, JsonObject result) => new() { ["id"] = id?.DeepClone(), ["result"] = result };
}

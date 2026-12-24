using System.Collections.Concurrent;
using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace DeskSignal.Messages;

/// <summary>
/// Runs desksignal-messages.exe and exposes it as events and methods.
/// Subscribe to the events before calling <see cref="Start"/>. Events arrive on a background thread.
/// </summary>
public sealed class MessagesHelper : IAsyncDisposable
{
    private sealed record Pending(TaskCompletionSource<JsonNode?> Completion, string Method, JsonObject Params);

    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web);
    private readonly ConcurrentDictionary<int, Pending> _pending = new();
    private readonly SemaphoreSlim _writeLock = new(1, 1);
    private readonly Process _process;
    private Task _reader = Task.CompletedTask;
    private volatile bool _ended;
    private int _lastId;

    public MessagesHelper(string helperPath, params IEnumerable<string> arguments)
    {
        var info = new ProcessStartInfo(helperPath)
        {
            UseShellExecute = false,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            StandardInputEncoding = new UTF8Encoding(false),
            StandardOutputEncoding = new UTF8Encoding(false),
        };
        foreach (var argument in arguments) info.ArgumentList.Add(argument);
        info.ArgumentList.Add("--stdio");
        _process = new Process { StartInfo = info };
    }

    /// <summary>Raised with the new value of <see cref="State"/>.</summary>
    public event Action<string>? StateChanged;
    public event Action<IncomingMessage>? MessageReceived;

    /// <summary>Raised with a code and a detail, for example "navigation_blocked" and the host name.</summary>
    public event Action<string, string>? Warning;

    /// <summary>Raised once when the helper stops. The reason is null for a normal exit.</summary>
    public event Action<string?>? Stopped;

    /// <summary>
    /// "loading", "signed_out", "pairing", "ready", "phone_offline", "paused", "in_use_elsewhere",
    /// "network_error", "layout_changed" or "stopped". Requests only work in "ready".
    /// </summary>
    public string State { get; private set; } = "loading";

    public void Start()
    {
        _process.Start();
        _reader = Task.Run(ReadAsync);
    }

    /// <summary>Opens the Google Messages window, for signing in or pairing.</summary>
    public Task ShowAsync(CancellationToken cancel = default) => CallAsync("show", [], cancel);

    public Task HideAsync(CancellationToken cancel = default) => CallAsync("hide", [], cancel);

    /// <summary>Clears the Google sign-in stored by the helper on this computer.</summary>
    public Task SignOutAsync(CancellationToken cancel = default) => CallAsync("sign_out", [], cancel);

    public async Task<IReadOnlyList<Conversation>> ListConversationsAsync(int limit = 25, CancellationToken cancel = default) =>
        Read<List<Conversation>>((await CallAsync("conversations.list", new() { ["limit"] = limit }, cancel))?["conversations"]);

    /// <summary>Opens the conversation to read it, which can mark it as read on the phone.</summary>
    public async Task<IReadOnlyList<Message>> ListMessagesAsync(string conversationId, int limit = 25, CancellationToken cancel = default, string? accountPath = null)
    {
        var parameters = ThreadParameters(conversationId, accountPath);
        parameters["limit"] = limit;
        return Read<List<Message>>((await CallAsync("messages.list", parameters, cancel))?["messages"]);
    }

    public Task<SendResult> SendAsync(string conversationId, string text, CancellationToken cancel = default, string? accountPath = null)
    {
        var parameters = ThreadParameters(conversationId, accountPath);
        parameters["text"] = text;
        return SendAsync(parameters, cancel);
    }

    private static JsonObject ThreadParameters(string conversationId, string? accountPath)
    {
        var parameters = new JsonObject { ["conversationId"] = conversationId };
        if (accountPath is not null) parameters["accountPath"] = accountPath;
        return parameters;
    }

    /// <param name="confirmation">
    /// Google Messages shows a saved contact's name instead of the number. By default that stops the send with
    /// "recipient_unverified". Only pass <see cref="MessagesException.Confirmation"/> after explicit user approval.
    /// </param>
    public Task<SendResult> SendToNumberAsync(string number, string text, ContactConfirmation? confirmation = null, CancellationToken cancel = default) =>
        SendAsync(new JsonObject { ["to"] = number, ["text"] = text, ["confirmation"] = JsonSerializer.SerializeToNode(confirmation, Json) }, cancel);

    private async Task<SendResult> SendAsync(JsonObject parameters, CancellationToken cancel) =>
        Read<SendResult>(await CallAsync("send", parameters, cancel));

    private static T Read<T>(JsonNode? node) =>
        node.Deserialize<T>(Json) ?? throw new MessagesException("internal", "The helper returned an unexpected reply.");

    /// <remarks>Cancelling stops waiting; a send that already reached the helper may still go out.</remarks>
    private async Task<JsonNode?> CallAsync(string method, JsonObject parameters, CancellationToken cancel)
    {
        var id = Interlocked.Increment(ref _lastId);
        var pending = new Pending(new(TaskCreationOptions.RunContinuationsAsynchronously), method, parameters);
        await _writeLock.WaitAsync(cancel);
        try
        {
            _pending[id] = pending;
            if (_ended) { _pending.TryRemove(id, out _); throw new MessagesException("helper_stopped", "The helper is not running."); }
            var line = new JsonObject { ["id"] = id, ["method"] = method, ["params"] = parameters.DeepClone() }.ToJsonString();
            await _process.StandardInput.WriteLineAsync(line);
            await _process.StandardInput.FlushAsync(CancellationToken.None);
        }
        catch (IOException) { } // The helper is stopping; ReadAsync settles this request.
        finally { _writeLock.Release(); }

        try { return await pending.Completion.Task.WaitAsync(cancel); }
        finally { _pending.TryRemove(id, out _); }
    }

    private async Task ReadAsync()
    {
        string? reason = null;
        while (await _process.StandardOutput.ReadLineAsync() is { } line)
        {
            JsonObject? message;
            try { message = JsonNode.Parse(line) as JsonObject; } catch (JsonException) { continue; }
            if (message is null) continue;
            if ((string?)message["event"] == "fatal") reason = (string?)message["message"];
            Dispatch(message);
        }

        _ended = true;
        foreach (var (_, request) in _pending)
        {
            // A send may have gone out just before the helper stopped, so it must not look like a clean failure.
            if (request.Method == "send")
            {
                request.Completion.TrySetResult(new JsonObject { ["status"] = "unknown", ["conversationId"] = request.Params["conversationId"]?.DeepClone() });
            }
            else
            {
                request.Completion.TrySetException(new MessagesException("helper_stopped", reason ?? "The helper stopped."));
            }
        }
        SetState("stopped");
        Raise(() => Stopped?.Invoke(reason));
    }

    private void Dispatch(JsonObject message)
    {
        switch ((string?)message["event"])
        {
            case "state":
                SetState((string)message["state"]!);
                break;
            case "message":
                var incoming = Read<IncomingMessage>(message);
                Raise(() => MessageReceived?.Invoke(incoming));
                break;
            case "warning":
                Raise(() => Warning?.Invoke((string)message["code"]!, (string?)message["host"] ?? ""));
                break;
            case null when message["id"] is JsonValue id && id.TryGetValue(out int key) && _pending.TryGetValue(key, out var request):
                if (message["error"] is JsonObject error)
                {
                    request.Completion.TrySetException(new MessagesException(
                        (string?)error["code"] ?? "internal", (string?)error["message"] ?? "", (string?)error["recipient"],
                        ReadConfirmation(error["confirmation"])));
                }
                else
                {
                    request.Completion.TrySetResult(message["result"]);
                }
                break;
        }
    }

    private static ContactConfirmation? ReadConfirmation(JsonNode? node) =>
        node is JsonObject data &&
        data["recipient"] is JsonValue recipient && recipient.TryGetValue(out string? name) && !string.IsNullOrWhiteSpace(name) &&
        data["threadPath"] is JsonValue thread && thread.TryGetValue(out string? path) && !string.IsNullOrWhiteSpace(path)
            ? new(name, path) : null;

    private void SetState(string state)
    {
        State = state;
        Raise(() => StateChanged?.Invoke(state));
    }

    /// <summary>A faulty event handler must not stop message delivery.</summary>
    private static void Raise(Action action)
    {
        try { action(); } catch (Exception e) { Trace.TraceError($"A MessagesHelper event handler failed: {e.GetType().Name}"); }
    }

    public async ValueTask DisposeAsync()
    {
        try
        {
            _process.StandardInput.Close();
            using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(10));
            await _process.WaitForExitAsync(timeout.Token);
        }
        catch (OperationCanceledException) { _process.Kill(entireProcessTree: true); }
        catch (Exception e) when (e is InvalidOperationException or IOException) { } // Never started, or already gone.
        await _reader;
        _process.Dispose();
        _writeLock.Dispose();
    }
}

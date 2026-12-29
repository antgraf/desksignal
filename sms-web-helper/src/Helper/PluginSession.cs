using System.Text.Json.Nodes;

namespace DeskSignal.Messages.Helper;

// All state after negotiation belongs to the window thread.
internal sealed class PluginSession
{
    private bool _receive;
    private bool _reply;
    private string? _session;
    private string? _account;
    private string? _path;
    private string? _context;
    private readonly Dictionary<int, string> _pending = [];
    public string? Epoch { get; private set; }

    public static PluginSession? Accept(JsonObject p)
    {
        static bool Supported(JsonNode? v) => (int?)v?["major"] == 1 && (int?)v?["minor"] == 0;
        if ((string?)p["pluginId"] != "google.messages" || (string?)p["release"] != "0.1.0"
            || !Supported(p["wire"]) || p["capabilities"] is not JsonObject caps
            || !caps.ContainsKey("connection.ui") || !caps.ContainsKey("threads.read")
            || caps.Any(pair => pair.Key is not ("connection.ui" or "threads.read" or "threads.reply" or "inbox.receive")
                || !Supported(pair.Value))) return null;
        return new PluginSession { _receive = caps.ContainsKey("inbox.receive"), _reply = caps.ContainsKey("threads.reply") };
    }

    public void Reset()
    {
        _session = _account = _path = Epoch = _context = null;
    }

    public string BeginDocument() => Epoch = Guid.NewGuid().ToString("N");

    // /web is a complete slot, even though it prefixes every numbered slot.
    private static bool SameSlot(string url, string? expected)
    {
        var parts = new Uri(url).AbsolutePath.Split('/');
        if (parts.Length < 3 || parts[1] != "web" || string.IsNullOrEmpty(parts[2])) return false;
        if (parts[2] != "u") return expected == "/web";
        return parts.Length >= 5 && parts[3].Length > 0 && parts[3].All(char.IsAsciiDigit)
            && expected == "/web/u/" + parts[3];
    }

    public bool Observe(JsonObject message, string url, Action interrupt)
    {
        if (Epoch is null || (string?)message["epoch"] != Epoch || !NavigationPolicy.IsMessages(url)) return false;
        var path = (string?)message["accountPath"];
        var context = (string?)message["context"];
        if (path is null || context is null || !SameSlot(url, path)) return false;
        if ((string?)message["event"] == "state")
        {
            if (_path != path || _context != context || (string?)message["state"] != "ready")
            {
                interrupt();
                _session = _account = null;
                _path = path;
                _context = context;
            }
            if ((string?)message["state"] == "ready" && _session is null)
            {
                _session = Guid.NewGuid().ToString("N");
                _account = Guid.NewGuid().ToString("N");
            }
            return true;
        }
        return _session is not null && _path == path && _context == context;
    }

    public bool Prepare(JsonNode? id, string method, JsonObject p, string? url)
    {
        if (method is "status" or "show" or "hide") return true;
        if (_session is null || url is null || !NavigationPolicy.IsMessages(url)
            || !SameSlot(url, _path)
            || (string?)p["session"] != _session || (string?)p["accountId"] != _account) return false;
        if (method == "sign_out") return true;
        if (!RequestBroker.Handles(method) || _pending.Count >= 32) return false;
        var thread = (string?)p["conversationId"];
        if (method != "conversations.list" && (string.IsNullOrWhiteSpace(thread) || thread.Length > 256)) return false;
        if (method == "send")
        {
            if (!_reply || (string?)p["text"] is not { Length: > 0 and <= 10000 }) return false;
        }
        else if ((int?)p["limit"] is not (>= 1 and <= 100)) return false;
        _pending.Add((int)id!, _session);
        foreach (var k in p.Select(pair => pair.Key).ToArray())
            if (k != "conversationId" && k != (method == "send" ? "text" : "limit")) p.Remove(k);
        p["accountPath"] = _path;
        p["context"] = _context;
        p["epoch"] = Epoch;
        return true;
    }

    public JsonObject? Encode(JsonObject frame)
    {
        var payload = frame["result"] as JsonObject ?? frame;
        if (frame["id"] is { } id && _pending.Remove((int)id, out var session))
        {
            if (session != _session) return Replies.Error(id, "internal", "Session changed.");
            if (frame.ContainsKey("error")) return frame;
            if (payload["conversations"] is JsonArray conversations)
                Clean(conversations, "conversationId");
            if (payload["messages"] is JsonArray messages) Clean(messages, "messageId");
            RemoveNulls(payload);
        }
        else if ((string?)frame["event"] == "message")
        {
            if (!_receive || _session is null) return null;
            if (new[] { "from", "text", "conversationId", "eventId" }.Any(k => string.IsNullOrWhiteSpace((string?)frame[k])))
                return new JsonObject { ["event"] = "warning", ["code"] = "unidentified" };
            frame.Remove("accountPath");
            frame.Remove("epoch");
            frame.Remove("context");
        }
        else if ((string?)payload["state"] != "ready") return frame;
        if (_session is null) return null;
        payload["session"] = _session;
        payload["accountId"] = _account;
        return frame;
    }

    private static void Clean(JsonArray list, string key)
    {
        var ids = new HashSet<string>();
        for (var i = list.Count - 1; i >= 0; i--)
        {
            var row = list[i]!.AsObject();
            if ((string?)row[key] is not { Length: > 0 } id || !ids.Add(id)
                || (key == "conversationId" && string.IsNullOrWhiteSpace((string?)row["name"])))
                list.RemoveAt(i);
            else
            {
                row.Remove("accountPath");
                RemoveNulls(row);
            }
        }
    }

    private static void RemoveNulls(JsonObject row)
    {
        foreach (var key in new[] { "kind", "status", "messageId" })
            if (row[key] is null) row.Remove(key);
    }
}

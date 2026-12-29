using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace DeskSignal.Messages.Helper;

/// <summary>One JSON object per line, UTF-8 without a byte order mark.</summary>
internal sealed class StdioChannel(Stream input, Stream output)
{
    public PluginSession? Plugin { get; private set; }
    private int _lastId;

    private JsonObject? ReadFrame()
    {
        using var bytes = new MemoryStream();
        while (bytes.Length <= 1048577)
        {
            int b = input.ReadByte();
            if (b < 0) return null;
            if (b == 10)
            {
                var data = bytes.GetBuffer().AsSpan(0, (int)bytes.Length);
                if (data.EndsWith("\r"u8)) data = data[..^1];
                if (data.Length > 1048576) throw new JsonException();
                var options = new JsonDocumentOptions { MaxDepth = 32, AllowDuplicateProperties = false };
                using var doc = JsonDocument.Parse(data.ToArray(), options);
                var obj = JsonNode.Parse(data)!.AsObject();
                if (obj.ContainsKey("result") || obj.ContainsKey("event") || obj.ContainsKey("error")
                    || obj["params"] is not JsonObject || obj["method"] is null
                    || (int)obj["id"]! <= _lastId) throw new JsonException();
                _lastId = (int)obj["id"]!;
                return obj;
            }
            bytes.WriteByte((byte)b);
        }
        throw new JsonException();
    }

    public bool Negotiate()
    {
        try
        {
            var first = ReadFrame();
            if (first is null || _lastId != 1 || (string?)first["method"] != "hello") return false;
            Plugin = PluginSession.Accept(first["params"]!.AsObject());
            if (Plugin is null) Write(Replies.Error(1, "incompatible", "Unsupported selection."));
            else Write(Replies.Result(1, first["params"]!.DeepClone().AsObject()));
            return Plugin is not null;
        }
        catch (Exception) { return false; }
    }

    private readonly Lock _writeLock = new();

    public void Write(JsonObject message)
    {
        var line = Encoding.UTF8.GetBytes(message.ToJsonString() + "\n");
        try
        {
            lock (_writeLock) { output.Write(line); output.Flush(); }
        }
        catch (IOException) { } // The host is gone; the read loop sees the end of input and closes the helper.
    }

    /// <summary>Calls <paramref name="onRequest"/> for each valid request until the input ends.</summary>
    public void ReadLoop(Action<JsonNode?, string, JsonObject> onRequest)
    {
        if (Plugin is not null)
        {
            try
            {
                while (ReadFrame() is { } r)
                    onRequest(r["id"], (string)r["method"]!, r["params"]!.AsObject());
            }
            catch (Exception) { /* Malformed or closed pipe ends this generation. */ }
            return;
        }
        using var reader = new StreamReader(input, new UTF8Encoding(false));
        while (ReadLine(reader) is { } line)
        {
            if (string.IsNullOrWhiteSpace(line)) continue;
            JsonNode? id = null;
            try
            {
                if (JsonNode.Parse(line) is not JsonObject request) throw new JsonException();
                id = request["id"];
                if (id is null || request["method"] is not JsonValue value || !value.TryGetValue(out string? method)) throw new JsonException();
                var parameters = request["params"] switch { null => [], JsonObject o => o, _ => throw new JsonException() };
                onRequest(id, method, parameters);
            }
            catch (Exception e) when (e is JsonException or ArgumentException)
            {
                Write(Replies.Error(id, "invalid", "Expected one JSON object per line with id, method and optional params."));
            }
        }
    }

    private static string? ReadLine(StreamReader reader)
    {
        try { return reader.ReadLine(); } catch (IOException) { return null; }
    }
}

using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace DeskSignal.Messages.Helper;

/// <summary>One JSON object per line, UTF-8 without a byte order mark.</summary>
internal sealed class StdioChannel(Stream input, Stream output)
{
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

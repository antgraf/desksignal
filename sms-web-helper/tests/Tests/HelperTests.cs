using System.Text;
using System.Text.Json.Nodes;
using DeskSignal.Messages.Helper;
using Xunit;

public class HelperTests
{
    private sealed class ManualTime : TimeProvider
    {
        public TimeSpan Now;
        public override long TimestampFrequency => TimeSpan.TicksPerSecond;
        public override long GetTimestamp() => Now.Ticks;
    }

    private readonly List<JsonObject> _replies = [];
    private readonly List<JsonObject> _toPage = [];
    private readonly ManualTime _time = new();
    private readonly RequestBroker _broker;

    public HelperTests() => _broker = new RequestBroker(_replies.Add, _toPage.Add, _time);

    private void Submit(string id, string method) => _broker.Submit(JsonValue.Create(id), method, new JsonObject { ["conversationId"] = "42" });

    [Fact]
    public void Requests_reach_the_page_one_at_a_time_and_keep_the_callers_id()
    {
        Submit("a", "send");
        Submit("b", "messages.list");
        Assert.Single(_toPage);
        _broker.OnPageReply(new JsonObject { ["id"] = 1, ["result"] = new JsonObject { ["status"] = "sent" } });
        Assert.Equal("a", (string?)_replies[0]["id"]);
        Assert.Equal("messages.list", (string?)_toPage[1]["method"]);
    }

    [Fact]
    public void A_reload_makes_a_started_send_unknown_and_a_waiting_send_a_clean_failure()
    {
        Submit("started", "send");
        Submit("waiting", "send");
        _broker.Interrupt();
        Assert.Equal("unknown", (string?)_replies[0]["result"]!["status"]);
        Assert.Equal("interrupted", (string?)_replies[1]["error"]!["code"]);
        Assert.Single(_toPage);
    }

    [Fact]
    public void A_timed_out_send_is_unknown_and_its_late_reply_is_ignored()
    {
        Submit("a", "send");
        _time.Now = RequestBroker.Timeout;
        _broker.CheckTimeout();
        _broker.OnPageReply(new JsonObject { ["id"] = 1, ["result"] = new JsonObject { ["status"] = "sent" } });
        Assert.Equal("unknown", (string?)Assert.Single(_replies)["result"]!["status"]);
    }

    [Fact]
    public void Requests_the_browser_does_not_accept_get_one_reply_each()
    {
        var broker = new RequestBroker(_replies.Add, _ => throw new InvalidOperationException(), _time);
        broker.Submit(1, "send", []);
        broker.Submit(2, "messages.list", []);
        broker.Interrupt();
        Assert.Equal(["unknown", "interrupted"], _replies.Select(r => (string?)(r["result"]?["status"] ?? r["error"]?["code"])));
    }

    [Theory]
    [InlineData("https://messages.google.com/web/conversations", true)]
    [InlineData("https://accounts.google.com/signin", true)]
    [InlineData("https://accounts.google.co.uk/accounts/SetSID", true)]
    [InlineData("https://accounts.google.de/accounts/SetSID", true)]
    [InlineData("https://accounts.youtube.com/accounts/SetSID", true)]
    [InlineData("http://messages.google.com/", false)]
    [InlineData("https://messages.google.com:8443/", false)]
    [InlineData("https://google.com.evil.example/", false)]
    [InlineData("https://evilgoogle.com/", false)]
    [InlineData("https://accounts.google.com@evil.example/", false)]
    [InlineData("https://accounts.google.evil/", false)]
    [InlineData("javascript:alert(1)", false)]
    public void Only_google_pages_open(string url, bool allowed) => Assert.Equal(allowed, NavigationPolicy.IsAllowed(url));

    [Fact]
    public void Bad_lines_get_an_error_and_do_not_stop_the_loop()
    {
        var input = new MemoryStream(Encoding.UTF8.GetBytes("nonsense\n[1]\n{\"id\":5}\n{\"id\":6,\"method\":\"send\",\"params\":3}\n\n{\"id\":7,\"method\":\"status\"}\n"));
        var output = new MemoryStream();
        List<string> handled = [];
        new StdioChannel(input, output).ReadLoop((id, method, _) => handled.Add($"{id} {method}"));
        Assert.Equal(["7 status"], handled);
        var lines = Encoding.UTF8.GetString(output.ToArray()).Split('\n', StringSplitOptions.RemoveEmptyEntries);
        Assert.Equal(4, lines.Length);
        Assert.All(lines, l => Assert.Equal("invalid", (string?)JsonNode.Parse(l)!["error"]!["code"]));
    }
}

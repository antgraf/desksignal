using System.Text;
using System.Text.Json.Nodes;
using DeskSignal.Messages.Helper;
using Xunit;

public class PluginTests
{
    private static JsonObject Hello()
    {
        var frame = JsonNode.Parse(File.ReadLines(Path.Combine(AppContext.BaseDirectory, "session.jsonl")).First())!.AsObject();
        var manifest = JsonNode.Parse(File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "plugin.json")))!;
        frame["params"]!["release"] = manifest["release"]!.DeepClone();
        return frame;
    }

    [Fact]
    public void NegotiatesBeforeBrowserAndRejectsDuplicateKeys()
    {
        var hello = Hello().ToJsonString();
        using var output = new MemoryStream();
        bool Accept(string line) => new StdioChannel(new MemoryStream(Encoding.UTF8.GetBytes(line + "\n")), output).Negotiate();
        Assert.True(Accept(hello));
        Assert.False(Accept(hello.Replace("\"id\":1", "\"id\":1,\"id\":1")));
        Assert.False(Accept(hello.Replace("google.messages", "other.plugin")));
        Assert.False(Accept(hello.Replace("threads.read", "future.feature")));
    }

    [Fact]
    public void DefaultSlotCannotControlNumberedAccount()
    {
        var plugin = PluginSession.Accept(Hello()["params"]!.AsObject())!;
        const string other = "https://messages.google.com/web/u/1/conversations";
        var page = new JsonObject { ["event"]="state", ["state"]="ready", ["accountPath"]="/web",
            ["epoch"]=plugin.BeginDocument(), ["context"]="one" };
        Assert.True(plugin.Observe(page,NavigationPolicy.StartUrl,()=>{}));
        var status = plugin.Encode(new JsonObject { ["state"]="ready" })!;
        Assert.False(plugin.Prepare(2,"sign_out",status,other));
        Assert.False(plugin.Observe(page,other,()=>{}));
    }

    [Fact]
    public void ReusedSlotCannotAuthorizeOldSession()
    {
        var plugin = PluginSession.Accept(Hello()["params"]!.AsObject())!;
        const string url = "https://messages.google.com/web/u/0/conversations";
        var page = new JsonObject { ["event"]="state", ["state"]="ready", ["accountPath"]="/web/u/0",
            ["epoch"]=plugin.BeginDocument(), ["context"]="one" };
        Assert.True(plugin.Observe(page,url,()=>{}));
        var status = plugin.Encode(new JsonObject { ["state"]="ready" })!;
        Assert.True(plugin.Prepare(2,"sign_out",status,url));
        page["context"]="two";
        Assert.True(plugin.Observe(page,url,()=>{}));
        Assert.False(plugin.Prepare(3,"sign_out",status,url));
        Assert.False(plugin.Prepare(4,"send",status,url));
        plugin.Reset();
        Assert.False(plugin.Observe(page,url,()=>{}));
    }
}

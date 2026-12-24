using DeskSignal.Messages;
using Xunit;

public class ClientTests
{
    private static MessagesHelper Create() =>
        new(Path.Combine(AppContext.BaseDirectory, OperatingSystem.IsWindows() ? "FakeHelper.exe" : "FakeHelper"));

    [Fact]
    public async Task Reads_sends_and_receives()
    {
        await using var helper = Create();
        var ready = new TaskCompletionSource();
        var incoming = new TaskCompletionSource<IncomingMessage>();
        helper.StateChanged += s => { if (s == "ready") ready.TrySetResult(); throw new InvalidOperationException("faulty handler"); };
        helper.MessageReceived += m => incoming.TrySetResult(m);
        helper.Start();
        await ready.Task.WaitAsync(TimeSpan.FromSeconds(10));

        var conversation = Assert.Single(await helper.ListConversationsAsync());
        Assert.Equal("Zoë", conversation.Name);
        Assert.Equal("/web/u/0", conversation.AccountPath);
        Assert.Equal("a\nb", Assert.Single(await helper.ListMessagesAsync("42", accountPath: conversation.AccountPath)).Text);
        Assert.Equal("sent", (await helper.SendAsync("42", "línea 1\nlínea 2 👍", accountPath: conversation.AccountPath)).Status);
        Assert.Equal("línea 1\nlínea 2 👍", (await incoming.Task.WaitAsync(TimeSpan.FromSeconds(10))).Text);
    }

    [Fact]
    public async Task A_refused_send_round_trips_the_confirmed_name_and_thread()
    {
        await using var helper = Create();
        helper.Start();
        var error = await Assert.ThrowsAsync<MessagesException>(() => helper.SendToNumberAsync("+12125550100", "refuse"));
        Assert.Equal(("recipient_unverified", "Mom"), (error.Code, error.Recipient));
        Assert.Equal(new ContactConfirmation("Mom", "/web/u/0/conversations/42"), error.Confirmation);
        Assert.Equal("sent", (await helper.SendToNumberAsync("+12125550100", "refuse", error.Confirmation)).Status);
    }

    [Fact]
    public async Task A_send_interrupted_by_a_crash_is_unknown_and_later_calls_fail()
    {
        await using var helper = Create();
        var stopped = new TaskCompletionSource();
        helper.Stopped += _ => stopped.TrySetResult();
        helper.Start();
        Assert.Equal("unknown", (await helper.SendAsync("42", "crash")).Status);
        await stopped.Task.WaitAsync(TimeSpan.FromSeconds(10));
        Assert.Equal("stopped", helper.State);
        Assert.Equal("helper_stopped", (await Assert.ThrowsAsync<MessagesException>(() => helper.SendAsync("42", "again"))).Code);
    }
}

using System.Text;
using DeskSignal.Messages;

Console.OutputEncoding = Encoding.UTF8;
if (OperatingSystem.IsWindows()) Console.InputEncoding = Console.IsInputRedirected ? new UTF8Encoding(false) : Encoding.Unicode;

var helperPath = args.FirstOrDefault() ?? Path.Combine(AppContext.BaseDirectory, "desksignal-messages.exe");
if (!File.Exists(helperPath))
{
    Console.WriteLine($"Not found: {helperPath}\nUnzip both programs into the same folder, or pass the helper's path.");
    return 1;
}

// States and counts only, never names or message text, so the log is safe to share.
var logPath = Path.Combine(AppContext.BaseDirectory, "desksignal-soak.log");
var logLock = new Lock();
void Log(string entry)
{
    lock (logLock) File.AppendAllText(logPath, $"{DateTimeOffset.Now:yyyy-MM-dd HH:mm:ss zzz} {entry}{Environment.NewLine}");
}

var received = 0;
var stopping = false;
IReadOnlyList<Conversation> conversations = [];
var session = 0;
var listedSession = -1;
await using var helper = new MessagesHelper(helperPath);

helper.StateChanged += state =>
{
    if (state != "ready") Interlocked.Increment(ref session);
    Log($"state {state}");
    Console.WriteLine($"[{DateTime.Now:HH:mm:ss}] State: {state}");
    if (state == "signed_out") Console.WriteLine("           Type 'show' to open the window and sign in.");
};
helper.MessageReceived += message =>
{
    Log($"message {++received} via {message.Source}");
    Console.WriteLine($"[{DateTime.Now:HH:mm:ss}] {message.From}: {message.Text}   ({message.Source})");
};
helper.Warning += (code, detail) => { Log($"warning {code} {detail}"); Console.WriteLine($"Warning: {code} {detail}"); };
helper.Stopped += reason =>
{
    Log($"stopped {reason}");
    if (!stopping) Console.WriteLine($"The helper stopped. {reason} Type 'quit' and start again.");
};

Log("start");
helper.Start();
Console.WriteLine($"Commands: show, hide, list, read <n>, send <n> <text>, sendto <number> <text>, status, signout, quit\nLog: {logPath}\n");

while (Console.ReadLine() is { } line)
{
    var parts = line.Split(' ', 3, StringSplitOptions.TrimEntries);
    if (parts[0] == "quit") break;
    try { await RunAsync(parts); }
    catch (MessagesException e) { Log($"error {parts[0]} {e.Code}"); Console.WriteLine($"{e.Code}: {e.Message}"); }
}
stopping = true;
return 0;

async Task RunAsync(string[] parts)
{
    switch (parts)
    {
        case [""]: break;
        case ["show"]: await helper.ShowAsync(); break;
        case ["hide"]: await helper.HideAsync(); break;
        case ["status"]: Console.WriteLine($"{helper.State}, {received} received since start"); break;
        case ["signout"]:
            conversations = [];
            await helper.SignOutAsync();
            break;
        case ["list"]:
            conversations = [];
            listedSession = Volatile.Read(ref session);
            conversations = await helper.ListConversationsAsync();
            if (listedSession != Volatile.Read(ref session)) break;
            for (var i = 0; i < conversations.Count; i++)
                Console.WriteLine($"{i + 1,3} {(conversations[i].Unread ? "*" : " ")} {conversations[i].Name}: {conversations[i].Snippet}");
            break;
        case ["read", var n] when Pick(n) is { } conversation:
            foreach (var m in await helper.ListMessagesAsync(conversation.ConversationId, accountPath: conversation.AccountPath))
                Console.WriteLine($"{(m.Outgoing ? "  me" : "them")} [{m.Kind ?? "?"}{(m.Status is null ? "" : ", " + m.Status)}] {m.Text}");
            break;
        case ["send", var n, var text] when Pick(n) is { } conversation:
            Report(await helper.SendAsync(conversation.ConversationId, text, accountPath: conversation.AccountPath));
            break;
        case ["sendto", var number, var text]:
            var searchSession = Volatile.Read(ref session);
            try { Report(await helper.SendToNumberAsync(number, text)); }
            catch (MessagesException e) when (e.Code == "recipient_unverified" && e.Confirmation is { } confirmation)
            {
                Console.Write($"Google Messages opened \"{confirmation.Recipient}\" for {number}. Send to it? (y/n) ");
                if (Console.ReadLine()?.Trim() != "y") break;
                if (searchSession != Volatile.Read(ref session)) Console.WriteLine("Session changed. Check the recipient again.");
                else Report(await helper.SendToNumberAsync(number, text, confirmation));
            }
            break;
        default: Console.WriteLine("Not understood. Run 'list' first, then use the number shown."); break;
    }
}

Conversation? Pick(string n) => listedSession == Volatile.Read(ref session) &&
    int.TryParse(n, out var i) && i > 0 && i <= conversations.Count ? conversations[i - 1] : null;

void Report(SendResult result)
{
    Log($"send {result.Status} {result.Kind}");
    Console.WriteLine(result.Status == "unknown"
        ? "Not confirmed. It may have been sent, so check your phone before sending again."
        : $"{result.Status} ({result.Kind ?? "type not shown"})");
}

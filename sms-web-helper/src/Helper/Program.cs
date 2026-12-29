using System.Text.Json.Nodes;

namespace DeskSignal.Messages.Helper;

internal static class Program
{
    [STAThread]
    private static int Main(string[] args)
    {
        var plugin = args is ["--desksignal-plugin"];
        var channel = plugin || args.Contains("--stdio") ? new StdioChannel(Console.OpenStandardInput(), Console.OpenStandardOutput()) : null;
        if (plugin && !channel!.Negotiate()) return 4;
        ApplicationConfiguration.Initialize();

        // Two helpers would take the Google Messages session from each other.
        using var single = new Mutex(true, @"Local\DeskSignal.Messages.Helper", out var isFirst);
        if (!isFirst)
        {
            const string message = "DeskSignal Messages is already running. Close it first.";
            channel?.Write(new JsonObject { ["event"] = "fatal", ["code"] = "already_running", ["message"] = message });
            if (channel is null) MessageBox.Show(message, "DeskSignal Messages");
            return 2;
        }

        var profile = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "DeskSignal", "MessagesProfile");
        using var window = new HelperWindow(channel, profile, args.Contains("--devtools"));
        if (channel is not null)
        {
            window.Load += (_, _) => new Thread(() =>
            {
                channel.ReadLoop((id, method, parameters) => Post(window, () => window.HandleRequest(id, method, parameters)));
                Post(window, window.Exit);
            }) { IsBackground = true }.Start();
        }
        Application.Run(window);
        return window.ExitCode;
    }

    private static void Post(Control control, Action action)
    {
        try { control.BeginInvoke(action); }
        catch (InvalidOperationException) { } // The window has already closed.
    }
}

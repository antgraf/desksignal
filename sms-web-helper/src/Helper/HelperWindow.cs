using System.Diagnostics;
using System.Text.Json.Nodes;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

namespace DeskSignal.Messages.Helper;

/// <summary>
/// Hosts the official Google Messages web client. With a host app attached the window waits off-screen
/// instead of being hidden or minimized, because the browser slows down pages it considers invisible.
/// </summary>
internal sealed class HelperWindow : Form
{
    private const string BrowserArguments =
        "--disable-features=CalculateNativeWinOcclusion --disable-backgrounding-occluded-windows " +
        "--disable-renderer-backgrounding --disable-background-timer-throttling";
    private static readonly TimeSpan MinReloadInterval = TimeSpan.FromMinutes(10);
    private static readonly TimeSpan NetworkRetryInterval = TimeSpan.FromSeconds(30);

    private PluginSession? Plugin => _channel?.Plugin;
    private bool _clearing;
    private bool _resumeAfterStatus;
    private readonly StdioChannel? _channel;
    private readonly string _profileFolder;
    private readonly bool _devTools;
    private readonly RequestBroker _broker;
    private readonly WebView2 _view = new() { Dock = DockStyle.Fill };
    private readonly System.Windows.Forms.Timer _timer = new() { Interval = 1000 };
    private readonly NotifyIcon? _tray;

    private string _state = "loading";
    private bool _parked;
    private bool _exiting;
    private long? _lastRecovery;
    private long? _networkFailedAt;

    public int ExitCode { get; private set; }

    public HelperWindow(StdioChannel? channel, string profileFolder, bool devTools)
    {
        _channel = channel;
        _profileFolder = profileFolder;
        _devTools = devTools;
        _broker = new RequestBroker(Emit, message => _view.CoreWebView2.PostWebMessageAsJson(message.ToJsonString()), TimeProvider.System);

        Icon = SystemIcons.Application;
        ClientSize = new Size(1100, 800);
        StartPosition = FormStartPosition.Manual;
        Controls.Add(_view);
        UpdateTitle();

        if (channel is null)
        {
            Location = OnScreen();
        }
        else
        {
            // Fixed for the window's lifetime: changing ShowInTaskbar would recreate the browser's parent window.
            ShowInTaskbar = false;
            FormBorderStyle = FormBorderStyle.SizableToolWindow;
            _parked = true;
            Location = OffScreen();
            _tray = new NotifyIcon { Icon = Icon, Text = "DeskSignal Messages", Visible = true, ContextMenuStrip = new ContextMenuStrip() };
            _tray.ContextMenuStrip.Items.Add("Open Google Messages", null, (_, _) => Present());
            _tray.DoubleClick += (_, _) => Present();
        }
    }

    protected override bool ShowWithoutActivation => _parked;

    protected override async void OnLoad(EventArgs e)
    {
        base.OnLoad(e);
        try
        {
            await StartBrowserAsync();
        }
        catch (WebView2RuntimeNotFoundException)
        {
            Fatal("webview2_missing", "The Microsoft Edge WebView2 Runtime is not installed.");
        }
        catch (Exception exception)
        {
            Fatal("browser_failed", $"The browser could not start ({exception.GetType().Name}, 0x{exception.HResult:X8}).");
        }
    }

    private async Task StartBrowserAsync()
    {
        var options = new CoreWebView2EnvironmentOptions(BrowserArguments, "en-US");
        var environment = await CoreWebView2Environment.CreateAsync(null, _profileFolder, options);
        await _view.EnsureCoreWebView2Async(environment);
        var core = _view.CoreWebView2;

        core.Settings.AreDevToolsEnabled = _devTools;
        core.Settings.IsPasswordAutosaveEnabled = false;
        core.Settings.IsGeneralAutofillEnabled = false;
        core.Settings.AreHostObjectsAllowed = false;

        core.NavigationStarting += OnNavigationStarting;
        core.SourceChanged += (_, _) => ReportRejectedSignIn();
        core.ContentLoading += (_, _) => OnNewDocument();
        core.NavigationCompleted += OnNavigationCompleted;
        core.NewWindowRequested += OnNewWindowRequested;
        core.WebMessageReceived += OnWebMessage;
        core.PermissionRequested += (_, args) => args.State = CoreWebView2PermissionState.Deny;
        core.ProcessFailed += OnProcessFailed;

        using var script = new StreamReader(typeof(HelperWindow).Assembly.GetManifestResourceStream("bridge.js")!);
        await core.AddScriptToExecuteOnDocumentCreatedAsync(await script.ReadToEndAsync());

        _timer.Tick += (_, _) => OnTick();
        _timer.Start();
        core.Navigate(NavigationPolicy.StartUrl);
    }

    // ---- Browser events ----

    private void OnNavigationStarting(object? sender, CoreWebView2NavigationStartingEventArgs e)
    {
        if (NavigationPolicy.IsAllowed(e.Uri)) return;
        e.Cancel = true;
        ReportBlocked(e.Uri);
    }

    private void OnNewWindowRequested(object? sender, CoreWebView2NewWindowRequestedEventArgs e)
    {
        if (NavigationPolicy.IsAllowed(e.Uri)) return;
        e.Handled = true;
        if (e.IsUserInitiated && Uri.TryCreate(e.Uri, UriKind.Absolute, out var uri) && uri.Scheme is "https" or "http")
        {
            Process.Start(new ProcessStartInfo(uri.AbsoluteUri) { UseShellExecute = true })?.Dispose();
        }
        else
        {
            ReportBlocked(e.Uri);
        }
    }

    private void ReportBlocked(string url)
    {
        var host = Uri.TryCreate(url, UriKind.Absolute, out var uri) ? uri.Host : "";
        Emit(new JsonObject { ["event"] = "warning", ["code"] = "navigation_blocked", ["host"] = host });
        Text = $"DeskSignal Messages - blocked a page outside Google: {host}";
    }

    private void ReportRejectedSignIn()
    {
        var url = _view.CoreWebView2.Source;
        if (!NavigationPolicy.IsSignIn(url) || !new Uri(url).AbsolutePath.Contains("/rejected", StringComparison.Ordinal)) return;
        Emit(new JsonObject { ["event"] = "warning", ["code"] = "sign_in_rejected", ["host"] = NavigationPolicy.Host(url) });
        Text = "DeskSignal Messages - Google rejected this sign-in";
    }

    private void OnNewDocument()
    {
        Plugin?.Reset();
        _broker.Interrupt();
        SetState(NavigationPolicy.IsSignIn(_view.CoreWebView2.Source) ? "signed_out" : "loading");
    }

    private void OnNavigationCompleted(object? sender, CoreWebView2NavigationCompletedEventArgs e)
    {
        if (e.IsSuccess)
        {
            _networkFailedAt = null;
            if (Plugin is { } plugin && NavigationPolicy.IsMessages(_view.CoreWebView2.Source))
                _view.CoreWebView2.PostWebMessageAsJson(new JsonObject { ["activate"] = plugin.BeginDocument() }.ToJsonString());
            return;
        }
        // Cancelled navigations are ours or were replaced by a newer one. An error during sign-in stays on screen.
        if (e.WebErrorStatus == CoreWebView2WebErrorStatus.OperationCanceled || NavigationPolicy.IsSignIn(_view.CoreWebView2.Source)) return;
        _networkFailedAt = Stopwatch.GetTimestamp();
        SetState("network_error");
    }

    private async void OnWebMessage(object? sender, CoreWebView2WebMessageReceivedEventArgs e)
    {
        if (!NavigationPolicy.IsMessages(e.Source) || JsonNode.Parse(e.WebMessageAsJson) is not JsonObject message) return;
        if (_clearing || _resumeAfterStatus || (Plugin is { } plugin && !plugin.Observe(message, _view.CoreWebView2.Source, _broker.Interrupt))) return;
        if (message.ContainsKey("id")) { _broker.OnPageReply(message); return; }
        switch ((string?)message["event"])
        {
            case "state": OnPageState((string)message["state"]!); break;
            case "message": Emit(message); break;
            case "pointer": await DeliverInputAsync(message); break;
        }
    }

    // Script-made clicks are ignored by Google Messages. These go through the browser's input pipeline.
    private async Task DeliverInputAsync(JsonObject message)
    {
        var core = _view.CoreWebView2;
        var seq = message["seq"]?.DeepClone();
        var ok = false;
        try
        {
            switch ((string?)message["action"])
            {
                case "click" when TryPoint(message, out var x, out var y):
                    await MouseAsync(core, "mouseMoved", x, y, 0);
                    await MouseAsync(core, "mousePressed", x, y, 1);
                    await MouseAsync(core, "mouseReleased", x, y, 1);
                    ok = true;
                    break;
                case "insert" when message["text"] is JsonValue text && text.TryGetValue(out string? value) && value.Length <= 10_000:
                    await core.CallDevToolsProtocolMethodAsync("Input.insertText", new JsonObject { ["text"] = value }.ToJsonString());
                    ok = true;
                    break;
                case "enter":
                    await KeyAsync(core, "keyDown", "\r");
                    await KeyAsync(core, "keyUp", null);
                    ok = true;
                    break;
            }
        }
        catch (Exception) { ok = false; }
        core.PostWebMessageAsJson(new JsonObject { ["input"] = seq, ["ok"] = ok }.ToJsonString());
    }

    private static bool TryPoint(JsonObject message, out double x, out double y)
    {
        x = y = 0;
        return message["x"] is JsonValue xv && xv.TryGetValue(out x) && double.IsFinite(x)
            && message["y"] is JsonValue yv && yv.TryGetValue(out y) && double.IsFinite(y);
    }

    private static Task<string> MouseAsync(CoreWebView2 core, string type, double x, double y, int clickCount) =>
        core.CallDevToolsProtocolMethodAsync("Input.dispatchMouseEvent", new JsonObject
        {
            ["type"] = type, ["x"] = x, ["y"] = y, ["button"] = "left", ["clickCount"] = clickCount,
        }.ToJsonString());

    private static Task<string> KeyAsync(CoreWebView2 core, string type, string? text)
    {
        var key = new JsonObject
        {
            ["type"] = type, ["key"] = "Enter", ["code"] = "Enter",
            ["windowsVirtualKeyCode"] = 13, ["nativeVirtualKeyCode"] = 13,
        };
        if (text is not null) key["text"] = text;
        return core.CallDevToolsProtocolMethodAsync("Input.dispatchKeyEvent", key.ToJsonString());
    }

    private void OnPageState(string state)
    {
        SetState(state);
        // Reloading is how a person resumes a paused session. Doing it once per interval avoids a reload loop.
        if (state == "paused" && (_lastRecovery is not { } last || Stopwatch.GetElapsedTime(last) > MinReloadInterval))
        {
            _lastRecovery = Stopwatch.GetTimestamp();
            _view.CoreWebView2.Reload();
        }
    }

    private void OnProcessFailed(object? sender, CoreWebView2ProcessFailedEventArgs e)
    {
        switch (e.ProcessFailedKind)
        {
            case CoreWebView2ProcessFailedKind.BrowserProcessExited:
                Fatal("browser_exited", "The browser process stopped. Restart the helper.");
                break;
            case CoreWebView2ProcessFailedKind.RenderProcessExited:
            case CoreWebView2ProcessFailedKind.RenderProcessUnresponsive:
                _broker.Interrupt();
                SetState("loading");
                _view.CoreWebView2.Reload();
                break;
        }
    }

    private void OnTick()
    {
        _broker.CheckTimeout();
        if (_networkFailedAt is { } failedAt && Stopwatch.GetElapsedTime(failedAt) > NetworkRetryInterval)
        {
            _networkFailedAt = null;
            _view.CoreWebView2.Navigate(NavigationPolicy.StartUrl);
        }
    }

    // ---- Requests from the host app ----

    public async void HandleRequest(JsonNode? id, string method, JsonObject parameters)
    {
        try
        {
            if (Plugin is { } plugin && !plugin.Prepare(id, method, parameters, _view.CoreWebView2?.Source))
            {
                Emit(Replies.Error(id, "interrupted", "Unavailable operation or changed account."));
                return;
            }
            switch (method)
            {
                case "status":
                    Emit(Replies.Result(id, new JsonObject { ["state"] = _state, ["version"] = Application.ProductVersion.Split('+')[0] }));
                    if (_resumeAfterStatus)
                    {
                        _resumeAfterStatus = false;
                        _view.CoreWebView2?.Navigate(NavigationPolicy.StartUrl);
                    }
                    break;
                case "show":
                    Present();
                    Emit(Replies.Result(id, []));
                    break;
                case "hide":
                    Park();
                    Emit(Replies.Result(id, []));
                    break;
                case "sign_out" when _view.CoreWebView2 is { } core:
                    _broker.Interrupt();
                    if (Plugin is not null)
                    {
                        _clearing = true;
                        Plugin.Reset();
                        SetState("loading");
                    }
                    try { await core.Profile.ClearBrowsingDataAsync(); }
                    finally { _clearing = false; }
                    if (Plugin is not null) SetState("signed_out");
                    if (Plugin is null) core.Navigate(NavigationPolicy.StartUrl);
                    else _resumeAfterStatus = true;
                    Emit(Replies.Result(id, []));
                    break;
                case not null when RequestBroker.Handles(method) && _state == "ready":
                    _broker.Submit(id, method, parameters);
                    break;
                case not null when RequestBroker.Handles(method) || method == "sign_out":
                    Emit(Replies.Error(id, "not_ready", $"Google Messages is not ready ({_state})."));
                    break;
                default:
                    Emit(Replies.Error(id, "invalid", "Unknown method."));
                    break;
            }
        }
        catch (Exception exception)
        {
            Emit(Replies.Error(id, "internal", $"The request failed ({exception.GetType().Name})."));
        }
    }

    // ---- Window ----

    private void Present()
    {
        _parked = false;
        Location = OnScreen();
        // Windows can refuse Activate() from a background process; this still brings the window to the front.
        TopMost = true;
        TopMost = false;
        Activate();
    }

    private void Park()
    {
        if (_parked) return;
        // Hiding first hands keyboard focus back to the previous window.
        Hide();
        _parked = true;
        Location = OffScreen();
        Show();
    }

    protected override void OnFormClosing(FormClosingEventArgs e)
    {
        if (_channel is not null && !_exiting && e.CloseReason == CloseReason.UserClosing)
        {
            e.Cancel = true;
            Park();
        }
        base.OnFormClosing(e);
    }

    protected override void OnFormClosed(FormClosedEventArgs e)
    {
        _timer.Stop();
        if (_tray is not null) { _tray.Visible = false; _tray.Dispose(); }
        base.OnFormClosed(e);
    }

    public void Exit()
    {
        _exiting = true;
        Close();
    }

    private void Fatal(string code, string message)
    {
        ExitCode = 3;
        _broker.Interrupt();
        Emit(new JsonObject { ["event"] = "fatal", ["code"] = code, ["message"] = message });
        if (_channel is null) MessageBox.Show(message, "DeskSignal Messages", MessageBoxButtons.OK, MessageBoxIcon.Error);
        BeginInvoke(Exit);
    }

    private void SetState(string state)
    {
        if (state == _state && Plugin is null) return;
        _state = state;
        UpdateTitle();
        Emit(new JsonObject { ["event"] = "state", ["state"] = state });
    }

    private void UpdateTitle() => Text = $"DeskSignal Messages - {_state.Replace('_', ' ')}";

    private void Emit(JsonObject message)
    {
        if (Plugin is null) _channel?.Write(message);
        else if (Plugin.Encode(message) is { } frame) _channel!.Write(frame);
    }

    private Point OnScreen()
    {
        var area = Screen.PrimaryScreen!.WorkingArea;
        return new Point(area.Left + Math.Max(0, (area.Width - Width) / 2), area.Top + Math.Max(0, (area.Height - Height) / 2));
    }

    private static Point OffScreen()
    {
        var all = SystemInformation.VirtualScreen;
        return new Point(all.Right + 500, all.Top);
    }
}

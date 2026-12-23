using System.Text.RegularExpressions;

namespace DeskSignal.Messages.Helper;

/// <summary>Limits the signed-in browser to Google's sign-in and Messages pages.</summary>
internal static partial class NavigationPolicy
{
    public const string StartUrl = "https://messages.google.com/web/conversations";

    public static bool IsMessages(string? url) => Host(url) == "messages.google.com";

    public static bool IsSignIn(string? url) => Host(url) is { } host && host != "messages.google.com" && IsAllowedHost(host);

    public static bool IsAllowed(string? url) => url == "about:blank" || (Host(url) is { } host && IsAllowedHost(host));

    public static string? Host(string? url) =>
        Uri.TryCreate(url, UriKind.Absolute, out var uri) && uri.Scheme == Uri.UriSchemeHttps && uri.IsDefaultPort ? uri.IdnHost : null;

    private static bool IsAllowedHost(string host) =>
        host is "google.com" or "accounts.youtube.com" || host.EndsWith(".google.com", StringComparison.Ordinal) || CountryAccounts().IsMatch(host);

    [GeneratedRegex(@"^accounts\.google\.(?:(?:com|co)\.)?[a-z]{2}\z")]
    private static partial Regex CountryAccounts();
}

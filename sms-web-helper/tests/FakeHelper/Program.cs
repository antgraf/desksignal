// Speaks the helper's protocol with canned answers, so the client can be tested without Windows.
using System.Text.Json.Nodes;

Console.OutputEncoding = new System.Text.UTF8Encoding(false);
Console.WriteLine("""{"event":"state","state":"ready"}""");
while (Console.ReadLine() is { } line)
{
    var request = JsonNode.Parse(line)!;
    var id = request["id"]!.ToJsonString();
    var text = (string?)request["params"]?["text"];
    switch ((string)request["method"]!)
    {
        case "conversations.list":
            Console.WriteLine($$$"""{"id":{{{id}}},"result":{"conversations":[{"conversationId":"42","accountPath":"/web/u/0","name":"Zoë","snippet":"hi","unread":true,"muted":false,"time":"9:41 PM"}]}}""");
            break;
        case "messages.list" or "send" when (request["params"]?["conversationId"] != null && text != "crash"
            && (string?)request["params"]?["accountPath"] != "/web/u/0"):
            Console.WriteLine($$$"""{"id":{{{id}}},"error":{"code":"interrupted","message":"Wrong account."}}""");
            break;
        case "messages.list":
            Console.WriteLine($$$"""{"id":{{{id}}},"result":{"conversationId":"42","messages":[{"messageId":"m1","outgoing":false,"text":"a\nb","kind":"rcs","status":null,"time":"9:41 PM"}]}}""");
            break;
        case "send" when text == "crash":
            return 3;
        case "send" when text == "refuse" && ((string?)request["params"]?["confirmation"]?["recipient"] != "Mom" ||
            (string?)request["params"]?["confirmation"]?["threadPath"] != "/web/u/0/conversations/42"):
            Console.WriteLine($$$$"""{"id":{{{{id}}}},"error":{"code":"recipient_unverified","message":"No.","recipient":"Mom","confirmation":{"recipient":"Mom","threadPath":"/web/u/0/conversations/42"}}}""");
            break;
        case "send":
            Console.WriteLine(new JsonObject { ["event"] = "message", ["conversationId"] = "42", ["from"] = "Zoë", ["text"] = text, ["source"] = "notification", ["receivedAt"] = "2026-12-22T22:24:00Z" }.ToJsonString());
            Console.WriteLine($$$"""{"id":{{{id}}},"result":{"status":"sent","messageId":"m2","kind":"sms","conversationId":"42"}}""");
            break;
        default:
            Console.WriteLine($$$"""{"id":{{{id}}},"result":{}}""");
            break;
    }
}
return 0;

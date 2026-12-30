using System.Net.Http;
using System.Net.Http.Headers;
using System.Text.Json;

namespace WindowsDecorator.Services;

public sealed class AiBalanceService
{
    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(10) };

    public async Task<(double Balance, string Currency)?> GetDeepSeekAsync(string? apiKey)
    {
        if (string.IsNullOrWhiteSpace(apiKey)) return null;
        try
        {
            using var req = new HttpRequestMessage(HttpMethod.Get,
                "https://api.deepseek.com/user/balance");
            req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", apiKey);
            using var resp = await Http.SendAsync(req);
            if (!resp.IsSuccessStatusCode) return null;
            var json = await resp.Content.ReadAsStringAsync();
            using var doc = JsonDocument.Parse(json);
            var info = doc.RootElement.GetProperty("balance_infos")[0];
            var total = double.Parse(info.GetProperty("total_balance").GetString() ?? "0");
            var currency = info.GetProperty("currency").GetString() ?? "CNY";
            return (total, currency);
        }
        catch { return null; }
    }
}

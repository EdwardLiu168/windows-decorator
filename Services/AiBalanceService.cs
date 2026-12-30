using System.IO;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Text.Json;

namespace WindowsDecorator.Services;

/// <summary>
/// AI 余额。第一版支持 DeepSeek：在 %AppData%\WindowsDecorator\config.json
/// 填入 {"deepseek_api_key": "sk-..."} 即可显示余额。Key 只留在本机。
/// 后续扩展 Kimi、智谱、通义等国内平台。
/// </summary>
public sealed class AiBalanceService
{
    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(10) };

    public async Task<string> GetDeepSeekBalanceTextAsync()
    {
        var key = ReadConfigValue("deepseek_api_key");
        if (string.IsNullOrWhiteSpace(key))
            return "未配置";

        try
        {
            using var request = new HttpRequestMessage(HttpMethod.Get, "https://api.deepseek.com/user/balance");
            request.Headers.Authorization = new AuthenticationHeaderValue("Bearer", key);
            using var response = await Http.SendAsync(request);
            if (!response.IsSuccessStatusCode) return "查询失败";

            var json = await response.Content.ReadAsStringAsync();
            using var doc = JsonDocument.Parse(json);
            var infos = doc.RootElement.GetProperty("balance_infos");
            if (infos.GetArrayLength() == 0) return "无余额信息";
            var total = infos[0].GetProperty("total_balance").GetString();
            var currency = infos[0].GetProperty("currency").GetString();
            return $"{total} {currency}";
        }
        catch
        {
            return "查询失败";
        }
    }

    private static string? ReadConfigValue(string name)
    {
        try
        {
            var path = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
                "WindowsDecorator", "config.json");
            if (!File.Exists(path)) return null;
            using var doc = JsonDocument.Parse(File.ReadAllText(path));
            return doc.RootElement.TryGetProperty(name, out var value)
                ? value.GetString()
                : null;
        }
        catch
        {
            return null;
        }
    }
}

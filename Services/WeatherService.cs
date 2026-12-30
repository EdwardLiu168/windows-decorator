using System.Net.Http;
using System.Text.Json;

namespace WindowsDecorator.Services;

public sealed record WeatherInfo(string City, double TempC, string Description, double FeelsLikeC, string Icon);

/// <summary>天气：Open-Meteo 免费接口，无需 Key。默认武汉，后续做成可配置城市。</summary>
public sealed class WeatherService
{
    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(10) };

    // TODO: 城市做成设置项，支持定位与搜索
    private const double Lat = 30.5928;
    private const double Lon = 114.3055;
    private const string City = "武汉";

    public async Task<WeatherInfo?> GetAsync()
    {
        try
        {
            var url = $"https://api.open-meteo.com/v1/forecast?latitude={Lat}&longitude={Lon}" +
                      "&current=temperature_2m,apparent_temperature,weather_code&timezone=Asia%2FShanghai";
            var json = await Http.GetStringAsync(url);
            using var doc = JsonDocument.Parse(json);
            var current = doc.RootElement.GetProperty("current");
            var temp = current.GetProperty("temperature_2m").GetDouble();
            var feels = current.GetProperty("apparent_temperature").GetDouble();
            var code = current.GetProperty("weather_code").GetInt32();
            return new WeatherInfo(City, temp, Describe(code), feels, Icon(code));
        }
        catch
        {
            return null;
        }
    }

    private static string Icon(int code) => code switch
    {
        0 => "☀️",
        1 or 2 => "⛅",
        3 => "☁️",
        45 or 48 => "🌫️",
        51 or 53 or 55 => "🌦️",
        61 or 63 or 65 => "🌧️",
        66 or 67 => "🌧️",
        71 or 73 or 75 or 77 => "❄️",
        80 or 81 or 82 => "🌦️",
        85 or 86 => "🌨️",
        95 or 96 or 99 => "⛈️",
        _ => "🌤️",
    };

    private static string Describe(int code) => code switch
    {
        0 => "晴",
        1 or 2 => "多云",
        3 => "阴",
        45 or 48 => "雾",
        51 or 53 or 55 => "毛毛雨",
        61 or 63 or 65 => "雨",
        66 or 67 => "冻雨",
        71 or 73 or 75 or 77 => "雪",
        80 or 81 or 82 => "阵雨",
        85 or 86 => "阵雪",
        95 => "雷阵雨",
        96 or 99 => "雷阵雨伴冰雹",
        _ => "未知",
    };
}

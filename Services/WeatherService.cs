using System.Net.Http;
using System.Text.Json;

namespace WindowsDecorator.Services;

public sealed record HourForecast(string Time, string Icon, string IconColor, double TempC);
public sealed record DayForecast(string Day, string Icon, string IconColor, string Description,
    double MinC, double MaxC);

public sealed record WeatherInfo(
    string City, double TempC, string Description, double FeelsLikeC,
    string Icon, string IconColor, int Humidity, double WindKmh, string WindDirection,
    List<HourForecast> Hourly, List<DayForecast> Daily);

public sealed class WeatherService
{
    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(10) };
    private string _city = "武汉";
    private double _lat = 30.5928;
    private double _lon = 114.3055;
    private bool _located;

    private async Task LocateAsync()
    {
        if (_located) return;
        _located = true;
        try
        {
            var geo = new Windows.Devices.Geolocation.Geolocator
            {
                DesiredAccuracyInMeters = 5000,
            };
            var pos = await geo.GetGeopositionAsync(
                TimeSpan.FromHours(1), TimeSpan.FromSeconds(8));
            _lat = pos.Coordinate.Point.Position.Latitude;
            _lon = pos.Coordinate.Point.Position.Longitude;
            var rev = await Http.GetStringAsync(
                $"https://api.bigdatacloud.net/data/reverse-geocode-client?latitude={_lat}&longitude={_lon}&localityLanguage=zh");
            using var rdoc = JsonDocument.Parse(rev);
            _city = rdoc.RootElement.GetProperty("city").GetString() ?? _city;
            return;
        }
        catch { }
        try
        {
            var json = await Http.GetStringAsync(
                "http://ip-api.com/json/?lang=zh-CN&fields=status,city,lat,lon");
            using var doc = JsonDocument.Parse(json);
            var root = doc.RootElement;
            if (root.GetProperty("status").GetString() == "success")
            {
                _city = root.GetProperty("city").GetString() ?? _city;
                _lat = root.GetProperty("lat").GetDouble();
                _lon = root.GetProperty("lon").GetDouble();
            }
        }
        catch { }
    }

    public async Task<WeatherInfo?> GetAsync()
    {
        try
        {
            await LocateAsync();
            var url = "https://api.open-meteo.com/v1/forecast" +
                      $"?latitude={_lat}&longitude={_lon}" +
                      "&current=temperature_2m,relative_humidity_2m,apparent_temperature,weather_code,wind_speed_10m,wind_direction_10m" +
                      "&hourly=temperature_2m,weather_code" +
                      "&daily=weather_code,temperature_2m_max,temperature_2m_min" +
                      "&timezone=Asia%2FShanghai&forecast_days=5";
            var json = await Http.GetStringAsync(url);
            using var doc = JsonDocument.Parse(json);
            var root = doc.RootElement;
            var current = root.GetProperty("current");
            var code = current.GetProperty("weather_code").GetInt32();
            var (icon, color) = IconFor(code);

            var hourly = new List<HourForecast>();
            var hTimes = root.GetProperty("hourly").GetProperty("time");
            var hTemps = root.GetProperty("hourly").GetProperty("temperature_2m");
            var hCodes = root.GetProperty("hourly").GetProperty("weather_code");
            for (var i = 0; i < hTimes.GetArrayLength() && hourly.Count < 8; i++)
            {
                var t = DateTime.Parse(hTimes[i].GetString()!);
                if (t < DateTime.Now.AddHours(-1)) continue;
                var (hi, hc) = IconFor(hCodes[i].GetInt32());
                hourly.Add(new HourForecast($"{t.Hour}:00", hi, hc, hTemps[i].GetDouble()));
            }

            var daily = new List<DayForecast>();
            var dTimes = root.GetProperty("daily").GetProperty("time");
            var dCodes = root.GetProperty("daily").GetProperty("weather_code");
            var dMax = root.GetProperty("daily").GetProperty("temperature_2m_max");
            var dMin = root.GetProperty("daily").GetProperty("temperature_2m_min");
            string[] week = { "周日", "周一", "周二", "周三", "周四", "周五", "周六" };
            for (var i = 0; i < dTimes.GetArrayLength(); i++)
            {
                var d = DateTime.Parse(dTimes[i].GetString()!);
                var c = dCodes[i].GetInt32();
                var (di, dc) = IconFor(c);
                daily.Add(new DayForecast(
                    i == 0 ? "今天" : week[(int)d.DayOfWeek], di, dc, Describe(c),
                    dMin[i].GetDouble(), dMax[i].GetDouble()));
            }

            return new WeatherInfo(
                _city,
                current.GetProperty("temperature_2m").GetDouble(),
                Describe(code),
                current.GetProperty("apparent_temperature").GetDouble(),
                icon, color,
                current.GetProperty("relative_humidity_2m").GetInt32(),
                current.GetProperty("wind_speed_10m").GetDouble(),
                WindDir(current.GetProperty("wind_direction_10m").GetDouble()),
                hourly, daily);
        }
        catch { return null; }
    }

    public static (string Icon, string Color) IconFor(int code) => code switch
    {
        0 => ("☀", "#FFC53D"),
        1 or 2 => ("⛅", "#FFD166"),
        3 => ("☁", "#B8C5D6"),
        45 or 48 => ("≋", "#A8B8C8"),
        51 or 53 or 55 => ("☂", "#7DD3FC"),
        61 or 63 or 65 or 66 or 67 => ("☂", "#38BDF8"),
        71 or 73 or 75 or 77 or 85 or 86 => ("❄", "#E0F2FE"),
        80 or 81 or 82 => ("☂", "#38BDF8"),
        95 or 96 or 99 => ("⚡", "#FACC15"),
        _ => ("☀", "#FFC53D"),
    };

    private static string WindDir(double deg)
    {
        string[] dirs = { "北风", "东北风", "东风", "东南风", "南风", "西南风", "西风", "西北风" };
        return dirs[(int)Math.Round(deg / 45) % 8];
    }

    private static string Describe(int code) => code switch
    {
        0 => "晴",
        1 => "晴间多云",
        2 => "多云",
        3 => "阴",
        45 or 48 => "雾",
        51 or 53 or 55 => "毛毛雨",
        61 => "小雨",
        63 => "中雨",
        65 => "大雨",
        66 or 67 => "冻雨",
        71 => "小雪",
        73 => "中雪",
        75 => "大雪",
        77 => "雪粒",
        80 or 81 or 82 => "阵雨",
        85 or 86 => "阵雪",
        95 => "雷阵雨",
        96 or 99 => "雷阵雨伴冰雹",
        _ => "未知",
    };
}

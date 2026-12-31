using System.Net.Http;
using System.Text.Json;

namespace WindowsDecorator.Services;

public sealed record HourForecast(string Time, string Icon, string IconColor, double TempC,
    int PrecipProb, double PrecipMm, double WindKmh);
public sealed record DayForecast(string Day, string Icon, string IconColor, string Description,
    double MinC, double MaxC, int PrecipProb);

public sealed record WeatherInfo(
    string City, double TempC, string Description, double FeelsLikeC,
    string Icon, string IconColor, int Humidity, double WindKmh, string WindDirection,
    List<HourForecast> Hourly, List<DayForecast> Daily,
    double TodayMinC, double TodayMaxC, int? Aqi, string AqiLabel, double? Pm25,
    double PressureHpa, double VisibilityKm, double UvIndex, string UvLabel,
    string Sunrise, string Sunset, DateTime? SunriseTime, DateTime? SunsetTime,
    int PrecipProbMax, double PrecipMm, double WindGustKmh, int CloudCover, bool IsDay,
    string? Warning, string LifeAdvice);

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

    private static double Num(JsonElement e, string name, double fallback = 0) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number
            ? v.GetDouble() : fallback;

    private static double ArrNum(JsonElement arr, int i, double fallback = 0) =>
        i < arr.GetArrayLength() && arr[i].ValueKind == JsonValueKind.Number
            ? arr[i].GetDouble() : fallback;

    public async Task<WeatherInfo?> GetAsync()
    {
        try
        {
            await LocateAsync();
            // Open-Meteo forecast：当前/逐小时/逐日（含降水概率、UV、日出日落、气压、能见度、阵风）
            // 注意：Open-Meteo 不提供官方气象预警（alerts），Warning 是本地按恶劣天气码/
            // 阵风/AQI/降水概率派生的「天气提醒」，不是气象台预警。
            var url = "https://api.open-meteo.com/v1/forecast" +
                      $"?latitude={_lat}&longitude={_lon}" +
                      "&current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,precipitation,weather_code,cloud_cover,surface_pressure,wind_speed_10m,wind_direction_10m,wind_gusts_10m" +
                      "&hourly=temperature_2m,weather_code,precipitation_probability,precipitation,wind_speed_10m,uv_index,visibility" +
                      "&daily=weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset,uv_index_max,precipitation_probability_max,wind_speed_10m_max" +
                      "&timezone=Asia%2FShanghai&forecast_days=7";
            var json = await Http.GetStringAsync(url);
            using var doc = JsonDocument.Parse(json);
            var root = doc.RootElement;
            var current = root.GetProperty("current");
            var code = current.GetProperty("weather_code").GetInt32();
            var isDay = Num(current, "is_day", 1) > 0.5;
            var (icon, color) = IconFor(code, isDay);

            // AQI：Open-Meteo air-quality API（CAMS 模型），失败不影响主天气
            int? aqi = null; double? pm25 = null;
            try
            {
                var aqJson = await Http.GetStringAsync(
                    "https://air-quality-api.open-meteo.com/v1/air-quality" +
                    $"?latitude={_lat}&longitude={_lon}&current=us_aqi,pm2_5&timezone=Asia%2FShanghai");
                using var aqDoc = JsonDocument.Parse(aqJson);
                var aqCurrent = aqDoc.RootElement.GetProperty("current");
                if (aqCurrent.TryGetProperty("us_aqi", out var a) &&
                    a.ValueKind == JsonValueKind.Number) aqi = (int)Math.Round(a.GetDouble());
                if (aqCurrent.TryGetProperty("pm2_5", out var p) &&
                    p.ValueKind == JsonValueKind.Number) pm25 = p.GetDouble();
            }
            catch { }

            var hourlyRoot = root.GetProperty("hourly");
            var hTimes = hourlyRoot.GetProperty("time");
            var hTemps = hourlyRoot.GetProperty("temperature_2m");
            var hCodes = hourlyRoot.GetProperty("weather_code");
            var hProb = hourlyRoot.GetProperty("precipitation_probability");
            var hPrecip = hourlyRoot.GetProperty("precipitation");
            var hWind = hourlyRoot.GetProperty("wind_speed_10m");
            var hUv = hourlyRoot.GetProperty("uv_index");
            var hVis = hourlyRoot.GetProperty("visibility");

            var hourly = new List<HourForecast>();
            double uvNow = 0, visKm = 0;
            var nowHour = DateTime.Now;
            for (var i = 0; i < hTimes.GetArrayLength() && hourly.Count < 24; i++)
            {
                var t = DateTime.Parse(hTimes[i].GetString()!);
                if (t < nowHour.AddHours(-1)) continue;
                if (hourly.Count == 0)
                {
                    uvNow = ArrNum(hUv, i);
                    visKm = ArrNum(hVis, i) / 1000.0;
                }
                var (hi, hc) = IconFor((int)ArrNum(hCodes, i), t.Hour is >= 6 and < 19);
                hourly.Add(new HourForecast(
                    hourly.Count == 0 ? "现在" : $"{t.Hour}:00", hi, hc,
                    ArrNum(hTemps, i), (int)Math.Round(ArrNum(hProb, i)),
                    ArrNum(hPrecip, i), ArrNum(hWind, i)));
            }

            var dailyRoot = root.GetProperty("daily");
            var dTimes = dailyRoot.GetProperty("time");
            var dCodes = dailyRoot.GetProperty("weather_code");
            var dMax = dailyRoot.GetProperty("temperature_2m_max");
            var dMin = dailyRoot.GetProperty("temperature_2m_min");
            var dProb = dailyRoot.GetProperty("precipitation_probability_max");
            string[] week = { "周日", "周一", "周二", "周三", "周四", "周五", "周六" };
            var daily = new List<DayForecast>();
            for (var i = 0; i < dTimes.GetArrayLength(); i++)
            {
                var d = DateTime.Parse(dTimes[i].GetString()!);
                var c = (int)ArrNum(dCodes, i);
                var (di, dc) = IconFor(c);
                daily.Add(new DayForecast(
                    i == 0 ? "今天" : week[(int)d.DayOfWeek], di, dc, Describe(c),
                    ArrNum(dMin, i), ArrNum(dMax, i), (int)Math.Round(ArrNum(dProb, i))));
            }

            DateTime? sunrise = null, sunset = null;
            try
            {
                sunrise = DateTime.Parse(
                    dailyRoot.GetProperty("sunrise")[0].GetString()!);
                sunset = DateTime.Parse(
                    dailyRoot.GetProperty("sunset")[0].GetString()!);
            }
            catch { }
            var uvMax = ArrNum(dailyRoot.GetProperty("uv_index_max"), 0);
            var uv = Math.Max(uvNow, isDay ? uvNow : 0);
            var gust = Num(current, "wind_gusts_10m");
            var precipProbMax = daily.Count > 0 ? daily[0].PrecipProb : 0;
            var precipMm = Num(current, "precipitation");
            var temp = Num(current, "temperature_2m");

            var warning = DeriveWarning(code, gust, aqi, precipProbMax,
                hourly.Take(6).Select(h => h.PrecipProb).DefaultIfEmpty(0).Max());
            var advice = LifeAdvice(temp, code, precipProbMax, aqi, uvMax, gust);

            return new WeatherInfo(
                _city, temp, Describe(code),
                Num(current, "apparent_temperature"),
                icon, color,
                (int)Math.Round(Num(current, "relative_humidity_2m")),
                Num(current, "wind_speed_10m"),
                WindDir(Num(current, "wind_direction_10m")),
                hourly, daily,
                daily.Count > 0 ? daily[0].MinC : temp,
                daily.Count > 0 ? daily[0].MaxC : temp,
                aqi, AqiLabel(aqi), pm25,
                Num(current, "surface_pressure"), visKm,
                uv, UvLabel(uvMax),
                sunrise?.ToString("HH:mm") ?? "--:--",
                sunset?.ToString("HH:mm") ?? "--:--",
                sunrise, sunset,
                precipProbMax, precipMm, gust,
                (int)Math.Round(Num(current, "cloud_cover")), isDay,
                warning, advice);
        }
        catch { return null; }
    }

    /// <summary>本地派生的天气提醒（非官方预警）：雷暴/大雨雪/雾/大风/重污染/高降水概率。</summary>
    private static string? DeriveWarning(int code, double gustKmh, int? aqi,
        int precipProbMax, int precipProb6h)
    {
        if (code is 95 or 96 or 99) return "雷阵雨提醒 · 注意防雷避雨";
        if (code is 65 or 82) return "大雨提醒 · 出门带伞防积水";
        if (code is 75 or 86) return "大雪提醒 · 路面湿滑慢行";
        if (code is 45 or 48) return "大雾提醒 · 能见度低注意出行";
        if (gustKmh >= 62) return $"大风提醒 · 阵风 {gustKmh:0} km/h";
        if (aqi is >= 201) return $"空气重污染提醒 · AQI {aqi} 戴口罩";
        if (precipProb6h >= 70) return $"降雨提醒 · 未来6小时降水概率 {precipProb6h}%";
        if (aqi is >= 151) return $"空气污染提醒 · AQI {aqi}";
        if (precipProbMax >= 80) return $"降雨提醒 · 今日降水概率 {precipProbMax}%";
        return null;
    }

    private static string LifeAdvice(double temp, int code, int precipProb,
        int? aqi, double uvMax, double gustKmh)
    {
        var tips = new List<string>();
        if (precipProb >= 50 || code is >= 51 and <= 67 or >= 80 and <= 82 or >= 95)
            tips.Add("记得带伞");
        if (aqi is >= 151) tips.Add("空气较差，出门戴口罩");
        else if (aqi is >= 101) tips.Add("敏感人群减少户外活动");
        if (temp <= 5) tips.Add("天冷，穿厚外套注意保暖");
        else if (temp <= 12) tips.Add("偏凉，适合外套+长裤");
        else if (temp >= 32) tips.Add("高温，多喝水防中暑");
        else if (temp >= 26) tips.Add("偏热，穿短袖注意防晒");
        if (uvMax >= 6) tips.Add("紫外线强，做好防晒");
        if (gustKmh >= 50) tips.Add("风大，远离广告牌和高空坠物");
        if (tips.Count == 0) tips.Add("天气不错，适合出门走走");
        return string.Join("；", tips) + "。";
    }

    public static string AqiLabel(int? aqi) => aqi switch
    {
        null => "暂无",
        <= 50 => "优",
        <= 100 => "良",
        <= 150 => "轻度污染",
        <= 200 => "中度污染",
        <= 300 => "重度污染",
        _ => "严重污染",
    };

    public static string UvLabel(double uv) => uv switch
    {
        < 3 => "低",
        < 6 => "中等",
        < 8 => "高",
        < 11 => "很高",
        _ => "极高",
    };

    public static (string Icon, string Color) IconFor(int code, bool isDay = true) => code switch
    {
        0 => isDay ? ("☀", "#FFC53D") : ("☾", "#FDE68A"),
        1 or 2 => isDay ? ("⛅", "#FFD166") : ("☁", "#B8C5D6"),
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

    public static int WindLevel(double kmh) => kmh switch
    {
        < 1 => 0, < 6 => 1, < 12 => 2, < 20 => 3, < 29 => 4, < 39 => 5,
        < 50 => 6, < 62 => 7, < 75 => 8, < 89 => 9, < 103 => 10,
        < 118 => 11, _ => 12,
    };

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

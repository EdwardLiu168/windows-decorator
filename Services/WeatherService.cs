using System.Net.Http;
using System.Net.Http.Headers;
using System.Reflection;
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
    string? Warning, string LifeAdvice, bool OfficialWarning = false);

public sealed class WeatherService
{
    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(10) };
    private string _city = "武汉";
    private double _lat = 30.5928;
    private double _lon = 114.3055;
    private bool _located;
    public string ManualCity { get; set; } = "";
    private string _appliedManualCity = "\0";

    // 36/44：手动城市完全覆盖自动定位；清空则恢复自动
    private async Task ApplyManualCityAsync()
    {
        var manual = ManualCity.Trim();
        if (manual == _appliedManualCity) return;
        _appliedManualCity = manual;
        _cache = null;
        if (manual.Length == 0) { _located = false; return; }
        _city = manual;
        _located = true; // 不再跑自动定位
        try
        {
            var json = await Http.GetStringAsync(
                "https://geocoding-api.open-meteo.com/v1/search?count=1&language=zh&name=" +
                Uri.EscapeDataString(manual));
            using var doc = JsonDocument.Parse(json);
            if (doc.RootElement.TryGetProperty("results", out var results) &&
                results.GetArrayLength() > 0)
            {
                _lat = results[0].GetProperty("latitude").GetDouble();
                _lon = results[0].GetProperty("longitude").GetDouble();
            }
        }
        catch { /* 晴川按城市名查即可；坐标拿不到时兜底源可能不准 */ }
    }

    private async Task LocateAsync()
    {
        if (_located || ManualCity.Trim().Length > 0) return;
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


    // ---------- 晴川观象 qc-meteo（26）----------
    // Token 绝不进源码：构建时由 GitHub Actions Secret QC_METEO_TOKEN 经
    // csproj AssemblyMetadata 注入 exe；本地开发可用环境变量覆盖。
    // 无 token / 晴川失败 → 自动 Open-Meteo 兜底；结果积极缓存 30 分钟，
    // 失败时先用 6 小时内旧缓存，避免频繁打接口。
    private WeatherInfo? _cache;
    private DateTime _cacheAt = DateTime.MinValue;
    private string _cacheCity = "";

    private static string? QcToken()
    {
        var env = Environment.GetEnvironmentVariable("QC_METEO_TOKEN");
        if (!string.IsNullOrWhiteSpace(env)) return env.Trim();
        var meta = Assembly.GetExecutingAssembly()
            .GetCustomAttributes<AssemblyMetadataAttribute>()
            .FirstOrDefault(a => a.Key == "QcMeteoToken")?.Value;
        return string.IsNullOrWhiteSpace(meta) ? null : meta.Trim();
    }

    public async Task<WeatherInfo?> GetAsync()
    {
        await ApplyManualCityAsync();
        await LocateAsync();
        if (_cache is not null && _cacheCity == _city &&
            DateTime.Now - _cacheAt < TimeSpan.FromMinutes(30))
            return _cache;

        WeatherInfo? result = null;
        var token = QcToken();
        if (token is not null)
        {
            try { result = await GetQcAsync(token); }
            catch { result = null; }
        }
        if (result is null)
        {
            // 晴川挂/无 token：6 小时内旧缓存优先于再打兜底源（积极缓存）
            if (_cache is not null && _cacheCity == _city &&
                DateTime.Now - _cacheAt < TimeSpan.FromHours(6) && token is not null)
                return _cache;
            result = await GetOpenMeteoAsync();
        }
        if (result is not null)
        {
            _cache = result;
            _cacheAt = DateTime.Now;
            _cacheCity = _city;
        }
        return result ?? _cache;
    }

    private static JsonElement? Pick(JsonElement e, params string[] names)
    {
        foreach (var n in names)
            if (e.ValueKind == JsonValueKind.Object && e.TryGetProperty(n, out var v) &&
                v.ValueKind is not (JsonValueKind.Null or JsonValueKind.Undefined))
                return v;
        return null;
    }

    private static double PickNum(JsonElement e, double fallback, params string[] names)
    {
        var v = Pick(e, names);
        if (v is null) return fallback;
        if (v.Value.ValueKind == JsonValueKind.Number) return v.Value.GetDouble();
        return double.TryParse(v.Value.GetString(), out var d) ? d : fallback;
    }

    private static string PickStr(JsonElement e, string fallback, params string[] names)
    {
        var v = Pick(e, names);
        if (v is null) return fallback;
        return v.Value.ValueKind == JsonValueKind.String
            ? v.Value.GetString() ?? fallback
            : v.Value.ToString();
    }

    private async Task<WeatherInfo?> GetQcAsync(string token)
    {
        var city = Uri.EscapeDataString(_city);
        using var req = new HttpRequestMessage(HttpMethod.Get,
            $"https://meteo.weishenai.cn/api/v1/meteo/weather?city={city}&days=7&hours=24");
        req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", token);
        using var resp = await Http.SendAsync(req);
        if (!resp.IsSuccessStatusCode) return null;
        var json = await resp.Content.ReadAsStringAsync();
        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;
        if (Pick(root, "data") is { ValueKind: JsonValueKind.Object } data) root = data;
        var now = Pick(root, "now", "current", "realtime") ?? root;
        var text = PickStr(now, "", "text", "weather", "condition", "desc");
        if (string.IsNullOrEmpty(text)) return null; // 结构对不上就兜底，不硬凑
        var temp = PickNum(now, double.NaN, "temp", "temperature", "temp_c");
        if (double.IsNaN(temp)) return null;
        var isDay = DateTime.Now.Hour is >= 6 and < 19;
        var (icon, color) = KindForText(text, isDay);
        var loc = Pick(root, "location");
        var cityName = loc is not null
            ? PickStr(loc.Value, _city, "display_name", "name", "city") : _city;
        var windMs = PickNum(now, 0, "wind_speed_ms", "windSpeedMs");
        var windKmh = windMs > 0 ? windMs * 3.6
            : PickNum(now, 0, "wind_speed_kmh", "wind_speed", "windSpeed");
        if (windKmh is > 0 and < 25 && Pick(now, "wind_speed_kmh") is null)
            windKmh *= 3.6; // 晴川风速多为 m/s

        var hourly = new List<HourForecast>();
        if (Pick(root, "hourly", "hours", "hourly_forecast") is
            { ValueKind: JsonValueKind.Array } hours)
            foreach (var h in hours.EnumerateArray().Take(24))
            {
                var ht = PickStr(h, "", "text", "weather", "condition");
                var (hi, hc) = KindForText(ht, isDay);
                var time = PickStr(h, "", "time", "hour", "fx_time", "datetime");
                if (DateTime.TryParse(time, out var parsed))
                    time = hourly.Count == 0 ? "现在" : $"{parsed.Hour}:00";
                hourly.Add(new HourForecast(time, hi, hc,
                    PickNum(h, temp, "temp", "temperature"),
                    (int)Math.Round(PickNum(h, 0, "precip_prob", "pop", "precipitation_probability")),
                    PickNum(h, 0, "precip_mm", "precipitation", "precip"),
                    PickNum(h, windKmh, "wind_speed_kmh", "wind_speed") * 1));
            }

        var daily = new List<DayForecast>();
        string[] week = { "周日", "周一", "周二", "周三", "周四", "周五", "周六" };
        if (Pick(root, "daily", "days", "daily_forecast", "forecast") is
            { ValueKind: JsonValueKind.Array } days)
            foreach (var d in days.EnumerateArray().Take(7))
            {
                var dt = PickStr(d, "", "text_day", "text", "weather", "condition");
                var (di, dc) = KindForText(dt);
                var dateStr = PickStr(d, "", "date", "fx_date", "day");
                var label = daily.Count == 0 ? "今天"
                    : DateTime.TryParse(dateStr, out var pd) ? week[(int)pd.DayOfWeek] : dateStr;
                daily.Add(new DayForecast(label, di, dc, dt,
                    PickNum(d, temp, "temp_min", "min", "low", "temp_low"),
                    PickNum(d, temp, "temp_max", "max", "high", "temp_high"),
                    (int)Math.Round(PickNum(d, 0, "precip_prob", "pop", "precipitation_probability"))));
            }

        // 官方预警（中央气象台同步）：warnings 数组或字符串
        string? warning = null;
        var warnEl = Pick(root, "warnings", "warning", "alerts", "alert");
        if (warnEl is { ValueKind: JsonValueKind.Array } arr && arr.GetArrayLength() > 0)
        {
            var first = arr[0];
            warning = first.ValueKind == JsonValueKind.String
                ? first.GetString()
                : PickStr(first, "", "title", "headline", "name", "text", "type");
            if (string.IsNullOrWhiteSpace(warning)) warning = null;
            else if (!warning.Contains("预警")) warning += "预警";
        }
        else if (warnEl is { ValueKind: JsonValueKind.String } ws &&
                 !string.IsNullOrWhiteSpace(ws.GetString()))
            warning = ws.GetString();

        // 生活指数 → 建议文案
        var advice = "";
        if (Pick(root, "life_indices", "indices", "life_index") is
            { ValueKind: JsonValueKind.Array } idx)
            // 76：结论式措辞，如「穿衣较冷 · 不用带伞 · 防晒强」
            advice = string.Join(" · ", idx.EnumerateArray().Take(5).Select(i =>
                ConclusionAdvice(PickStr(i, "", "name", "title"),
                    PickStr(i, "", "level", "category", "text", "desc")))
                .Where(x => x.Length > 0));
        if (string.IsNullOrWhiteSpace(advice))
            advice = LifeAdvice(temp, 0, daily.FirstOrDefault()?.PrecipProb ?? 0, null, 0, windKmh);

        // 66：晴川无 AQI/日出日落/UV 等字段，总是拉 Open-Meteo 补充（其内部有缓存），
        // 实况与预警仍以晴川为准；补充失败也不影响晴川主数据
        WeatherInfo? supplement = null;
        try { supplement = await GetOpenMeteoAsync(); } catch { }
        if (hourly.Count == 0 && supplement is not null) hourly = supplement.Hourly;
        if (daily.Count == 0 && supplement is not null) daily = supplement.Daily;

        return new WeatherInfo(
            cityName, temp, text,
            PickNum(now, temp, "feels_like", "feelsLike", "apparent_temperature", "feel_temp"),
            icon, color,
            (int)Math.Round(PickNum(now, supplement?.Humidity ?? 0, "humidity", "relative_humidity")),
            windKmh,
            PickStr(now, supplement?.WindDirection ?? "", "wind_dir", "wind_direction", "windDir"),
            hourly, daily,
            daily.Count > 0 ? daily[0].MinC : temp,
            daily.Count > 0 ? daily[0].MaxC : temp,
            supplement?.Aqi, supplement?.AqiLabel ?? "暂无", supplement?.Pm25,
            PickNum(now, supplement?.PressureHpa ?? 0, "pressure", "pressure_hpa"),
            PickNum(now, supplement?.VisibilityKm ?? 0, "visibility_km", "visibility"),
            supplement?.UvIndex ?? 0, supplement?.UvLabel ?? "低",
            supplement?.Sunrise ?? "--:--", supplement?.Sunset ?? "--:--",
            supplement?.SunriseTime, supplement?.SunsetTime,
            daily.FirstOrDefault()?.PrecipProb ?? 0,
            PickNum(now, 0, "precip_mm", "precipitation", "precip"),
            supplement?.WindGustKmh ?? windKmh,
            supplement?.CloudCover ?? 0, isDay,
            warning, advice, OfficialWarning: warning is not null);
    }

    private async Task<WeatherInfo?> GetOpenMeteoAsync()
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

    /// <summary>76：晴川生活指数改结论式：「穿衣 较冷」→「穿衣较冷」，
    /// 「带伞 不带伞」→「不用带伞」，「防晒 强」→「防晒强」。</summary>
    private static string ConclusionAdvice(string name, string level)
    {
        name = name.Trim(); level = level.Trim();
        if (name.Length == 0) return level;
        if (level.Length == 0) return "";
        if (name.Contains("伞"))
            return level.Contains("不") ? "不用带伞" : "记得带伞";
        if (level == name) return name;
        if (level.StartsWith(name)) return level;
        if (level.StartsWith("不")) return "不用" + name;
        return name + level;
    }

    private static string LifeAdvice(double temp, int code, int precipProb,
        int? aqi, double uvMax, double gustKmh)
    {
        // 76：与晴川指数同一结论式格式
        var tips = new List<string>
        {
            temp <= 5 ? "穿衣厚重保暖" : temp <= 12 ? "穿衣较冷" :
            temp <= 20 ? "穿衣舒适" : temp <= 27 ? "穿衣较热" : "穿衣炎热防暑",
            precipProb >= 50 || code is >= 51 and <= 67 or >= 80 and <= 82 or >= 95
                ? "记得带伞" : "不用带伞",
            uvMax >= 8 ? "防晒很强" : uvMax >= 6 ? "防晒强" :
            uvMax >= 3 ? "防晒中等" : "防晒弱",
        };
        if (aqi is >= 151) tips.Add("空气差戴口罩");
        if (gustKmh >= 50) tips.Add("风大注意安全");
        return string.Join(" · ", tips);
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

    /// <summary>图标 kind（WeatherIcons 矢量绘制）+ 代表色。</summary>
    public static (string Icon, string Color) IconFor(int code, bool isDay = true) => code switch
    {
        0 => isDay ? ("sunny", "#FFC53D") : ("clear-night", "#FDE68A"),
        1 or 2 => isDay ? ("partly", "#FFD166") : ("partly-night", "#B8C5D6"),
        3 => ("overcast", "#B8C5D6"),
        45 or 48 => ("fog", "#A8B8C8"),
        51 or 53 or 55 => ("drizzle", "#7DD3FC"),
        61 or 63 or 65 or 66 or 67 => ("rain", "#38BDF8"),
        71 or 73 or 75 or 77 or 85 or 86 => ("snow", "#E0F2FE"),
        80 or 81 or 82 => ("rain", "#38BDF8"),
        95 or 96 or 99 => ("thunder", "#FACC15"),
        _ => ("sunny", "#FFC53D"),
    };

    /// <summary>中文天气文本（晴川）→ 图标 kind。</summary>
    public static (string Icon, string Color) KindForText(string text, bool isDay = true)
    {
        if (text.Contains('雷')) return ("thunder", "#FACC15");
        if (text.Contains('雪')) return ("snow", "#E0F2FE");
        if (text.Contains("毛毛雨") || text.Contains("小雨")) return ("drizzle", "#7DD3FC");
        if (text.Contains('雨')) return ("rain", "#38BDF8");
        if (text.Contains('雾') || text.Contains('霾')) return ("fog", "#A8B8C8");
        if (text.Contains('阴')) return ("overcast", "#B8C5D6");
        if (text.Contains("多云")) return isDay ? ("partly", "#FFD166") : ("partly-night", "#B8C5D6");
        if (text.Contains('晴')) return isDay ? ("sunny", "#FFC53D") : ("clear-night", "#FDE68A");
        return ("cloudy", "#B8C5D6");
    }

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

using System.Net.Http;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace WindowsDecorator.Services;

/// <summary>
/// 歌词源优先级（83）：QQ 音乐第一、网易云第二、LRCLIB 最后。
/// 83：繁转简转换已整个删除，歌词原文显示。
/// </summary>
public sealed class LyricService
{
    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(8) };
    private string _cacheKey = "";
    private List<(TimeSpan Time, string Text)> _lines = new();
    private bool _fetching;
    private DateTime _lastFailTime = DateTime.MinValue;
    public int LastLineCount { get; private set; }
    public bool IsFetching => _fetching;
    public bool HasLyrics => _lines.Count > 0;
    public string LastSource { get; private set; } = "无";

    public sealed record LyricLineInfo(string Text, TimeSpan Start, TimeSpan NextStart);

    public async Task<LyricLineInfo?> GetCurrentLineInfoAsync(string title, string artist, TimeSpan position)
    {
        var text = await GetCurrentLineAsync(title, artist, position);
        if (text is null) return null;
        for (var i = 0; i < _lines.Count; i++)
        {
            if (_lines[i].Time <= position &&
                (i + 1 >= _lines.Count || _lines[i + 1].Time > position))
            {
                var next = i + 1 < _lines.Count
                    ? _lines[i + 1].Time
                    : _lines[i].Time + TimeSpan.FromSeconds(5);
                return new LyricLineInfo(text, _lines[i].Time, next);
            }
        }
        return null;
    }

    public async Task<string?> GetCurrentLineAsync(string title, string artist, TimeSpan position)
    {
        var key = title + "|" + artist;
        // 75：切歌瞬间先清空旧歌词，绝不把上一首串到新歌（纯音乐也一样）
        if (key != _cacheKey)
        {
            _cacheKey = key;
            _lines = new();
            LastLineCount = 0;
            LastSource = "无";
        }
        if (_lines.Count == 0 && !_fetching &&
            DateTime.Now - _lastFailTime > TimeSpan.FromSeconds(20))
        {
            _fetching = true;
            var fetchKey = key;
            try
            {
                // 83：QQ 第一、网易云第二、LRCLIB 最后
                var lrc = await FetchFromQqAsync(title, artist);
                LastSource = lrc is null ? "无" : "QQ音乐";
                if (lrc is null)
                {
                    lrc = await FetchFromNetEaseAsync(title, artist);
                    if (lrc is not null) LastSource = "网易云";
                }
                if (lrc is null)
                {
                    lrc = await FetchFromLrcLibAsync(title, artist);
                    if (lrc is not null) LastSource = "LRCLIB";
                }
                if (fetchKey == _cacheKey)
                {
                    _lines = lrc is null ? new() : ParseLrc(lrc);
                    LastLineCount = _lines.Count;
                    if (_lines.Count == 0) _lastFailTime = DateTime.Now;
                }
            }
            catch { if (fetchKey == _cacheKey) { _lines = new(); _lastFailTime = DateTime.Now; } }
            finally { _fetching = false; }
        }
        string? current = null;
        foreach (var (time, text) in _lines)
        {
            if (time <= position) current = text;
            else break;
        }
        return string.IsNullOrWhiteSpace(current) ? null : current;
    }

    private static async Task<string?> FetchFromQqAsync(string title, string artist)
    {
        try
        {
            var firstArtist = artist.Split('/', '、', ',')[0].Trim();
            var searchUrl = "https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg" +
                            "?is_xml=0&format=json&key=" +
                            Uri.EscapeDataString(title + " " + firstArtist);
            using var req = new HttpRequestMessage(HttpMethod.Get, searchUrl);
            req.Headers.UserAgent.ParseAdd("Mozilla/5.0");
            req.Headers.Referrer = new Uri("https://y.qq.com/");
            using var resp = await Http.SendAsync(req);
            using var doc = JsonDocument.Parse(await resp.Content.ReadAsStringAsync());
            var songs = doc.RootElement.GetProperty("data")
                .GetProperty("song").GetProperty("itemlist");
            if (songs.GetArrayLength() == 0) return null;
            string? mid = null;
            foreach (var song in songs.EnumerateArray())
            {
                var name = song.GetProperty("name").GetString() ?? "";
                if (name.Contains(title) || title.Contains(name))
                {
                    mid = song.GetProperty("mid").GetString();
                    break;
                }
            }
            mid ??= songs[0].GetProperty("mid").GetString();
            if (string.IsNullOrEmpty(mid)) return null;

            var lyricUrl = "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg" +
                           $"?songmid={mid}&format=json&nobase64=1";
            using var lreq = new HttpRequestMessage(HttpMethod.Get, lyricUrl);
            lreq.Headers.UserAgent.ParseAdd("Mozilla/5.0");
            lreq.Headers.Referrer = new Uri("https://y.qq.com/");
            using var lresp = await Http.SendAsync(lreq);
            using var ldoc = JsonDocument.Parse(await lresp.Content.ReadAsStringAsync());
            if (ldoc.RootElement.TryGetProperty("lyric", out var lyric) &&
                !string.IsNullOrWhiteSpace(lyric.GetString()))
                return lyric.GetString();
        }
        catch { }
        return null;
    }

    private static async Task<string?> FetchFromLrcLibAsync(string title, string artist)
    {
        try
        {
            var firstArtist = artist.Split('/', '、', ',')[0].Trim();
            var url = "https://lrclib.net/api/search?track_name=" +
                      Uri.EscapeDataString(title) + "&artist_name=" +
                      Uri.EscapeDataString(firstArtist);
            using var req = new HttpRequestMessage(HttpMethod.Get, url);
            req.Headers.UserAgent.ParseAdd("WindowsDecorator/0.6");
            using var resp = await Http.SendAsync(req);
            if (!resp.IsSuccessStatusCode) return null;
            using var doc = JsonDocument.Parse(await resp.Content.ReadAsStringAsync());
            foreach (var item in doc.RootElement.EnumerateArray())
            {
                if (item.TryGetProperty("syncedLyrics", out var synced) &&
                    synced.ValueKind == JsonValueKind.String &&
                    !string.IsNullOrWhiteSpace(synced.GetString()))
                    return synced.GetString();
            }
        }
        catch { }
        return null;
    }

    private static async Task<string?> FetchFromNetEaseAsync(string title, string artist)
    {
        try
        {
            var firstArtist = artist.Split('/', '、', ',')[0].Trim();
            var searchUrl = "https://music.163.com/api/cloudsearch/pc?s=" +
                            Uri.EscapeDataString(title + " " + firstArtist) + "&type=1&limit=5";
            using var req = new HttpRequestMessage(HttpMethod.Get, searchUrl);
            req.Headers.UserAgent.ParseAdd("Mozilla/5.0");
            req.Headers.Referrer = new Uri("https://music.163.com/");
            using var resp = await Http.SendAsync(req);
            using var doc = JsonDocument.Parse(await resp.Content.ReadAsStringAsync());
            var songs = doc.RootElement.GetProperty("result").GetProperty("songs");
            foreach (var song in songs.EnumerateArray())
            {
                var id = song.GetProperty("id").GetInt64();
                var lyricUrl = $"https://music.163.com/api/song/lyric?id={id}&lv=1&kv=1&tv=-1";
                using var lreq = new HttpRequestMessage(HttpMethod.Get, lyricUrl);
                lreq.Headers.UserAgent.ParseAdd("Mozilla/5.0");
                lreq.Headers.Referrer = new Uri("https://music.163.com/");
                using var lresp = await Http.SendAsync(lreq);
                using var ldoc = JsonDocument.Parse(await lresp.Content.ReadAsStringAsync());
                if (ldoc.RootElement.TryGetProperty("lrc", out var lrc) &&
                    lrc.TryGetProperty("lyric", out var lyric) &&
                    !string.IsNullOrWhiteSpace(lyric.GetString()))
                    return lyric.GetString();
            }
        }
        catch { }
        return null;
    }

    private static List<(TimeSpan, string)> ParseLrc(string lrc)
    {
        var result = new List<(TimeSpan, string)>();
        foreach (var line in lrc.Split('\n'))
        {
            var matches = Regex.Matches(line, @"\[(\d+):(\d+)(?:\.(\d+))?\]");
            if (matches.Count == 0) continue;
            var text = Regex.Replace(line, @"\[[^\]]*\]", "").Trim(); // 83：原文显示，不做繁转简
            if (text.Length == 0) continue;
            if (Regex.IsMatch(text, @"^(词|曲|编曲|制作人|混音|母带|录音|和声|吉他|贝斯|鼓|弦乐|OP|SP)[：:]"))
                continue;
            foreach (Match m in matches)
            {
                var ms = m.Groups[3].Success
                    ? int.Parse(m.Groups[3].Value.PadRight(3, '0')[..3]) : 0;
                // TimeSpan(days, hours, minutes, seconds, ms) —— 分秒位置不能写错
                result.Add((new TimeSpan(0, 0, int.Parse(m.Groups[1].Value),
                    int.Parse(m.Groups[2].Value), ms), text));
            }
        }
        return result.OrderBy(x => x.Item1).ToList();
    }
}

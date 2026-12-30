using System.Net.Http;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace WindowsDecorator.Services;

/// <summary>
/// 歌词获取。第一版走网易云公开接口按歌名+歌手搜索匹配；
/// QQ 音乐、酷狗的歌词源后续逐个适配，匹配不到时只显示歌名。
/// </summary>
public sealed partial class LyricService
{
    private static readonly HttpClient Http = CreateClient();

    private static HttpClient CreateClient()
    {
        var client = new HttpClient { Timeout = TimeSpan.FromSeconds(10) };
        client.DefaultRequestHeaders.Add("Referer", "https://music.163.com");
        client.DefaultRequestHeaders.Add("User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36");
        return client;
    }

    private string _cacheKey = "";
    private List<(TimeSpan Time, string Text)> _lines = new();

    public async Task<string?> GetCurrentLineAsync(string title, string artist, TimeSpan position)
    {
        if (string.IsNullOrWhiteSpace(title)) return null;

        var key = title + "|" + artist;
        if (key != _cacheKey)
        {
            _cacheKey = key;
            _lines = await FetchAsync(title, artist);
        }

        if (_lines.Count == 0) return null;

        string? current = null;
        foreach (var (time, text) in _lines)
        {
            if (time <= position) current = text;
            else break;
        }
        return current;
    }

    private async Task<List<(TimeSpan, string)>> FetchAsync(string title, string artist)
    {
        try
        {
            var query = Uri.EscapeDataString($"{title} {artist}".Trim());
            var searchUrl = $"https://music.163.com/api/search/get/web?csrf_token=&type=1&s={query}&limit=1";
            var searchJson = await Http.GetStringAsync(searchUrl);
            using var searchDoc = JsonDocument.Parse(searchJson);
            var songs = searchDoc.RootElement.GetProperty("result").GetProperty("songs");
            if (songs.GetArrayLength() == 0) return new();
            var id = songs[0].GetProperty("id").GetInt64();

            var lyricUrl = $"https://music.163.com/api/song/lyric?id={id}&lv=1&kv=1&tv=-1";
            var lyricJson = await Http.GetStringAsync(lyricUrl);
            using var lyricDoc = JsonDocument.Parse(lyricJson);
            if (!lyricDoc.RootElement.TryGetProperty("lrc", out var lrc)) return new();
            var lyricText = lrc.GetProperty("lyric").GetString() ?? "";
            return ParseLrc(lyricText);
        }
        catch
        {
            return new();
        }
    }

    private static List<(TimeSpan, string)> ParseLrc(string lrc)
    {
        var result = new List<(TimeSpan, string)>();
        foreach (var rawLine in lrc.Split('\n'))
        {
            var matches = TimeTagRegex().Matches(rawLine);
            if (matches.Count == 0) continue;
            var text = TimeTagRegex().Replace(rawLine, "").Trim();
            if (text.Length == 0) continue;
            foreach (Match m in matches)
            {
                var minutes = int.Parse(m.Groups[1].Value);
                var seconds = double.Parse(m.Groups[2].Value);
                result.Add((TimeSpan.FromMinutes(minutes) + TimeSpan.FromSeconds(seconds), text));
            }
        }
        result.Sort((a, b) => a.Item1.CompareTo(b.Item1));
        return result;
    }

    [GeneratedRegex(@"\[(\d+):(\d+(?:\.\d+)?)\]")]
    private static partial Regex TimeTagRegex();
}

using Windows.Media.Control;

namespace WindowsDecorator.Services;

public sealed record MediaInfo(
    string Title,
    string Artist,
    string AppName,
    bool IsPlaying,
    TimeSpan Position,
    TimeSpan Duration);

/// <summary>
/// 通过 Windows 系统媒体会话（SMTC）读取当前播放。
/// QQ 音乐、网易云音乐、酷狗等国内平台只要向系统上报媒体会话，就能被读到。
/// </summary>
public sealed class MediaService
{
    private GlobalSystemMediaTransportControlsSessionManager? _manager;

    private async Task<GlobalSystemMediaTransportControlsSession?> GetSessionAsync()
    {
        _manager ??= await GlobalSystemMediaTransportControlsSessionManager.RequestAsync();
        return _manager.GetCurrentSession();
    }

    public async Task<MediaInfo?> GetCurrentAsync()
    {
        try
        {
            var session = await GetSessionAsync();
            if (session is null) return null;

            var props = await session.TryGetMediaPropertiesAsync();
            var playback = session.GetPlaybackInfo();
            var timeline = session.GetTimelineProperties();

            var position = timeline.Position;
            // SMTC 的 Position 是上次更新时刻的位置，需要按时间差外推
            if (playback.PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing)
            {
                var elapsed = DateTimeOffset.Now - timeline.LastUpdatedTime;
                if (elapsed > TimeSpan.Zero)
                    position += elapsed;
            }

            return new MediaInfo(
                props.Title ?? "",
                props.Artist ?? "",
                FriendlyAppName(session.SourceAppUserModelId),
                playback.PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing,
                position,
                timeline.EndTime - timeline.StartTime);
        }
        catch
        {
            return null;
        }
    }

    public async Task TogglePlayPauseAsync()
    {
        try
        {
            var session = await GetSessionAsync();
            if (session is not null)
                await session.TryTogglePlayPauseAsync();
        }
        catch { /* 忽略控制失败 */ }
    }

    public async Task NextAsync()
    {
        try
        {
            var session = await GetSessionAsync();
            if (session is not null)
                await session.TrySkipNextAsync();
        }
        catch { /* 忽略控制失败 */ }
    }

    public async Task PreviousAsync()
    {
        try
        {
            var session = await GetSessionAsync();
            if (session is not null)
                await session.TrySkipPreviousAsync();
        }
        catch { /* 忽略控制失败 */ }
    }

    private static string FriendlyAppName(string? appId)
    {
        if (string.IsNullOrEmpty(appId)) return "";
        var lower = appId.ToLowerInvariant();
        if (lower.Contains("qqmusic")) return "QQ音乐";
        if (lower.Contains("cloudmusic") || lower.Contains("netease")) return "网易云音乐";
        if (lower.Contains("kugou")) return "酷狗音乐";
        if (lower.Contains("spotify")) return "Spotify";
        return appId;
    }
}

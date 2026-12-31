using System.Runtime.InteropServices;
using Windows.Media;
using Windows.Media.Control;
using Windows.Storage.Streams;

namespace WindowsDecorator.Services;

public sealed record MediaInfo(
    string Title, string Artist, bool IsPlaying, TimeSpan Position, string AppName,
    byte[]? CoverBytes, bool? Shuffle, MediaPlaybackAutoRepeatMode? RepeatMode, TimeSpan Duration);

public sealed class MediaService
{
    private GlobalSystemMediaTransportControlsSession? _session;

    /// <summary>用户在岛上选定的音乐 App（SourceAppUserModelId），null=自动。</summary>
    public string? SelectedAppId { get; set; }
    public bool SelectorLocked { get; set; }

    public sealed record MusicSession(string AppId, string AppName, bool IsPlaying);

    private static bool IsMusicApp(string? appId)
    {
        var id = (appId ?? "").ToLowerInvariant();
        return id.Contains("qqmusic") || id.Contains("cloudmusic") ||
               id.Contains("netease") || id.Contains("kugou") || id.Contains("spotify");
    }

    /// <summary>当前所有音乐 App 的系统媒体会话（多开时给用户选）。</summary>
    public async Task<List<MusicSession>> GetMusicSessionsAsync()
    {
        try
        {
            var manager = await GlobalSystemMediaTransportControlsSessionManager.RequestAsync();
            return manager.GetSessions()
                .Where(s => IsMusicApp(s.SourceAppUserModelId))
                .GroupBy(s => s.SourceAppUserModelId)
                .Select(g => g.First())
                .Select(s => new MusicSession(
                    s.SourceAppUserModelId,
                    FriendlyAppName(s.SourceAppUserModelId),
                    s.GetPlaybackInfo().PlaybackStatus ==
                        GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing))
                .ToList();
        }
        catch { return new List<MusicSession>(); }
    }

    /// <summary>是否有音乐软件在后台运行（进程级，暂停/未播放也算）。</summary>
    public static bool IsMusicAppRunning()
    {
        try
        {
            return System.Diagnostics.Process.GetProcesses()
                .Any(p =>
                {
                    var n = p.ProcessName.ToLowerInvariant();
                    return n.Contains("qqmusic") || n.Contains("cloudmusic") ||
                           n.Contains("kugou") || n.Contains("spotify");
                });
        }
        catch { return false; }
    }
    private string _coverKey = "";
    private DateTime _coverKeyChangedAt = DateTime.MinValue;
    private byte[]? _coverBytes;
    private byte[]? _staleCoverBytes;

    private async Task<GlobalSystemMediaTransportControlsSession?> GetSessionAsync()
    {
        try
        {
            var manager = await GlobalSystemMediaTransportControlsSessionManager.RequestAsync();
            // 优先选音乐 App 的会话，避免暂停后当前会话被别的 App 抢走导致音乐消失
            var sessions = manager.GetSessions();
            var selected = SelectedAppId is not null
                ? sessions.FirstOrDefault(s => s.SourceAppUserModelId == SelectedAppId)
                : null;
            // 44：手动选择锁定后，所选软件不在时不自动切到别的软件
            _session = selected ?? (SelectorLocked && SelectedAppId is not null
                ? null
                : sessions.FirstOrDefault(s => IsMusicApp(s.SourceAppUserModelId))
                  ?? manager.GetCurrentSession());
            return _session;
        }
        catch { return null; }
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
            if (playback.PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing)
                position += DateTimeOffset.Now - timeline.LastUpdatedTime;

            // 73：封面 key 带专辑名，同名不同专辑也刷新
            var key = props.Title + "|" + props.Artist + "|" + (props.AlbumTitle ?? "");
            if (key != _coverKey)
            {
                var previous = _coverBytes;
                _coverKey = key;
                _coverKeyChangedAt = DateTime.Now;
                var first = await ReadCoverAsync(props.Thumbnail);
                // 切歌瞬间缩略图常还是上一首：与上一首字节相同先视为旧图，
                // 清空占位并在窗口期内继续重读，绝不停在上一首封面
                _staleCoverBytes = previous;
                _coverBytes = first is not null && previous is not null &&
                              first.SequenceEqual(previous) ? null : first;
            }
            else if (DateTime.Now - _coverKeyChangedAt < TimeSpan.FromSeconds(15))
            {
                var fresh = await ReadCoverAsync(props.Thumbnail);
                if (fresh is not null && fresh.Length > 0 &&
                    (_staleCoverBytes is null || !fresh.SequenceEqual(_staleCoverBytes)))
                {
                    _coverBytes = fresh;
                    _staleCoverBytes = null;
                }
                else if (_coverBytes is null &&
                         DateTime.Now - _coverKeyChangedAt > TimeSpan.FromSeconds(6))
                {
                    // 同专辑连播封面本就相同：等够久仍是同一张就接受
                    _coverBytes = fresh ?? _staleCoverBytes;
                    _staleCoverBytes = null;
                }
            }

            return new MediaInfo(
                props.Title ?? "",
                props.Artist ?? "",
                playback.PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing,
                position,
                FriendlyAppName(session.SourceAppUserModelId),
                _coverBytes,
                playback.IsShuffleActive,
                playback.AutoRepeatMode,
                timeline.EndTime);
        }
        catch { return null; }
    }

    private static async Task<byte[]?> ReadCoverAsync(IRandomAccessStreamReference? thumb)
    {
        if (thumb is null) return null;
        try
        {
            using var stream = await thumb.OpenReadAsync();
            var reader = new DataReader(stream.GetInputStreamAt(0));
            await reader.LoadAsync((uint)stream.Size);
            var bytes = new byte[stream.Size];
            reader.ReadBytes(bytes);
            return bytes;
        }
        catch { return null; }
    }

    private static string FriendlyAppName(string? appId)
    {
        if (string.IsNullOrEmpty(appId)) return "";
        var id = appId.ToLowerInvariant();
        if (id.Contains("qqmusic")) return "QQ音乐";
        if (id.Contains("cloudmusic") || id.Contains("netease")) return "网易云音乐";
        if (id.Contains("kugou")) return "酷狗音乐";
        if (id.Contains("spotify")) return "Spotify";
        return appId;
    }

    public async Task TogglePlayPauseAsync()
    {
        var s = await GetSessionAsync();
        if (s is null || !await s.TryTogglePlayPauseAsync()) SendMediaKey(0xB3);
    }

    public async Task NextAsync()
    {
        var s = await GetSessionAsync();
        if (s is null || !await s.TrySkipNextAsync()) SendMediaKey(0xB0);
    }

    public async Task PreviousAsync()
    {
        var s = await GetSessionAsync();
        if (s is null || !await s.TrySkipPreviousAsync()) SendMediaKey(0xB1);
    }

    public async Task<bool> ToggleShuffleAsync(bool current)
    {
        try
        {
            var s = await GetSessionAsync();
            return s is not null && await s.TryChangeShuffleActiveAsync(!current);
        }
        catch { return false; }
    }

    public async Task<bool> CycleRepeatAsync(MediaPlaybackAutoRepeatMode current)
    {
        try
        {
            var next = current switch
            {
                MediaPlaybackAutoRepeatMode.None => MediaPlaybackAutoRepeatMode.List,
                MediaPlaybackAutoRepeatMode.List => MediaPlaybackAutoRepeatMode.Track,
                _ => MediaPlaybackAutoRepeatMode.None,
            };
            var s = await GetSessionAsync();
            return s is not null && await s.TryChangeAutoRepeatModeAsync(next);
        }
        catch { return false; }
    }

    public async Task<bool> SeekAsync(TimeSpan position)
    {
        try
        {
            var s = await GetSessionAsync();
            return s is not null && await s.TryChangePlaybackPositionAsync(position.Ticks);
        }
        catch { return false; }
    }

    /// <summary>通过 UI 自动化直接设置 QQ音乐/网易云进度条的值。</summary>
    public bool TrySeekViaUiAutomation(double ratio)
    {
        try
        {
            var proc = System.Diagnostics.Process.GetProcessesByName("QQMusic")
                .FirstOrDefault(p => p.MainWindowHandle != IntPtr.Zero)
                ?? System.Diagnostics.Process.GetProcessesByName("cloudmusic")
                    .FirstOrDefault(p => p.MainWindowHandle != IntPtr.Zero);
            if (proc is null) return false;
            var root = System.Windows.Automation.AutomationElement.FromHandle(
                proc.MainWindowHandle);
            var sliders = root.FindAll(
                System.Windows.Automation.TreeScope.Descendants,
                new System.Windows.Automation.PropertyCondition(
                    System.Windows.Automation.AutomationElement.ControlTypeProperty,
                    System.Windows.Automation.ControlType.Slider));
            foreach (System.Windows.Automation.AutomationElement slider in sliders)
            {
                if (slider.TryGetCurrentPattern(
                        System.Windows.Automation.RangeValuePattern.Pattern, out var pattern) &&
                    pattern is System.Windows.Automation.RangeValuePattern range &&
                    !range.Current.IsReadOnly && range.Current.Maximum > range.Current.Minimum)
                {
                    var value = range.Current.Minimum +
                        ratio * (range.Current.Maximum - range.Current.Minimum);
                    range.SetValue(value);
                    return true;
                }
            }
        }
        catch { }
        return false;
    }

    [DllImport("user32.dll")]
    private static extern bool GetCursorPos(out POINT point);
    [DllImport("user32.dll")]
    private static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")]
    private static extern void mouse_event(uint flags, uint dx, uint dy, uint data, IntPtr extra);
    private struct POINT { public int X; public int Y; }

    /// <summary>后台点击 QQ音乐进度条对应位置（最接近真拖动）。</summary>
    public bool TrySeekByClickingProgressBar(double ratio)
    {
        try
        {
            var proc = System.Diagnostics.Process.GetProcessesByName("QQMusic")
                .FirstOrDefault(p => p.MainWindowHandle != IntPtr.Zero);
            if (proc is null) return false;
            var root = System.Windows.Automation.AutomationElement.FromHandle(
                proc.MainWindowHandle);
            System.Windows.Automation.AutomationElement? bar = null;
            foreach (var type in new[]
                     {
                         System.Windows.Automation.ControlType.Slider,
                         System.Windows.Automation.ControlType.ProgressBar,
                     })
            {
                var found = root.FindAll(
                    System.Windows.Automation.TreeScope.Descendants,
                    new System.Windows.Automation.PropertyCondition(
                        System.Windows.Automation.AutomationElement.ControlTypeProperty, type));
                foreach (System.Windows.Automation.AutomationElement el in found)
                {
                    var r = el.Current.BoundingRectangle;
                    if (r.Width > 200 && r.Height is > 2 and < 60) { bar = el; break; }
                }
                if (bar is not null) break;
            }
            if (bar is null) return false;
            var rect = bar.Current.BoundingRectangle;
            var x = (int)(rect.Left + ratio * rect.Width);
            var y = (int)(rect.Top + rect.Height / 2);
            GetCursorPos(out var old);
            var previous = GetForegroundWindow();
            SetForegroundWindow(proc.MainWindowHandle);
            System.Threading.Thread.Sleep(120);
            SetCursorPos(x, y);
            mouse_event(0x0002, 0, 0, 0, IntPtr.Zero); // left down
            System.Threading.Thread.Sleep(60);
            mouse_event(0x0004, 0, 0, 0, IntPtr.Zero); // left up
            System.Threading.Thread.Sleep(80);
            SetCursorPos(old.X, old.Y);
            if (previous != IntPtr.Zero) SetForegroundWindow(previous);
            return true;
        }
        catch { return false; }
    }

    [DllImport("user32.dll")]
    private static extern bool SetForegroundWindow(IntPtr hWnd);

    [DllImport("user32.dll")]
    private static extern IntPtr GetForegroundWindow();

    [DllImport("user32.dll")]
    private static extern bool PostMessage(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);

    public void SendArrowSeek(bool forward, int steps)
    {
        try
        {
            var proc = System.Diagnostics.Process.GetProcessesByName("QQMusic")
                .FirstOrDefault(p => p.MainWindowHandle != IntPtr.Zero)
                ?? System.Diagnostics.Process.GetProcessesByName("cloudmusic")
                    .FirstOrDefault(p => p.MainWindowHandle != IntPtr.Zero);
            if (proc is null) return;
            var vk = (byte)(forward ? 0x27 : 0x25); // VK_RIGHT / VK_LEFT
            // QQ音乐只认焦点窗口的方向键：短暂切到它、发键、再切回来
            var previous = GetForegroundWindow();
            SetForegroundWindow(proc.MainWindowHandle);
            System.Threading.Thread.Sleep(120);
            // QQ音乐快进/快退默认快捷键是 Ctrl+方向键，不是裸方向键
            keybd_event(0x11, 0, 0, IntPtr.Zero); // Ctrl down
            for (var i = 0; i < steps; i++)
            {
                keybd_event(vk, 0, 0, IntPtr.Zero);
                keybd_event(vk, 0, 2, IntPtr.Zero);
                System.Threading.Thread.Sleep(40);
            }
            keybd_event(0x11, 0, 2, IntPtr.Zero); // Ctrl up
            System.Threading.Thread.Sleep(80);
            if (previous != IntPtr.Zero) SetForegroundWindow(previous);
        }
        catch { }
    }

    [DllImport("user32.dll")]
    private static extern void keybd_event(byte vk, byte scan, uint flags, IntPtr extra);

    private static void SendMediaKey(byte vk)
    {
        keybd_event(vk, 0, 0, IntPtr.Zero);
        keybd_event(vk, 0, 2, IntPtr.Zero);
    }
}

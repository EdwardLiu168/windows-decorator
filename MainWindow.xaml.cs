using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;
using WindowsDecorator.Services;

namespace WindowsDecorator;

public partial class MainWindow : Window
{
    private const double CollapsedWidth = 340;
    private const double CollapsedHeight = 46;
    private const double ExpandedWidth = 560;
    private const double ExpandedHeight = 340;
    private const double CollapsedRadius = 23;
    private const double ExpandedRadius = 36;

    private readonly SystemMonitor _systemMonitor = new();
    private readonly WeatherService _weatherService = new();
    private readonly MediaService _mediaService = new();
    private readonly LyricService _lyricService = new();
    private readonly AiBalanceService _aiBalanceService = new();

    private bool _expanded;
    private MediaInfo? _media;

    // 逐帧动画状态：用 CompositionTarget.Rendering 跟随屏幕刷新率逐帧绘制，
    // 60Hz 屏就是 60fps，240Hz 屏就是 240fps，不被定时器帧率限制。
    private bool _animating;
    private double _animFromW, _animFromH, _animFromR, _animFromTop;
    private double _animToW, _animToH, _animToR, _animToTop;
    private readonly Stopwatch _animClock = new();
    private const double AnimDurationMs = 460;

    // 全局鼠标钩子：点击岛外任意位置自动收起
    private delegate IntPtr LowLevelMouseProc(int nCode, IntPtr wParam, IntPtr lParam);
    private LowLevelMouseProc? _mouseProc;
    private IntPtr _mouseHook = IntPtr.Zero;

    [DllImport("user32.dll", SetLastError = true)]
    private static extern IntPtr SetWindowsHookEx(int idHook, LowLevelMouseProc lpfn,
        IntPtr hMod, uint dwThreadId);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool UnhookWindowsHookEx(IntPtr hhk);

    [DllImport("user32.dll")]
    private static extern IntPtr CallNextHookEx(IntPtr hhk, int nCode, IntPtr wParam, IntPtr lParam);

    [DllImport("kernel32.dll", CharSet = CharSet.Auto, SetLastError = true)]
    private static extern IntPtr GetModuleHandle(string? lpModuleName);

    [StructLayout(LayoutKind.Sequential)]
    private struct MouseHookStruct
    {
        public int X;
        public int Y;
        public uint MouseData;
        public uint Flags;
        public uint Time;
        public IntPtr ExtraInfo;
    }

    public MainWindow()
    {
        InitializeComponent();
        Loaded += OnLoaded;
        Closing += (_, _) =>
        {
            if (_mouseHook != IntPtr.Zero)
                UnhookWindowsHookEx(_mouseHook);
        };
    }

    private void InstallMouseHook()
    {
        const int WH_MOUSE_LL = 14;
        _mouseProc = MouseHookCallback;
        _mouseHook = SetWindowsHookEx(WH_MOUSE_LL, _mouseProc, GetModuleHandle(null), 0);
    }

    private IntPtr MouseHookCallback(int nCode, IntPtr wParam, IntPtr lParam)
    {
        const int WM_LBUTTONDOWN = 0x0201;
        const int WM_RBUTTONDOWN = 0x0204;
        if (nCode >= 0 && _expanded &&
            (wParam == WM_LBUTTONDOWN || wParam == WM_RBUTTONDOWN))
        {
            var info = Marshal.PtrToStructure<MouseHookStruct>(lParam);
            var dpi = VisualTreeHelper.GetDpi(this);
            var capsuleLeft = (Left + (Width - Capsule.Width) / 2) * dpi.DpiScaleX;
            var capsuleTop = (Top + Capsule.Margin.Top) * dpi.DpiScaleY;
            var capsuleRight = capsuleLeft + Capsule.Width * dpi.DpiScaleX;
            var capsuleBottom = capsuleTop + Capsule.Height * dpi.DpiScaleY;
            var inside = info.X >= capsuleLeft && info.X <= capsuleRight &&
                         info.Y >= capsuleTop && info.Y <= capsuleBottom;
            if (!inside)
                Dispatcher.BeginInvoke(() => SetExpanded(false));
        }
        return CallNextHookEx(_mouseHook, nCode, wParam, lParam);
    }

    private async void OnLoaded(object sender, RoutedEventArgs e)
    {
        Left = (SystemParameters.PrimaryScreenWidth - Width) / 2;
        Top = 0;
        InstallMouseHook();
        _systemMonitor.GetCpuPercent(); // 预热 CPU 采样

        var fastTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        fastTimer.Tick += async (_, _) => await RefreshFastAsync();
        fastTimer.Start();

        var slowTimer = new DispatcherTimer { Interval = TimeSpan.FromMinutes(15) };
        slowTimer.Tick += async (_, _) => await RefreshSlowAsync();
        slowTimer.Start();

        // 播放中的音符呼吸闪烁
        var pulse = new DoubleAnimation(0.45, 1.0, TimeSpan.FromMilliseconds(650))
        {
            AutoReverse = true,
            RepeatBehavior = RepeatBehavior.Forever,
            EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut },
        };
        MusicNoteText.BeginAnimation(OpacityProperty, pulse);

        await RefreshFastAsync();
        await RefreshSlowAsync();
    }

    private async Task RefreshFastAsync()
    {
        ClockText.Text = DateTime.Now.ToString("HH:mm");

        var cpu = _systemMonitor.GetCpuPercent();
        var (usedGb, totalGb, memPercent) = _systemMonitor.GetMemory();
        CpuText.Text = $"CPU {cpu:0}%";
        MemoryText.Text = $"内存 {usedGb:0.0}/{totalGb:0} GB ({memPercent:0}%)";

        _media = await _mediaService.GetCurrentAsync();
        if (_media is not null && !string.IsNullOrWhiteSpace(_media.Title))
        {
            var lyric = await _lyricService.GetCurrentLineAsync(
                _media.Title, _media.Artist, _media.Position);
            SongTitleText.Text = _media.Title;
            SongArtistText.Text = _media.Artist;
            LyricText.Text = lyric ?? "（暂无歌词）";
            MediaAppText.Text = _media.AppName;
            PlayPauseButton.Content = _media.IsPlaying ? "⏸" : "▶";
        }
        else
        {
            SongTitleText.Text = "暂无播放";
            SongArtistText.Text = "在 QQ音乐 / 网易云 / 酷狗 播放歌曲后自动显示";
            LyricText.Text = "";
            MediaAppText.Text = "";
            PlayPauseButton.Content = "▶";
        }

        // 收起胶囊右侧只用一个音符表明有音乐在播放
        MusicNoteText.Visibility = _media is { IsPlaying: true }
            ? Visibility.Visible
            : Visibility.Collapsed;
    }

    private async Task RefreshSlowAsync()
    {
        var weather = await _weatherService.GetAsync();
        if (weather is not null)
        {
            WeatherText.Text = $"{weather.City} {weather.TempC:0}°C {weather.Description}";
            WeatherSubText.Text = $"体感 {weather.FeelsLikeC:0}°C";
            WeatherIconText.Text = weather.Icon;
            WeatherCapsuleText.Text = $"{weather.TempC:0}°C {weather.Description}";
        }
        else
        {
            WeatherText.Text = "天气获取失败";
            WeatherSubText.Text = "";
        }

        var balance = await _aiBalanceService.GetDeepSeekBalanceTextAsync();
        AiBalanceText.Text = $"DeepSeek {balance}";
    }

    private void Capsule_MouseLeftButtonUp(object sender, MouseButtonEventArgs e)
    {
        SetExpanded(!_expanded);
    }

    private void SetExpanded(bool expanded)
    {
        if (_expanded == expanded) return;
        _expanded = expanded;

        _animFromW = Capsule.Width;
        _animFromH = Capsule.Height;
        _animFromR = Capsule.CornerRadius.TopLeft;
        _animFromTop = Capsule.Margin.Top;
        _animToW = _expanded ? ExpandedWidth : CollapsedWidth;
        _animToH = _expanded ? ExpandedHeight : CollapsedHeight;
        _animToR = _expanded ? ExpandedRadius : CollapsedRadius;
        // 展开时顶部微微上移，配合四周扩散的饱满感
        _animToTop = _expanded ? 8 : 12;

        if (_expanded)
            ExpandedPanel.Visibility = Visibility.Visible;

        if (!_animating)
        {
            _animating = true;
            CompositionTarget.Rendering += OnRenderingFrame;
        }
        _animClock.Restart();
    }

    private void OnRenderingFrame(object? sender, EventArgs e)
    {
        var t = Math.Min(1.0, _animClock.Elapsed.TotalMilliseconds / AnimDurationMs);
        // 弹性缓动：快速扩散、末端轻微回弹，模拟苹果灵动岛的物理感
        var p = EaseOutBack(t);

        Capsule.Width = Lerp(_animFromW, _animToW, p);
        Capsule.Height = Lerp(_animFromH, _animToH, p);
        var radius = Lerp(_animFromR, _animToR, p);
        Capsule.CornerRadius = new CornerRadius(radius);
        Capsule.Margin = new Thickness(0, Lerp(_animFromTop, _animToTop, p), 0, 0);

        // 展开内容同步淡入并从 0.94 缩放到 1，像从胶囊里长出来
        var contentP = Math.Clamp((t - 0.15) / 0.85, 0, 1);
        ExpandedPanel.Opacity = _expanded ? contentP : 1 - contentP;
        var scale = _expanded ? Lerp(0.94, 1.0, EaseOutCubic(contentP))
                              : Lerp(1.0, 0.94, EaseOutCubic(contentP));
        ExpandedScale.ScaleX = scale;
        ExpandedScale.ScaleY = scale;

        if (t >= 1.0)
        {
            CompositionTarget.Rendering -= OnRenderingFrame;
            _animating = false;
            Capsule.Width = _animToW;
            Capsule.Height = _animToH;
            Capsule.CornerRadius = new CornerRadius(_animToR);
            if (!_expanded)
                ExpandedPanel.Visibility = Visibility.Collapsed;
        }
    }

    private static double Lerp(double from, double to, double p) => from + (to - from) * p;

    private static double EaseOutCubic(double t) => 1 - Math.Pow(1 - t, 3);

    private static double EaseOutBack(double t)
    {
        const double c1 = 1.2; // 回弹强度，比标准值克制，避免夸张
        var c3 = c1 + 1;
        return 1 + c3 * Math.Pow(t - 1, 3) + c1 * Math.Pow(t - 1, 2);
    }

    private void Button_PreviewMouseLeftButtonUp(object sender, MouseButtonEventArgs e)
    {
        e.Handled = true;
    }

    private async void PlayPause_Click(object sender, RoutedEventArgs e)
    {
        await _mediaService.TogglePlayPauseAsync();
        await RefreshFastAsync();
    }

    private async void Next_Click(object sender, RoutedEventArgs e)
    {
        await _mediaService.NextAsync();
        await Task.Delay(400);
        await RefreshFastAsync();
    }

    private async void Previous_Click(object sender, RoutedEventArgs e)
    {
        await _mediaService.PreviousAsync();
        await Task.Delay(400);
        await RefreshFastAsync();
    }

    private void Exit_Click(object sender, RoutedEventArgs e)
    {
        Application.Current.Shutdown();
    }
}

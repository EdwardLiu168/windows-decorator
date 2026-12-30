using System.Windows;
using System.Windows.Input;
using System.Windows.Media.Animation;
using System.Windows.Threading;
using WindowsDecorator.Services;

namespace WindowsDecorator;

public partial class MainWindow : Window
{
    private const double CollapsedWidth = 340;
    private const double CollapsedHeight = 46;
    private const double ExpandedWidth = 560;
    private const double ExpandedHeight = 330;
    private const double TopMargin = 10;

    private readonly SystemMonitor _systemMonitor = new();
    private readonly WeatherService _weatherService = new();
    private readonly MediaService _mediaService = new();
    private readonly LyricService _lyricService = new();
    private readonly AiBalanceService _aiBalanceService = new();

    private bool _expanded;
    private MediaInfo? _media;

    public MainWindow()
    {
        InitializeComponent();
        Loaded += OnLoaded;
    }

    private async void OnLoaded(object sender, RoutedEventArgs e)
    {
        PositionWindow(CollapsedWidth);
        _systemMonitor.GetCpuPercent(); // 预热 CPU 采样

        var fastTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        fastTimer.Tick += async (_, _) => await RefreshFastAsync();
        fastTimer.Start();

        var slowTimer = new DispatcherTimer { Interval = TimeSpan.FromMinutes(15) };
        slowTimer.Tick += async (_, _) => await RefreshSlowAsync();
        slowTimer.Start();

        await RefreshFastAsync();
        await RefreshSlowAsync();
    }

    private void PositionWindow(double width)
    {
        Left = (SystemParameters.PrimaryScreenWidth - width) / 2;
        Top = TopMargin;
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
            CapsuleCenterText.Text = lyric ?? $"{_media.Title} - {_media.Artist}";
            SongTitleText.Text = _media.Title;
            SongArtistText.Text = _media.Artist;
            LyricText.Text = lyric ?? "（暂无歌词）";
            MediaAppText.Text = _media.AppName;
            PlayPauseButton.Content = _media.IsPlaying ? "⏸" : "▶";
        }
        else
        {
            CapsuleCenterText.Text = "Windows Decorator";
            SongTitleText.Text = "暂无播放";
            SongArtistText.Text = "在 QQ音乐 / 网易云 / 酷狗 播放歌曲后自动显示";
            LyricText.Text = "";
            MediaAppText.Text = "";
            PlayPauseButton.Content = "▶";
        }

        if (!_expanded)
            CapsuleRightText.Text = $"CPU {cpu:0}%";
        else
            CapsuleRightText.Text = "";
    }

    private async Task RefreshSlowAsync()
    {
        var weather = await _weatherService.GetAsync();
        if (weather is not null)
        {
            WeatherText.Text = $"{weather.City} {weather.TempC:0}°C {weather.Description}";
            WeatherSubText.Text = $"体感 {weather.FeelsLikeC:0}°C";
            if (_media is null)
                CapsuleCenterText.Text = $"{weather.City} {weather.TempC:0}°C {weather.Description}";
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
        _expanded = !_expanded;
        AnimateTo(_expanded ? ExpandedWidth : CollapsedWidth,
                  _expanded ? ExpandedHeight : CollapsedHeight);

        if (_expanded)
        {
            ExpandedPanel.Visibility = Visibility.Visible;
            var fadeIn = new DoubleAnimation(0, 1, TimeSpan.FromMilliseconds(280))
            {
                BeginTime = TimeSpan.FromMilliseconds(90),
            };
            ExpandedPanel.BeginAnimation(OpacityProperty, fadeIn);
            Capsule.CornerRadius = new CornerRadius(28);
        }
        else
        {
            var fadeOut = new DoubleAnimation(1, 0, TimeSpan.FromMilliseconds(120));
            fadeOut.Completed += (_, _) => ExpandedPanel.Visibility = Visibility.Collapsed;
            ExpandedPanel.BeginAnimation(OpacityProperty, fadeOut);
            Capsule.CornerRadius = new CornerRadius(23);
        }
    }

    /// <summary>顺滑的展开/收起动画：尺寸与位置一起缓动，保持顶部居中。</summary>
    private void AnimateTo(double targetWidth, double targetHeight)
    {
        var duration = TimeSpan.FromMilliseconds(340);
        var easing = new CubicEase { EasingMode = EasingMode.EaseOut };

        BeginAnimation(WidthProperty,
            new DoubleAnimation(Width, targetWidth, duration) { EasingFunction = easing });
        BeginAnimation(HeightProperty,
            new DoubleAnimation(Height, targetHeight, duration) { EasingFunction = easing });
        BeginAnimation(LeftProperty,
            new DoubleAnimation(Left, (SystemParameters.PrimaryScreenWidth - targetWidth) / 2, duration)
            { EasingFunction = easing });
    }

    private void Button_PreviewMouseLeftButtonUp(object sender, MouseButtonEventArgs e)
    {
        // 按钮点击不要触发胶囊展开/收起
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

using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Shapes;
using System.Windows.Media.Effects;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Windows.Media;
using WindowsDecorator.Services;

namespace WindowsDecorator;

public partial class MainWindow : Window
{
    private const double NormalWidth = 300;
    private const double LyricWidth = 470;
    private const double CollapsedHeight = 46;
    private const double ExpandedWidth = 520;
    private const double MainHeight = 335;
    private const double DetailHeight = 405;
    private const double CompactWidth = 110;
    private const double CompactHeight = 30;

    private readonly SystemMonitor _systemMonitor = new();
    private readonly WeatherService _weatherService = new();
    private readonly MediaService _mediaService = new();
    private readonly LyricService _lyricService = new();
    private readonly AiBalanceService _aiBalanceService = new();
    private readonly ProcessService _processService = new();
    private readonly SettingsService _settings = new();

    private bool _expanded;
    private string _page = "main";
    private MediaInfo? _media;
    private string? _currentLyric;
    private WeatherInfo? _weather;
    private int _displayMode; // 0 正常 1 紧凑(最大化) 2 隐藏(真全屏)
    private bool _lyricMode;
    private string _clockSongKey = "";
    private TimeSpan _clockBasePosition;
    private DateTime _clockBaseTime = DateTime.Now;
    private TimeSpan _lastReportedPosition = TimeSpan.FromSeconds(-999);

    // 逐帧动画
    private bool _animating;
    private double _fromW, _fromH, _fromR, _fromTop, _fromOpacity;
    private double _toW, _toH, _toR, _toTop, _toOpacity;
    private readonly Stopwatch _animClock = new();
    private double _animDuration = 460;
    private double _springX, _springV;
    private TimeSpan _lastFrameTime;

    public MainWindow()
    {
        InitializeComponent();
        Loaded += OnLoaded;
        Closing += (_, _) =>
        {
            if (_mouseHook != IntPtr.Zero) UnhookWindowsHookEx(_mouseHook);
        };
    }

    [System.Runtime.InteropServices.DllImport("user32.dll")]
    private static extern int SetWindowCompositionAttribute(IntPtr hwnd, ref AccentPolicyData data);
    [System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)]
    private struct AccentPolicy
    {
        public int AccentState; public int AccentFlags;
        public uint GradientColor; public int AnimationId;
    }
    [System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)]
    private struct AccentPolicyData
    {
        public int Attribute; public IntPtr Data; public int Size;
    }

    /// <summary>液态玻璃：DWM 亚克力模糊透出并放大感背景。</summary>
    private void EnableAcrylicBlur(bool enable = true)
    {
        try
        {
            var hwnd = new System.Windows.Interop.WindowInteropHelper(this).Handle;
            var accent = new AccentPolicy
            {
                AccentState = enable ? 4 : 0, // ACCENT_ENABLE_ACRYLICBLURBEHIND / DISABLED
                GradientColor = 0xB31A1A20, // ABGR，高 alpha 让四角模糊三角与胶囊同色
            };
            var size = System.Runtime.InteropServices.Marshal.SizeOf(accent);
            var ptr = System.Runtime.InteropServices.Marshal.AllocHGlobal(size);
            System.Runtime.InteropServices.Marshal.StructureToPtr(accent, ptr, false);
            var data = new AccentPolicyData { Attribute = 19, Data = ptr, Size = size };
            SetWindowCompositionAttribute(hwnd, ref data);
            System.Runtime.InteropServices.Marshal.FreeHGlobal(ptr);
        }
        catch { }
    }

    [System.Runtime.InteropServices.DllImport("user32.dll")]
    private static extern int SetWindowRgn(IntPtr hwnd, IntPtr region, bool redraw);
    [System.Runtime.InteropServices.DllImport("gdi32.dll")]
    private static extern IntPtr CreateRoundRectRgn(int left, int top, int right,
        int bottom, int widthEllipse, int heightEllipse);

    /// <summary>
    /// 系统级 GPU 背景：把窗口区域裁成胶囊形状，DWM 亚克力模糊只在胶囊内生效，
    /// 合成器全 GPU 完成，动画跟随显示器刷新率（240Hz 即 240 帧）。
    /// </summary>
    private void UpdateWindowRegion()
    {
        // 窗口固定尺寸不随动画缩放，避免每帧改窗口大小造成卡顿；
        // 亚克力已默认关闭，液态玻璃只用渐变+色散+高光，GPU 合成满帧。
    }


    private async void OnLoaded(object sender, RoutedEventArgs e)
    {
        Left = (SystemParameters.PrimaryScreenWidth - Width) / 2;
        Top = 0;
        EnableAcrylicBlur(false);
        Capsule.SizeChanged += (_, _) => UpdateWindowRegion();
        Dispatcher.BeginInvoke(new Action(UpdateWindowRegion),
            System.Windows.Threading.DispatcherPriority.Loaded);
        InstallMouseHook();
        DeepSeekCardIcon.Source = IconFromBase64(IconAssets.Deepseek);
        DeepSeekPageIcon.Source = IconFromBase64(IconAssets.Deepseek);
        ApplySettingsToUi();
        // RGB 滑杆事件在界面完全加载后才挂，避免初始化时触发崩溃；初始黑色
        RedSlider.ValueChanged += RgbSlider_Changed;
        GreenSlider.ValueChanged += RgbSlider_Changed;
        BlueSlider.ValueChanged += RgbSlider_Changed;
        _systemMonitor.GetCpuPercent();

        var pulse = new DoubleAnimation(0.45, 1.0, TimeSpan.FromMilliseconds(650))
        {
            AutoReverse = true,
            RepeatBehavior = RepeatBehavior.Forever,
            EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut },
        };
        MusicNoteText.BeginAnimation(OpacityProperty, pulse);

        var fast = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        fast.Tick += async (_, _) => await RefreshFastAsync();
        fast.Start();

        var slow = new DispatcherTimer { Interval = TimeSpan.FromMinutes(15) };
        slow.Tick += async (_, _) => await RefreshSlowAsync();
        slow.Start();

        var lyricTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(250) };
        lyricTimer.Tick += async (_, _) =>
        {
            if (_media is not { IsPlaying: true }) return;
            var pos = _clockBasePosition + (DateTime.Now - _clockBaseTime);
            _currentLyric = await _lyricService.GetCurrentLineAsync(
                _media.Title, _media.Artist, pos);
            if (_currentLyric is not null)
            {
                LyricText.Text = _currentLyric;
                if (!_expanded && _lyricMode) CapsuleLyricText.Text = _currentLyric;
            }
            if (!_draggingProgress && _media.Duration.TotalSeconds > 0 &&
                ProgressTrack.ActualWidth > 0)
            {
                ProgressFill.Width = ProgressTrack.ActualWidth *
                    Math.Clamp(pos.TotalSeconds / _media.Duration.TotalSeconds, 0, 1);
                PositionText.Text = pos.ToString(@"mm\:ss");
            }
        };
        lyricTimer.Start();

        var modeTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(150) };
        modeTimer.Tick += (_, _) => { CheckDisplayMode(); CheckHoverSummon(); };
        modeTimer.Start();


        var resourceTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(2) };
        resourceTimer.Tick += (_, _) =>
        {
            if (_expanded && _page == "resource") RefreshResourcePage();
        };
        resourceTimer.Start();

        EventManager.RegisterClassHandler(typeof(Button),
            UIElement.PreviewMouseLeftButtonDownEvent,
            new MouseButtonEventHandler((sender, _) => PressScale((UIElement)sender, 0.88)));
        EventManager.RegisterClassHandler(typeof(Button),
            UIElement.PreviewMouseLeftButtonUpEvent,
            new MouseButtonEventHandler((sender, _) => PressScale((UIElement)sender, 1)));
        EventManager.RegisterClassHandler(typeof(Border),
            UIElement.PreviewMouseLeftButtonDownEvent,
            new MouseButtonEventHandler((sender, _) =>
            {
                if (sender is Border { Cursor: not null } b && b.Cursor == Cursors.Hand)
                    PressScale(b, 0.97);
            }));
        EventManager.RegisterClassHandler(typeof(Border),
            UIElement.PreviewMouseLeftButtonUpEvent,
            new MouseButtonEventHandler((sender, _) =>
            {
                if (sender is Border b && b.Cursor == Cursors.Hand) PressScale(b, 1);
            }));

        await RefreshFastAsync();
        await RefreshSlowAsync();
    }

    // ---------- 设置 ----------
    private void ApplySettingsToUi()
    {
        var s = _settings.Settings;
        CoverSideRadio.IsChecked = s.CoverMode == "side";
        CoverBgRadio.IsChecked = s.CoverMode == "background";
        LyricOnIslandCheck.IsChecked = s.LyricOnIsland;
        AutoStartCheck.IsChecked = IsAutoStartEnabled();
        OpacitySlider.Value = s.IslandOpacity;
        LiquidGlassCheck.IsChecked = s.LiquidGlass;
        AlbumColorCheck.IsChecked = s.AlbumColor;
        CustomColorBox.Text = s.IslandColor;
        ApplyIslandColor(s.IslandColor, s.IslandOpacity);
        BuildColorPresets();
        UpdateCoverMode();
    }

    private void ApplyIslandColor(string hex, double opacity)
    {
        try
        {
            var color = (Color)ColorConverter.ConvertFromString(hex);
            color.A = (byte)(opacity * 255);
            Capsule.Background = !_settings.Settings.LiquidGlass
                ? new SolidColorBrush(Color.FromArgb(
                    (byte)(255 * opacity), color.R, color.G, color.B))
                : new LinearGradientBrush(
                new GradientStopCollection
                {
                    new(Color.FromArgb(0x66, 255, 255, 255), 0),
                    new(Color.FromArgb((byte)(0x80 * opacity + 0x40), color.R, color.G, color.B), 0.45),
                    new(Color.FromArgb((byte)(0x90 * opacity + 0x50), color.R, color.G, color.B), 1),
                }, new Point(0, 0), new Point(0, 1));
        }
        catch { }
    }

    private void BuildColorPresets()
    {
        string[] presets = { "#1A1A20", "#0F172A", "#1E3A5F", "#3B1F4E", "#4A1942",
                             "#123332", "#3D2C1E", "#5C1A1A", "#264653", "#5A189A" };
        ColorPresetsPanel.Children.Clear();
        foreach (var hex in presets)
        {
            var btn = new Button
            {
                Width = 30, Height = 30, Margin = new Thickness(0, 0, 8, 0),
                Background = new SolidColorBrush((Color)ColorConverter.ConvertFromString(hex)),
                BorderBrush = new SolidColorBrush(Color.FromArgb(80, 255, 255, 255)),
                BorderThickness = new Thickness(1), Cursor = Cursors.Hand, Tag = hex,
            };
            btn.Template = CircleTemplate();
            btn.Click += (_, _) =>
            {
                _settings.Settings.IslandColor = hex;
                CustomColorBox.Text = hex;
                ApplyIslandColor(hex, _settings.Settings.IslandOpacity);
                _settings.Save();
            };
            ColorPresetsPanel.Children.Add(btn);
        }
    }

    private static ControlTemplate CircleTemplate()
    {
        var template = new ControlTemplate(typeof(Button));
        var ellipse = new FrameworkElementFactory(typeof(System.Windows.Shapes.Ellipse));
        ellipse.SetBinding(System.Windows.Shapes.Shape.FillProperty,
            new System.Windows.Data.Binding("Background") { RelativeSource = System.Windows.Data.RelativeSource.TemplatedParent });
        ellipse.SetBinding(System.Windows.Shapes.Shape.StrokeProperty,
            new System.Windows.Data.Binding("BorderBrush") { RelativeSource = System.Windows.Data.RelativeSource.TemplatedParent });
        ellipse.SetValue(System.Windows.Shapes.Shape.StrokeThicknessProperty, 1.0);
        template.VisualTree = ellipse;
        return template;
    }

    private void CoverMode_Checked(object sender, RoutedEventArgs e)
    {
        if (!IsLoaded) return;
        _settings.Settings.CoverMode = CoverBgRadio.IsChecked == true ? "background" : "side";
        _settings.Save();
        UpdateCoverMode();
    }

    private void UpdateCoverMode()
    {
        var bg = _settings.Settings.CoverMode == "background";
        CoverBackground.Visibility = bg && CoverBackground.Source is not null
            ? Visibility.Visible : Visibility.Collapsed;
    }

    private void LyricOnIsland_Changed(object sender, RoutedEventArgs e)
    {
        if (!IsLoaded) return;
        _settings.Settings.LyricOnIsland = LyricOnIslandCheck.IsChecked == true;
        _settings.Save();
        UpdateCapsuleLayout();
    }

    private static bool IsAutoStartEnabled()
    {
        try
        {
            using var key = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(
                @"Software\Microsoft\Windows\CurrentVersion\Run");
            return key?.GetValue("WindowsDecorator") is not null;
        }
        catch { return false; }
    }

    private void AutoStart_Changed(object sender, RoutedEventArgs e)
    {
        if (!IsLoaded) return;
        try
        {
            using var key = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(
                @"Software\Microsoft\Windows\CurrentVersion\Run", writable: true);
            if (AutoStartCheck.IsChecked == true)
                key?.SetValue("WindowsDecorator",
                    $"\"{Environment.ProcessPath}\"");
            else
                key?.DeleteValue("WindowsDecorator", throwOnMissingValue: false);
        }
        catch { }
    }

    private bool _rgbUpdating;
    private void RgbSlider_Changed(object sender, RoutedPropertyChangedEventArgs<double> e)
    {
        if (_rgbUpdating || RedSlider is null || GreenSlider is null ||
            BlueSlider is null || ColorPreview is null || CustomColorBox is null ||
            _settings is null) return;
        var color = Color.FromRgb((byte)RedSlider.Value, (byte)GreenSlider.Value,
            (byte)BlueSlider.Value);
        var hex = $"#{color.R:X2}{color.G:X2}{color.B:X2}";
        ColorPreview.Background = new SolidColorBrush(color);
        CustomColorBox.Text = hex;
        _settings.Settings.IslandColor = hex;
        ApplyIslandColor(hex, _settings.Settings.IslandOpacity);
        _settings.Save();
    }

    private void AlbumColor_Changed(object sender, RoutedEventArgs e)
    {
        if (_settings is null || AlbumColorCheck is null) return;
        _settings.Settings.AlbumColor = AlbumColorCheck.IsChecked == true;
        _settings.Save();
        if (!_settings.Settings.AlbumColor)
        {
            ApplyIslandColor(_settings.Settings.IslandColor,
                _settings.Settings.IslandOpacity);
            LyricText.Foreground = Brush("#7DD3FC");
            CapsuleLyricText.Foreground = Brush("#7DD3FC");
        }
        else if (_media?.CoverBytes is not null)
        {
            ApplyAlbumColor(_media.CoverBytes);
        }
    }

    /// <summary>从专辑封面提取主色，应用到岛背景与歌词颜色。</summary>
    private void ApplyAlbumColor(byte[] coverBytes)
    {
        try
        {
            var image = new BitmapImage();
            using var ms = new MemoryStream(coverBytes);
            image.BeginInit();
            image.CacheOption = BitmapCacheOption.OnLoad;
            image.DecodePixelWidth = 32;
            image.DecodePixelHeight = 32;
            image.StreamSource = ms;
            image.EndInit();
            var converted = new FormatConvertedBitmap(image, PixelFormats.Bgra32, null, 0);
            var pixels = new byte[32 * 32 * 4];
            converted.CopyPixels(pixels, 32 * 4, 0);
            long r = 0, g = 0, b = 0, count = 0;
            for (var i = 0; i < pixels.Length; i += 4)
            {
                var bb = pixels[i]; var gg = pixels[i + 1]; var rr = pixels[i + 2];
                var max = Math.Max(rr, Math.Max(gg, bb));
                var min = Math.Min(rr, Math.Min(gg, bb));
                if (max - min < 30) continue; // 跳过灰白黑，取彩色像素
                r += rr; g += gg; b += bb; count++;
            }
            if (count == 0) return;
            var baseColor = Color.FromRgb((byte)(r / count), (byte)(g / count), (byte)(b / count));
            // 岛背景：主色压暗做 tint
            var dark = Color.FromRgb((byte)(baseColor.R * 0.45),
                (byte)(baseColor.G * 0.45), (byte)(baseColor.B * 0.45));
            TransitionIslandColor(dark);
            // 歌词：主色提亮保证可读
            var bright = Color.FromRgb(
                (byte)Math.Min(255, baseColor.R * 1.4 + 60),
                (byte)Math.Min(255, baseColor.G * 1.4 + 60),
                (byte)Math.Min(255, baseColor.B * 1.4 + 60));
            LyricText.Foreground = new SolidColorBrush(bright);
            CapsuleLyricText.Foreground = new SolidColorBrush(bright);
        }
        catch { }
    }

    private Color _currentIslandColor = Color.FromRgb(26, 26, 32);
    private DispatcherTimer? _colorTimer;

    private void ApplyIslandColorValue(Color dark)
    {
        _currentIslandColor = dark;
        Capsule.Background = !_settings.Settings.LiquidGlass
            ? new SolidColorBrush(Color.FromArgb((byte)(255 * _settings.Settings.IslandOpacity), dark.R, dark.G, dark.B))
            : new LinearGradientBrush(
                new GradientStopCollection
                {
                    new(Color.FromArgb(0x66, 255, 255, 255), 0),
                    new(Color.FromArgb((byte)(0xCC * _settings.Settings.IslandOpacity), dark.R, dark.G, dark.B), 0.45),
                    new(Color.FromArgb((byte)(0xE0 * _settings.Settings.IslandOpacity), dark.R, dark.G, dark.B), 1),
                }, new Point(0, 0), new Point(0, 1));
    }

    private void TransitionIslandColor(Color target)
    {
        var from = _currentIslandColor;
        var start = DateTime.Now;
        _colorTimer?.Stop();
        _colorTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(16) };
        _colorTimer.Tick += (_, _) =>
        {
            var t = Math.Min(1, (DateTime.Now - start).TotalMilliseconds / 700);
            var e = 1 - Math.Pow(1 - t, 3);
            ApplyIslandColorValue(Color.FromRgb(
                (byte)(from.R + (target.R - from.R) * e),
                (byte)(from.G + (target.G - from.G) * e),
                (byte)(from.B + (target.B - from.B) * e)));
            if (t >= 1) _colorTimer?.Stop();
        };
        _colorTimer.Start();
    }

    private void LiquidGlass_Changed(object sender, RoutedEventArgs e)
    {
        if (_settings is null || LiquidGlassCheck is null) return;
        _settings.Settings.LiquidGlass = LiquidGlassCheck.IsChecked == true;
        EnableAcrylicBlur(false);
        UpdateWindowRegion();
        if (_settings.Settings.AlbumColor && _media?.CoverBytes is not null)
            ApplyAlbumColor(_media.CoverBytes);
        else
            ApplyIslandColor(_settings.Settings.IslandColor,
                _settings.Settings.IslandOpacity);
        _settings.Save();
    }

    private void ApplyColor_Click(object sender, RoutedEventArgs e)
    {
        var hex = CustomColorBox.Text.Trim();
        if (!hex.StartsWith('#')) hex = "#" + hex;
        try
        {
            _ = (Color)ColorConverter.ConvertFromString(hex);
            _settings.Settings.IslandColor = hex;
            ApplyIslandColor(hex, _settings.Settings.IslandOpacity);
            _settings.Save();
        }
        catch { CustomColorBox.Text = _settings.Settings.IslandColor; }
    }

    private void OpacitySlider_Changed(object sender, RoutedPropertyChangedEventArgs<double> e)
    {
        if (!IsLoaded) return;
        _settings.Settings.IslandOpacity = e.NewValue;
        if (_settings.Settings.AlbumColor && _media?.CoverBytes is not null)
            ApplyAlbumColor(_media.CoverBytes);
        else
            ApplyIslandColor(_settings.Settings.IslandColor, e.NewValue);
        _settings.Save();
    }

    // ---------- 刷新 ----------
    private async Task RefreshFastAsync()
    {
        ClockText.Text = DateTime.Now.ToString("HH:mm");
        var cpu = _systemMonitor.GetCpuPercent();
        var (usedGb, totalGb, memPercent) = _systemMonitor.GetMemory();
        CpuText.Text = $"CPU {cpu:0}%";
        MemoryText.Text = $"内存 {usedGb:0.0}/{totalGb:0} GB ({memPercent:0}%)";

        var freshMedia = await _mediaService.GetCurrentAsync();
        if (freshMedia is not null && !string.IsNullOrWhiteSpace(freshMedia.Title))
            _media = freshMedia;
        else if (_media is not null)
            _media = _media with { IsPlaying = false }; // 暂停后保留歌曲信息，不消失
        if (_media is not null && !string.IsNullOrWhiteSpace(_media.Title))
        {
            // 本地播放时钟：QQ音乐等 App 的时间线常常不实时更新，
            // 用本地时钟推算进度，App 报告进度跳变时再校准，保证歌词逐行切换
            var songKey = _media.Title + "|" + _media.Artist;
            var estimated = _clockBasePosition + (DateTime.Now - _clockBaseTime);
            // 只有 App 报告的进度真的跳变（拖动/切歌）才校准；
            // 若 App 进度冻结不动，绝不把本地时钟拉回去，否则歌词永远卡住
            var reportedPosition = _media.Position;
            var reportedJumped =
                Math.Abs((reportedPosition - _lastReportedPosition).TotalSeconds) > 1.5;
            if (songKey != _clockSongKey || !_media.IsPlaying ||
                (reportedJumped &&
                 Math.Abs((reportedPosition - estimated).TotalSeconds) > 3))
            {
                _clockSongKey = songKey;
                _clockBasePosition = reportedPosition;
                _clockBaseTime = DateTime.Now;
                estimated = reportedPosition;
            }
            _lastReportedPosition = reportedPosition;
            var displayPosition = _media.IsPlaying ? estimated : reportedPosition;
            _media = _media with { Position = displayPosition };
            _currentLyric = await _lyricService.GetCurrentLineAsync(
                _media.Title, _media.Artist, displayPosition);
            SongTitleText.Text = _media.Title;
            SongArtistText.Text = _media.Artist;
            LyricText.Text = _currentLyric ?? "（暂无歌词）";
            MediaAppText.Text = _media.AppName;
            if (_lastPlaying != _media.IsPlaying)
            {
                _lastPlaying = _media.IsPlaying;
                PauseIcon.Visibility = _media.IsPlaying ? Visibility.Visible : Visibility.Collapsed;
                PlayIcon.Visibility = _media.IsPlaying ? Visibility.Collapsed : Visibility.Visible;
                var icon = _media.IsPlaying ? (UIElement)PauseIcon : PlayIcon;
                icon.RenderTransformOrigin = new Point(0.5, 0.5);
                var scale = new ScaleTransform(0.6, 0.6);
                icon.RenderTransform = scale;
                scale.BeginAnimation(ScaleTransform.ScaleXProperty,
                    new DoubleAnimation(1, TimeSpan.FromMilliseconds(220))
                    { EasingFunction = new BackEase { EasingMode = EasingMode.EaseOut, Amplitude = 0.4 } });
                scale.BeginAnimation(ScaleTransform.ScaleYProperty,
                    new DoubleAnimation(1, TimeSpan.FromMilliseconds(220))
                    { EasingFunction = new BackEase { EasingMode = EasingMode.EaseOut, Amplitude = 0.4 } });
                icon.BeginAnimation(OpacityProperty,
                    new DoubleAnimation(0, 1, TimeSpan.FromMilliseconds(180)));
            }
            ShuffleButton.Foreground = Brush(_media.Shuffle == true ? "#4ADE80" : "#99FFFFFF");
            RepeatButton.Foreground = Brush(
                _media.RepeatMode is MediaPlaybackAutoRepeatMode.List
                    or MediaPlaybackAutoRepeatMode.Track ? "#4ADE80" : "#99FFFFFF");
            RepeatButton.Content = _media.RepeatMode == MediaPlaybackAutoRepeatMode.Track
                ? "" : "";
            UpdateCover(_media);
            UpdateAppBadge(_media.AppName);
            PositionText.Text = _media.Position.ToString(@"mm\:ss");
            DurationText.Text = _media.Duration.ToString(@"mm\:ss");
            if (!_draggingProgress && _media.Duration.TotalSeconds > 0 && ProgressTrack.ActualWidth > 0)
                ProgressFill.Width = ProgressTrack.ActualWidth *
                    Math.Clamp(_media.Position.TotalSeconds / _media.Duration.TotalSeconds, 0, 1);
            var liked = _settings.Settings.LikedSongs.Contains(_media.Title + "|" + _media.Artist);
            LikeIcon.Fill = Brush(liked ? "#FB7185" : "Transparent");
            LikeIcon.Stroke = Brush(liked ? "#FB7185" : "#FFFFFF");
            LyricToggleButton.Foreground = Brush(
                _settings.Settings.LyricOnIsland ? "#4ADE80" : "#FFFFFF");
        }
        else
        {
            _currentLyric = null;
            SongTitleText.Text = "暂无播放";
            SongArtistText.Text = "在 QQ音乐 / 网易云 / 酷狗 播放歌曲后自动显示";
            LyricText.Text = "";
            MediaAppText.Text = "";
            PauseIcon.Visibility = Visibility.Collapsed;
            PlayIcon.Visibility = Visibility.Visible;
            AppBadge.Visibility = Visibility.Collapsed;
        }

        MusicNoteText.Visibility = _media is { IsPlaying: true } && _displayMode == 0
            ? Visibility.Visible : Visibility.Collapsed;
        UpdateCapsuleLayout();
    }

    private string _coverCacheKey = "";
    private int _coverHash;
    private void UpdateCover(MediaInfo media)
    {
        if (media.CoverBytes is null) return;
        var key = media.Title + "|" + media.Artist;
        var hash = media.CoverBytes.Length;
        if (key == _coverCacheKey && hash == _coverHash &&
            CoverImage.Source is not null) return;
        _coverCacheKey = key;
        _coverHash = hash;
        try
        {
            var image = new BitmapImage();
            using var ms = new MemoryStream(media.CoverBytes);
            image.BeginInit();
            image.CacheOption = BitmapCacheOption.OnLoad;
            image.StreamSource = ms;
            image.EndInit();
            image.Freeze();
            CoverImage.Source = image;
            CoverBackground.Source = image;
            if (_settings.Settings.AlbumColor) ApplyAlbumColor(media.CoverBytes);
            UpdateCoverMode();
        }
        catch { }
    }

    private void UpdateAppBadge(string appName)
    {
        var asset = appName switch
        {
            "QQ音乐" => "qqmusic.png",
            "网易云音乐" => "netease.png",
            "酷狗音乐" => "kugou.png",
            _ => null,
        };
        if (asset is null) { AppBadge.Visibility = Visibility.Collapsed; return; }
        if (AppBadge.Tag as string != asset)
        {
            AppBadge.Tag = asset;
            AppBadge.Source = IconFromBase64(asset switch
        {
            "qqmusic.png" => IconAssets.Qqmusic,
            "netease.png" => IconAssets.Netease,
            _ => IconAssets.Kugou,
            });
        }
        AppBadge.Visibility = Visibility.Visible;
    }

    private async Task RefreshSlowAsync()
    {
        _weather = await _weatherService.GetAsync();
        if (_weather is not null)
        {
            WeatherText.Text = $"{_weather.City} {_weather.TempC:0}°C {_weather.Description}";
            WeatherSubText.Text = $"体感 {_weather.FeelsLikeC:0}°C · 湿度 {_weather.Humidity}%";
            WeatherIconText.Text = _weather.Icon;
            WeatherIconText.Foreground = Brush(_weather.IconColor);
            WeatherCapsuleText.Text = $"{_weather.TempC:0}°C {_weather.Description}";
            FillWeatherPage();
        }
        await RefreshAiAsync();
    }

    private async Task RefreshAiAsync()
    {
        var key = _settings.GetDeepSeekKey();
        if (key is null)
        {
            AiBalanceText.Text = "未配置";
            AiBigBalanceText.Text = "未配置";
            AiConsumeText.Text = "在下方输入 API Key 后即可查看余额";
            return;
        }
        var result = await _aiBalanceService.GetDeepSeekAsync(key);
        if (result is null)
        {
            AiBalanceText.Text = "查询失败";
            AiBigBalanceText.Text = "查询失败";
            AiConsumeText.Text = "Key 可能无效或网络不通，检查后重试";
            return;
        }
        var (balance, currency) = result.Value;
        _settings.RecordBalance(balance);
        var symbol = currency == "CNY" ? "¥" : currency + " ";
        AiBalanceText.Text = $"{symbol}{balance:0.00}";
        AiBigBalanceText.Text = $"{symbol}{balance:0.00}";
        var history = _settings.Settings.BalanceHistory;
        if (history.Count >= 2)
        {
            var consumed = history[0].Balance - balance;
            AiConsumeText.Text = consumed > 0
                ? $"自 {history[0].Time:MM-dd} 记录以来已消耗 {symbol}{consumed:0.00}"
                : "余额暂无变化";
        }
        else
        {
            AiConsumeText.Text = "已记录当前余额，之后会在这里显示消耗走势";
        }
        FillBalanceChart();
    }

    private void FillBalanceChart()
    {
        BalanceChartPanel.Children.Clear();
        var history = _settings.Settings.BalanceHistory.TakeLast(24).ToList();
        if (history.Count == 0) return;
        var max = history.Max(h => h.Balance);
        var min = history.Min(h => h.Balance);
        foreach (var sample in history)
        {
            var ratio = max > min ? (sample.Balance - min) / (max - min) : 1;
            BalanceChartPanel.Children.Add(new Border
            {
                Width = 12,
                Height = 10 + ratio * 50,
                Margin = new Thickness(0, 0, 5, 0),
                CornerRadius = new CornerRadius(3),
                Background = Brush("#4D6BFE"),
                VerticalAlignment = VerticalAlignment.Bottom,
                ToolTip = $"{sample.Time:MM-dd HH:mm} ¥{sample.Balance:0.00}",
            });
        }
    }

    private void FillWeatherPage()
    {
        if (_weather is null) return;
        WeatherBigIcon.Text = _weather.Icon;
        WeatherBigIcon.Foreground = Brush(_weather.IconColor);
        WeatherBigText.Text = $"{_weather.TempC:0}°C {_weather.Description}";
        WeatherDetailText.Text =
            $"{_weather.City} · 体感 {_weather.FeelsLikeC:0}°C · 湿度 {_weather.Humidity}% · " +
            $"{_weather.WindDirection} {_weather.WindKmh:0} km/h";

        HourlyPanel.Children.Clear();
        foreach (var h in _weather.Hourly)
        {
            var panel = new StackPanel { Width = 52 };
            panel.Children.Add(Centered(h.Time, "#99FFFFFF", 11));
            panel.Children.Add(Centered(h.Icon, h.IconColor, 20));
            panel.Children.Add(Centered($"{h.TempC:0}°", "White", 13));
            HourlyPanel.Children.Add(new Border
            {
                Background = Brush("#1AFFFFFF"), CornerRadius = new CornerRadius(12),
                Padding = new Thickness(0, 8, 0, 8), Margin = new Thickness(0, 0, 6, 0),
                Child = panel,
            });
        }

        DailyPanel.Children.Clear();
        foreach (var d in _weather.Daily)
        {
            var grid = new Grid { Margin = new Thickness(0, 4, 0, 4) };
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(60) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(36) });
            grid.ColumnDefinitions.Add(new ColumnDefinition());
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            grid.Children.Add(Cell(d.Day, "White", 13, 0));
            grid.Children.Add(Cell(d.Icon, d.IconColor, 16, 1));
            grid.Children.Add(Cell(d.Description, "#99FFFFFF", 12, 2));
            var range = new Grid { Width = 150, VerticalAlignment = VerticalAlignment.Center };
            range.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(34) });
            range.ColumnDefinitions.Add(new ColumnDefinition());
            range.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(34) });
            range.Children.Add(Cell($"{d.MinC:0}°", "#99FFFFFF", 12, 0));
            var track = new Border
            {
                Height = 5, CornerRadius = new CornerRadius(2.5),
                Background = Brush("#26FFFFFF"), VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(4, 0, 4, 0),
            };
            Grid.SetColumn(track, 1);
            range.Children.Add(track);
            var fill = new Border
            {
                Height = 5, CornerRadius = new CornerRadius(2.5),
                Background = new LinearGradientBrush(
                    (Color)ColorConverter.ConvertFromString("#38BDF8"),
                    (Color)ColorConverter.ConvertFromString("#FBBF24"), 0),
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(4, 0, 4, 0),
                HorizontalAlignment = HorizontalAlignment.Stretch,
            };
            Grid.SetColumn(fill, 1);
            range.Children.Add(fill);
            range.Children.Add(Cell($"{d.MaxC:0}°", "White", 12, 2));
            Grid.SetColumn(range, 3);
            grid.Children.Add(range);
            DailyPanel.Children.Add(grid);
        }
    }

    private readonly Dictionary<string, Queue<double>> _history = new();
    private void PushHistory(string key, double value)
    {
        if (!_history.TryGetValue(key, out var q)) _history[key] = q = new Queue<double>();
        q.Enqueue(value);
        while (q.Count > 40) q.Dequeue();
    }

    private UIElement UsageCard(string name, string value, string colorHex, string key)
    {
        var card = new Border
        {
            Background = Brush("#1AFFFFFF"), CornerRadius = new CornerRadius(12),
            Width = 96, Margin = new Thickness(0, 0, 6, 0), Padding = new Thickness(10, 8, 10, 6),
        };
        var stack = new StackPanel();
        var head = new Grid();
        head.ColumnDefinitions.Add(new ColumnDefinition());
        head.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        head.Children.Add(Cell(name, "#CCFFFFFF", 12, 0));
        head.Children.Add(Cell(value, "White", 13, 1));
        stack.Children.Add(head);
        var canvas = new Canvas { Height = 34, Margin = new Thickness(0, 6, 0, 0) };
        if (_history.TryGetValue(key, out var q) && q.Count > 1)
        {
            var values = q.ToArray();
            var max = Math.Max(1, values.Max());
            var points = new PointCollection();
            for (var i = 0; i < values.Length; i++)
                points.Add(new Point(i * 76.0 / 39, 32 - values[i] / max * 30));
            canvas.Children.Add(new Polyline
            {
                Points = points, Stroke = Brush(colorHex), StrokeThickness = 2,
                StrokeLineJoin = PenLineJoin.Round,
            });
            var area = new PointCollection(points)
            {
                new Point(points[^1].X, 34), new Point(0, 34),
            };
            canvas.Children.Insert(0, new Polygon
            {
                Points = area, Fill = Brush(colorHex), Opacity = 0.18,
            });
        }
        stack.Children.Add(canvas);
        card.Child = stack;
        return card;
    }

    private void RefreshResourcePage()
    {
        var cpu = _systemMonitor.GetCpuPercent();
        var (usedGb, totalGb, memPercent) = _systemMonitor.GetMemory();
        var gpu = _processService.GetGpuPercent();
        var (diskUsed, diskTotal, diskPercent) = _processService.GetStorage();

        PushHistory("cpu", cpu); PushHistory("ram", memPercent);
        PushHistory("gpu", Math.Max(0, gpu)); PushHistory("disk", diskPercent);
        UsageBarsPanel.Children.Clear();
        UsageBarsPanel.Children.Add(UsageCard("CPU", $"{cpu:0}%", "#38BDF8", "cpu"));
        UsageBarsPanel.Children.Add(UsageCard("RAM", $"{memPercent:0}%", "#A78BFA", "ram"));
        UsageBarsPanel.Children.Add(UsageCard("GPU", gpu < 0 ? "—" : $"{gpu:0}%", "#4ADE80", "gpu"));
        UsageBarsPanel.Children.Add(UsageCard("存储", $"{diskPercent:0}%", "#FBBF24", "disk"));

        TopProcessesPanel.Children.Clear();
        foreach (var p in _processService.TopByMemory())
        {
            var grid = new Grid { Margin = new Thickness(0, 3, 0, 3) };
            grid.ColumnDefinitions.Add(new ColumnDefinition());
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            grid.Children.Add(Cell(p.Name, "White", 13, 0));
            grid.Children.Add(Cell(p.MemoryMb >= 1024
                ? $"{p.MemoryMb / 1024:0.00} GB" : $"{p.MemoryMb:0} MB", "#99FFFFFF", 12, 1));
            TopProcessesPanel.Children.Add(grid);
        }
    }

    private static Grid UsageBar(string label, double percent, string value, string color)
    {
        var grid = new Grid { Margin = new Thickness(0, 5, 0, 5) };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(64) });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(150) });
        grid.Children.Add(Cell(label, "White", 13, 0));

        var track = new Border
        {
            Height = 10, CornerRadius = new CornerRadius(5),
            Background = Brush("#2EFFFFFF"), VerticalAlignment = VerticalAlignment.Center,
        };
        var fill = new Border
        {
            Height = 10, CornerRadius = new CornerRadius(5), Background = Brush(color),
            HorizontalAlignment = HorizontalAlignment.Left,
            Width = Math.Clamp(percent, 0, 100) / 100.0 * 260,
        };
        var barGrid = new Grid();
        barGrid.Children.Add(track);
        barGrid.Children.Add(fill);
        Grid.SetColumn(barGrid, 1);
        grid.Children.Add(barGrid);
        grid.Children.Add(Cell(value, "#99FFFFFF", 12, 2));
        return grid;
    }

    private static TextBlock Centered(string text, string color, double size) => new()
    {
        Text = text, Foreground = Brush(color), FontSize = size,
        HorizontalAlignment = HorizontalAlignment.Center,
        Margin = new Thickness(0, 2, 0, 2),
    };

    private static TextBlock Cell(string text, string color, double size, int column)
    {
        var tb = new TextBlock
        {
            Text = text, Foreground = Brush(color), FontSize = size,
            VerticalAlignment = VerticalAlignment.Center,
            TextTrimming = TextTrimming.CharacterEllipsis,
        };
        Grid.SetColumn(tb, column);
        return tb;
    }

    private static BitmapImage IconFromBase64(string base64)
    {
        var image = new BitmapImage();
        using var ms = new MemoryStream(Convert.FromBase64String(base64));
        image.BeginInit();
        image.CacheOption = BitmapCacheOption.OnLoad;
        image.StreamSource = ms;
        image.EndInit();
        image.Freeze();
        return image;
    }

    private static SolidColorBrush Brush(string hex) =>
        new((Color)ColorConverter.ConvertFromString(hex));

    // ---------- 页面导航 ----------
    private void ShowPage(string page)
    {
        _page = page;
        MainPage.Visibility = page == "main" ? Visibility.Visible : Visibility.Collapsed;
        WeatherPage.Visibility = page == "weather" ? Visibility.Visible : Visibility.Collapsed;
        ResourcePage.Visibility = page == "resource" ? Visibility.Visible : Visibility.Collapsed;
        AiPage.Visibility = page == "ai" ? Visibility.Visible : Visibility.Collapsed;
        SettingsPage.Visibility = page == "settings" ? Visibility.Visible : Visibility.Collapsed;
        BackButton.Visibility = page == "main" ? Visibility.Collapsed : Visibility.Visible;
        UpdateClockPlacement();
        // 子页面时隐藏左上角天气，给返回箭头让位，避免重叠冲突
        WeatherIconText.Visibility = page == "main" && _displayMode == 0
            ? Visibility.Visible : Visibility.Collapsed;
        WeatherCapsuleText.Visibility = page == "main" && _displayMode == 0 && !_lyricMode
            ? Visibility.Visible : Visibility.Collapsed;
        SettingsButton.Visibility = page == "main" && _expanded ? Visibility.Visible : Visibility.Collapsed;
        if (page == "resource") RefreshResourcePage();
        if (_expanded)
            AnimateTo(ExpandedWidth, page == "main" ? MainHeight : DetailHeight, 36, 8, 1);
    }

    private void UpdateClockPlacement()
    {
        // 详情页或紧凑时间胶囊：时间居中，避免错位/与返回箭头重叠
        if ((_expanded && _page != "main") || (!_expanded && _displayMode == 1))
        {
            Grid.SetColumn(ClockText, 0);
            Grid.SetColumnSpan(ClockText, 4);
            ClockText.Margin = new Thickness(0);
        }
        else
        {
            Grid.SetColumn(ClockText, 1);
            Grid.SetColumnSpan(ClockText, 1);
        }
    }

    private void WeatherCard_Click(object sender, MouseButtonEventArgs e)
    { e.Handled = true; ShowPage("weather"); }

    private void ResourceCard_Click(object sender, MouseButtonEventArgs e)
    { e.Handled = true; ShowPage("resource"); }

    private void AiCard_Click(object sender, MouseButtonEventArgs e)
    { e.Handled = true; ShowPage("ai"); _ = RefreshAiAsync(); }

    private void Settings_Click(object sender, RoutedEventArgs e) => ShowPage("settings");

    private void Back_Click(object sender, RoutedEventArgs e) => ShowPage("main");

    private async void SaveAiKey_Click(object sender, RoutedEventArgs e)
    {
        var key = AiKeyBox.Password.Trim();
        if (key.Length == 0) return;
        _settings.SetDeepSeekKey(key);
        AiKeyBox.Clear();
        AiConsumeText.Text = "已保存，正在查询余额…";
        await RefreshAiAsync();
    }

    private void GetAiKey_Click(object sender, MouseButtonEventArgs e)
    {
        e.Handled = true;
        try
        {
            Process.Start(new ProcessStartInfo("https://platform.deepseek.com/api_keys")
                { UseShellExecute = true });
        }
        catch { }
    }

    // ---------- 展开 / 收起 / 布局 ----------
    private void Capsule_MouseLeftButtonUp(object sender, MouseButtonEventArgs e)
    {
        if (_displayMode == 2) return;
        // 点在按钮/输入框/滑杆等交互控件上时不切换展开，让控件自己响应
        var node = e.OriginalSource as DependencyObject;
        while (node is not null && node != Capsule)
        {
            if (node is FrameworkElement { Name: "ProgressTrack" or "ProgressFill" })
                return;
            if (node is System.Windows.Controls.Primitives.ButtonBase
                or System.Windows.Controls.Primitives.TextBoxBase
                or Slider or PasswordBox)
                return;
            node = VisualTreeHelper.GetParent(node);
        }
        if (!_expanded)
        {
            // 点击展开即取消隐藏状态，避免之后鼠标移开又自动缩回
            _islandHidden = false;
            _hoverSummoned = false;
            _hoverStart = DateTime.MaxValue;
        }
        SetExpanded(!_expanded);
    }

    private void SetExpanded(bool expanded)
    {
        if (_expanded == expanded) return;
        _expanded = expanded;
        if (expanded)
        {
            CapsuleLyricText.Visibility = Visibility.Collapsed;
            WeatherCapsuleText.Visibility = Visibility.Visible;
            InnerGrid.Margin = new Thickness(18, 10, 18, 12);
            ExpandedPanel.Visibility = Visibility.Visible;
            ShowPage("main");
            AnimateTo(ExpandedWidth, MainHeight, 36, 8, 1);
        }
        else
        {
            SettingsButton.Visibility = Visibility.Collapsed;
            BackButton.Visibility = Visibility.Collapsed;
            UpdateCapsuleLayout(animate: true);
        }
    }

    private void UpdateCapsuleLayout(bool animate = false)
    {
        if (_expanded || _displayMode == 2) return;
        var wantLyric = _displayMode == 0 && _settings.Settings.LyricOnIsland &&
                        _media is { IsPlaying: true } && !string.IsNullOrEmpty(_currentLyric);
        var lyricChanged = wantLyric != _lyricMode;
        _lyricMode = wantLyric;

        // 歌词模式：天气文字淡出只留图标，时间靠拢图标，歌词在中间展开
        WeatherCapsuleText.Visibility =
            wantLyric || _displayMode == 1 || (_expanded && _page != "main")
                ? Visibility.Collapsed : Visibility.Visible;
        WeatherIconText.Visibility =
            _displayMode == 1 || (_expanded && _page != "main")
                ? Visibility.Collapsed : Visibility.Visible;
        CapsuleLyricText.Visibility = wantLyric ? Visibility.Visible : Visibility.Collapsed;
        InnerGrid.Margin = _displayMode == 1
            ? new Thickness(8, 2, 8, 2)
            : new Thickness(18, 10, 18, 12);
        if (_displayMode == 1)
        {
            MusicNoteText.Visibility = Visibility.Collapsed;
            CapsuleLyricText.Visibility = Visibility.Collapsed;
        }
        CapsuleLyricText.Text = wantLyric ? _currentLyric : "";
        ClockText.Margin = new Thickness(wantLyric ? 8 : 14, 0, wantLyric ? 12 : 14, 0);

        double w, h, r, top;
        if (_displayMode == 1) { w = CompactWidth; h = CompactHeight; r = 15; top = 8; }
        else if (wantLyric) { w = LyricWidth; h = CollapsedHeight; r = 23; top = 12; }
        else { w = NormalWidth; h = CollapsedHeight; r = 23; top = 12; }

        UpdateClockPlacement();
        if (animate || lyricChanged || Math.Abs(Capsule.Width - w) > 1)
            AnimateTo(w, h, r, top, 1);
    }

    // ---------- 全屏 / 最大化检测 ----------
    [DllImport("user32.dll")]
    private static extern IntPtr GetForegroundWindow();

    [DllImport("user32.dll")]
    private static extern bool GetWindowRect(IntPtr hWnd, out RectStruct rect);

    [DllImport("user32.dll", CharSet = CharSet.Auto)]
    private static extern int GetClassName(IntPtr hWnd, System.Text.StringBuilder text, int count);

    [StructLayout(LayoutKind.Sequential)]
    private struct RectStruct { public int Left, Top, Right, Bottom; }

    [DllImport("user32.dll")]
    private static extern IntPtr MonitorFromWindow(IntPtr hwnd, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Auto)]
    private static extern bool GetMonitorInfo(IntPtr monitor, ref MonitorInfo info);
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Auto)]
    private struct MonitorInfo
    {
        public int Size;
        public RectStruct Monitor;
        public RectStruct Work;
        public uint Flags;
    }

    [DllImport("user32.dll")]
    private static extern bool GetCursorPos(out CursorPoint point);
    private struct CursorPoint { public int X; public int Y; }

    private void CheckDisplayMode()
    {
        try
        {
            var fg = GetForegroundWindow();
            var sb = new System.Text.StringBuilder(256);
            GetClassName(fg, sb, 256);
            var cls = sb.ToString();
            var dpi = VisualTreeHelper.GetDpi(this);
            var screenW = SystemParameters.PrimaryScreenWidth * dpi.DpiScaleX;
            var screenH = SystemParameters.PrimaryScreenHeight * dpi.DpiScaleY;
            var workH = SystemParameters.WorkArea.Height * dpi.DpiScaleY;
            var monLeft = 0; var monTop = 0;
            if (fg != IntPtr.Zero)
            {
                var monitor = MonitorFromWindow(fg, 2);
                var info = new MonitorInfo { Size = Marshal.SizeOf<MonitorInfo>() };
                if (monitor != IntPtr.Zero && GetMonitorInfo(monitor, ref info))
                {
                    monLeft = info.Monitor.Left; monTop = info.Monitor.Top;
                    screenW = info.Monitor.Right - info.Monitor.Left;
                    screenH = info.Monitor.Bottom - info.Monitor.Top;
                    workH = info.Work.Bottom - info.Work.Top;
                }
            }

            var mode = 0;
            if (fg != IntPtr.Zero && cls is not ("Progman" or "WorkerW" or "Shell_TrayWnd") &&
                GetWindowRect(fg, out var rect))
            {
                var w = rect.Right - rect.Left;
                var h = rect.Bottom - rect.Top;
                var coversScreen = rect.Left <= monLeft + 2 && rect.Top <= monTop + 2 &&
                                   w >= screenW - 4 && h >= screenH - 4;
                var coversWorkArea = rect.Left <= monLeft + 2 && rect.Top <= monTop + 2 &&
                                     w >= screenW - 4 && h >= workH - 4;
                if (coversScreen && h > workH + 4) mode = 2;       // 真全屏：隐藏
                else if (coversWorkArea) mode = 1;                  // 最大化：紧凑时间条
            }

            if (mode == _displayMode) return;
            _displayMode = mode;
            if (mode == 2)
            {
                _expanded = false;
                Capsule.IsHitTestVisible = false;
                AnimateTo(Capsule.Width, Capsule.Height, Capsule.CornerRadius.TopLeft,
                    Capsule.Margin.Top, 0);
            }
            else
            {
                Capsule.IsHitTestVisible = true;
                if (!_expanded) UpdateCapsuleLayout(animate: true);
                else AnimateTo(ExpandedWidth,
                    _page == "main" ? MainHeight : DetailHeight, 36, 8, 1);
            }
            MusicNoteText.Visibility = _media is { IsPlaying: true } && mode == 0
                ? Visibility.Visible : Visibility.Collapsed;
        }
        catch { }
    }

    // ---------- 逐帧动画 ----------
    private void AnimateTo(double w, double h, double r, double top, double opacity)
    {
        _fromW = Capsule.Width; _fromH = Capsule.Height;
        _fromR = Capsule.CornerRadius.TopLeft; _fromTop = Capsule.Margin.Top;
        _fromOpacity = Capsule.Opacity;
        _toW = w; _toH = h; _toR = r; _toTop = top; _toOpacity = opacity;
        _animDuration = 460;
        _springX = 0;
        _springV = 0;
        _lastFrameTime = TimeSpan.Zero;
        // 动画期间把展开内容缓存成位图，避免每帧重新布局整棵视觉树
        ExpandedPanel.CacheMode = new BitmapCache(1.0);
        if (!_animating)
        {
            _animating = true;
            CompositionTarget.Rendering += OnRenderingFrame;
        }
        _animClock.Restart();
    }

    private void OnRenderingFrame(object? sender, EventArgs e)
    {
        // 阻尼弹簧物理：苹果灵动岛同款手感，快速扩散、末端自然回弹收稳
        var now = (e as RenderingEventArgs)?.RenderingTime ?? _animClock.Elapsed;
        var dt = _lastFrameTime == TimeSpan.Zero
            ? 1.0 / 60
            : Math.Clamp((now - _lastFrameTime).TotalSeconds, 0.001, 0.05);
        _lastFrameTime = now;

        const double stiffness = 170;
        const double damping = 26; // 接近临界阻尼：平稳顺滑，几乎无过冲
        var force = stiffness * (1 - _springX) - damping * _springV;
        _springV += force * dt;
        _springX += _springV * dt;
        var p = _springX;
        var t = Math.Clamp(p, 0, 1);

        Capsule.Width = Lerp(_fromW, _toW, p);
        Capsule.Height = Lerp(_fromH, _toH, p);
        Capsule.CornerRadius = new CornerRadius(Math.Max(0, Lerp(_fromR, _toR, p)));
        Capsule.Margin = new Thickness(0, Lerp(_fromTop, _toTop, p), 0, 0);
        Capsule.Opacity = Math.Clamp(Lerp(_fromOpacity, _toOpacity, t), 0, 1);
        UpdateWindowRegion();

        var contentP = Math.Clamp((t - 0.1) / 0.9, 0, 1);
        ExpandedPanel.Opacity = _expanded ? contentP : 1 - contentP;
        var scale = _expanded ? Lerp(0.96, 1.0, EaseOutCubic(contentP))
                              : Lerp(1.0, 0.96, EaseOutCubic(contentP));
        ExpandedScale.ScaleX = scale;
        ExpandedScale.ScaleY = scale;

        if (Math.Abs(1 - _springX) < 0.001 && Math.Abs(_springV) < 0.01)
        {
            CompositionTarget.Rendering -= OnRenderingFrame;
            _animating = false;
            ExpandedPanel.CacheMode = null;
            Capsule.Width = _toW; Capsule.Height = _toH;
            Capsule.CornerRadius = new CornerRadius(_toR);
            Capsule.Margin = new Thickness(0, _toTop, 0, 0);
            Capsule.Opacity = _toOpacity;
            UpdateWindowRegion();
            if (!_expanded) ExpandedPanel.Visibility = Visibility.Collapsed;
        }
    }

    private static double Lerp(double from, double to, double p) => from + (to - from) * p;
    private static double EaseOutCubic(double t) => 1 - Math.Pow(1 - t, 3);

    private static double EaseOutBack(double t, double c1)
    {
        var c3 = c1 + 1;
        return 1 + c3 * Math.Pow(t - 1, 3) + c1 * Math.Pow(t - 1, 2);
    }

    // ---------- 播放控制 ----------
    private void Button_PreviewMouseLeftButtonUp(object sender, MouseButtonEventArgs e)
        => e.Handled = true;

    private async void PlayPause_Click(object sender, RoutedEventArgs e)
    {
        await _mediaService.TogglePlayPauseAsync();
        await Task.Delay(300);
        EventManager.RegisterClassHandler(typeof(Button),
            UIElement.PreviewMouseLeftButtonDownEvent,
            new MouseButtonEventHandler((sender, _) => PressScale((UIElement)sender, 0.88)));
        EventManager.RegisterClassHandler(typeof(Button),
            UIElement.PreviewMouseLeftButtonUpEvent,
            new MouseButtonEventHandler((sender, _) => PressScale((UIElement)sender, 1)));
        EventManager.RegisterClassHandler(typeof(Border),
            UIElement.PreviewMouseLeftButtonDownEvent,
            new MouseButtonEventHandler((sender, _) =>
            {
                if (sender is Border { Cursor: not null } b && b.Cursor == Cursors.Hand)
                    PressScale(b, 0.97);
            }));
        EventManager.RegisterClassHandler(typeof(Border),
            UIElement.PreviewMouseLeftButtonUpEvent,
            new MouseButtonEventHandler((sender, _) =>
            {
                if (sender is Border b && b.Cursor == Cursors.Hand) PressScale(b, 1);
            }));

        await RefreshFastAsync();
    }

    private async void Next_Click(object sender, RoutedEventArgs e)
    {
        await _mediaService.NextAsync();
        await Task.Delay(500);
        EventManager.RegisterClassHandler(typeof(Button),
            UIElement.PreviewMouseLeftButtonDownEvent,
            new MouseButtonEventHandler((sender, _) => PressScale((UIElement)sender, 0.88)));
        EventManager.RegisterClassHandler(typeof(Button),
            UIElement.PreviewMouseLeftButtonUpEvent,
            new MouseButtonEventHandler((sender, _) => PressScale((UIElement)sender, 1)));
        EventManager.RegisterClassHandler(typeof(Border),
            UIElement.PreviewMouseLeftButtonDownEvent,
            new MouseButtonEventHandler((sender, _) =>
            {
                if (sender is Border { Cursor: not null } b && b.Cursor == Cursors.Hand)
                    PressScale(b, 0.97);
            }));
        EventManager.RegisterClassHandler(typeof(Border),
            UIElement.PreviewMouseLeftButtonUpEvent,
            new MouseButtonEventHandler((sender, _) =>
            {
                if (sender is Border b && b.Cursor == Cursors.Hand) PressScale(b, 1);
            }));

        await RefreshFastAsync();
    }

    private async void Previous_Click(object sender, RoutedEventArgs e)
    {
        await _mediaService.PreviousAsync();
        await Task.Delay(500);
        EventManager.RegisterClassHandler(typeof(Button),
            UIElement.PreviewMouseLeftButtonDownEvent,
            new MouseButtonEventHandler((sender, _) => PressScale((UIElement)sender, 0.88)));
        EventManager.RegisterClassHandler(typeof(Button),
            UIElement.PreviewMouseLeftButtonUpEvent,
            new MouseButtonEventHandler((sender, _) => PressScale((UIElement)sender, 1)));
        EventManager.RegisterClassHandler(typeof(Border),
            UIElement.PreviewMouseLeftButtonDownEvent,
            new MouseButtonEventHandler((sender, _) =>
            {
                if (sender is Border { Cursor: not null } b && b.Cursor == Cursors.Hand)
                    PressScale(b, 0.97);
            }));
        EventManager.RegisterClassHandler(typeof(Border),
            UIElement.PreviewMouseLeftButtonUpEvent,
            new MouseButtonEventHandler((sender, _) =>
            {
                if (sender is Border b && b.Cursor == Cursors.Hand) PressScale(b, 1);
            }));

        await RefreshFastAsync();
    }

    private async void Shuffle_Click(object sender, RoutedEventArgs e)
    {
        if (_media?.Shuffle is bool current)
            await _mediaService.ToggleShuffleAsync(current);
        await Task.Delay(300);
        EventManager.RegisterClassHandler(typeof(Button),
            UIElement.PreviewMouseLeftButtonDownEvent,
            new MouseButtonEventHandler((sender, _) => PressScale((UIElement)sender, 0.88)));
        EventManager.RegisterClassHandler(typeof(Button),
            UIElement.PreviewMouseLeftButtonUpEvent,
            new MouseButtonEventHandler((sender, _) => PressScale((UIElement)sender, 1)));
        EventManager.RegisterClassHandler(typeof(Border),
            UIElement.PreviewMouseLeftButtonDownEvent,
            new MouseButtonEventHandler((sender, _) =>
            {
                if (sender is Border { Cursor: not null } b && b.Cursor == Cursors.Hand)
                    PressScale(b, 0.97);
            }));
        EventManager.RegisterClassHandler(typeof(Border),
            UIElement.PreviewMouseLeftButtonUpEvent,
            new MouseButtonEventHandler((sender, _) =>
            {
                if (sender is Border b && b.Cursor == Cursors.Hand) PressScale(b, 1);
            }));

        await RefreshFastAsync();
    }

    private async void Repeat_Click(object sender, RoutedEventArgs e)
    {
        if (_media?.RepeatMode is { } current)
            await _mediaService.CycleRepeatAsync(current);
        await Task.Delay(300);
        EventManager.RegisterClassHandler(typeof(Button),
            UIElement.PreviewMouseLeftButtonDownEvent,
            new MouseButtonEventHandler((sender, _) => PressScale((UIElement)sender, 0.88)));
        EventManager.RegisterClassHandler(typeof(Button),
            UIElement.PreviewMouseLeftButtonUpEvent,
            new MouseButtonEventHandler((sender, _) => PressScale((UIElement)sender, 1)));
        EventManager.RegisterClassHandler(typeof(Border),
            UIElement.PreviewMouseLeftButtonDownEvent,
            new MouseButtonEventHandler((sender, _) =>
            {
                if (sender is Border { Cursor: not null } b && b.Cursor == Cursors.Hand)
                    PressScale(b, 0.97);
            }));
        EventManager.RegisterClassHandler(typeof(Border),
            UIElement.PreviewMouseLeftButtonUpEvent,
            new MouseButtonEventHandler((sender, _) =>
            {
                if (sender is Border b && b.Cursor == Cursors.Hand) PressScale(b, 1);
            }));

        await RefreshFastAsync();
    }

    private void Like_Click(object sender, RoutedEventArgs e)
    {
        if (_media is null) return;
        var key = _media.Title + "|" + _media.Artist;
        if (!_settings.Settings.LikedSongs.Remove(key))
            _settings.Settings.LikedSongs.Add(key);
        _settings.Save();
        _ = RefreshFastAsync();
    }

    private void LyricToggle_Click(object sender, RoutedEventArgs e)
    {
        _settings.Settings.LyricOnIsland = !_settings.Settings.LyricOnIsland;
        LyricOnIslandCheck.IsChecked = _settings.Settings.LyricOnIsland;
        _settings.Save();
        _ = RefreshFastAsync();
    }

    private bool _draggingProgress;

    private void ProgressTrack_Down(object sender, MouseButtonEventArgs e)
    {
        e.Handled = true;
        _draggingProgress = true;
        ProgressTrack.CaptureMouse();
        UpdateProgressDrag(e);
    }

    private void ProgressTrack_Move(object sender, MouseEventArgs e)
    {
        if (_draggingProgress) UpdateProgressDrag(e);
    }

    private async void ProgressTrack_Up(object sender, MouseButtonEventArgs e)
    {
        e.Handled = true;
        if (!_draggingProgress) return;
        _draggingProgress = false;
        ProgressTrack.ReleaseMouseCapture();
        if (_media is null || _media.Duration.TotalSeconds <= 0) return;
        var ratio = Math.Clamp(e.GetPosition(ProgressTrack).X / ProgressTrack.ActualWidth, 0, 1);
        var target = TimeSpan.FromSeconds(_media.Duration.TotalSeconds * ratio);
        _clockBasePosition = target;
        _clockBaseTime = DateTime.Now;
        // QQ音乐系统拖进度假成功：先试 UI 自动化设进度条，不行再方向键
        var ok = _media.AppName == "QQ音乐"
            ? false // 走下面的 Ctrl+方向键（QQ默认快进快捷键）
            : await _mediaService.SeekAsync(target);
        if (!ok)
        {
            // QQ音乐不支持系统拖进度：给它的窗口发左右方向键快进/快退（每次约5秒）
            var delta = (target - _media.Position).TotalSeconds;
            var steps = (int)Math.Round(Math.Abs(delta) / 5.0);
            if (steps > 0 && steps <= 80)
                _ = Task.Run(() => _mediaService.SendArrowSeek(delta > 0, steps));
        }
        await Task.Delay(300);
        EventManager.RegisterClassHandler(typeof(Button),
            UIElement.PreviewMouseLeftButtonDownEvent,
            new MouseButtonEventHandler((sender, _) => PressScale((UIElement)sender, 0.88)));
        EventManager.RegisterClassHandler(typeof(Button),
            UIElement.PreviewMouseLeftButtonUpEvent,
            new MouseButtonEventHandler((sender, _) => PressScale((UIElement)sender, 1)));
        EventManager.RegisterClassHandler(typeof(Border),
            UIElement.PreviewMouseLeftButtonDownEvent,
            new MouseButtonEventHandler((sender, _) =>
            {
                if (sender is Border { Cursor: not null } b && b.Cursor == Cursors.Hand)
                    PressScale(b, 0.97);
            }));
        EventManager.RegisterClassHandler(typeof(Border),
            UIElement.PreviewMouseLeftButtonUpEvent,
            new MouseButtonEventHandler((sender, _) =>
            {
                if (sender is Border b && b.Cursor == Cursors.Hand) PressScale(b, 1);
            }));

        await RefreshFastAsync();
    }

    private void UpdateProgressDrag(MouseEventArgs e)
    {
        if (_media is null || ProgressTrack.ActualWidth <= 0) return;
        var ratio = Math.Clamp(e.GetPosition(ProgressTrack).X / ProgressTrack.ActualWidth, 0, 1);
        ProgressFill.Width = ProgressTrack.ActualWidth * ratio;
        PositionText.Text = TimeSpan.FromSeconds(
            _media.Duration.TotalSeconds * ratio).ToString(@"mm\:ss");
    }

    private bool? _lastPlaying;
    private bool _islandHidden;
    private DateTime _hoverStart = DateTime.MaxValue;
    private bool _hoverSummoned;

    private void HideIsland_Click(object sender, RoutedEventArgs e)
    {
        _islandHidden = true;
        _expanded = false;
        AnimateTo(Capsule.Width, Capsule.Height, Capsule.CornerRadius.TopLeft,
            Capsule.Margin.Top, 0);
        Capsule.IsHitTestVisible = false;
    }

    private void CheckHoverSummon()
    {
        if (!_islandHidden) return;
        GetCursorPos(out var cursor);
        var dpi = VisualTreeHelper.GetDpi(this);
        var centerX = SystemParameters.PrimaryScreenWidth * dpi.DpiScaleX / 2;
        var inZone = Math.Abs(cursor.X - centerX) < 170 * dpi.DpiScaleX &&
                     cursor.Y < 70 * dpi.DpiScaleY;
        if (inZone && !_hoverSummoned)
        {
            if (_hoverStart == DateTime.MaxValue) _hoverStart = DateTime.Now;
            else if (DateTime.Now - _hoverStart >= TimeSpan.FromSeconds(2.5))
            {
                _hoverSummoned = true;
                Capsule.IsHitTestVisible = true;
                UpdateCapsuleLayout(animate: true);
            }
        }
        else if (!inZone)
        {
            _hoverStart = DateTime.MaxValue;
            if (_hoverSummoned && !_expanded)
            {
                _hoverSummoned = false;
                Capsule.IsHitTestVisible = false;
                AnimateTo(Capsule.Width, Capsule.Height, Capsule.CornerRadius.TopLeft,
                    Capsule.Margin.Top, 0);
            }
        }
    }

    private static void PressScale(UIElement element, double target)
    {
        element.RenderTransformOrigin = new Point(0.5, 0.5);
        if (element.RenderTransform is not ScaleTransform scale)
        {
            scale = new ScaleTransform(1, 1);
            element.RenderTransform = scale;
        }
        var anim = new DoubleAnimation(target, TimeSpan.FromMilliseconds(140))
        { EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut } };
        scale.BeginAnimation(ScaleTransform.ScaleXProperty, anim);
        scale.BeginAnimation(ScaleTransform.ScaleYProperty, anim);
    }

    private void Exit_Click(object sender, RoutedEventArgs e) => Application.Current.Shutdown();

    // ---------- 全局鼠标钩子：点岛外收起 ----------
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
        public int X, Y;
        public uint MouseData, Flags, Time;
        public IntPtr ExtraInfo;
    }

    private void InstallMouseHook()
    {
        _mouseProc = MouseHookCallback;
        _mouseHook = SetWindowsHookEx(14, _mouseProc, GetModuleHandle(null), 0);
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
            var left = (Left + (Width - Capsule.Width) / 2) * dpi.DpiScaleX;
            var top = (Top + Capsule.Margin.Top) * dpi.DpiScaleY;
            var inside = info.X >= left && info.X <= left + Capsule.Width * dpi.DpiScaleX &&
                         info.Y >= top && info.Y <= top + Capsule.Height * dpi.DpiScaleY;
            if (!inside) Dispatcher.BeginInvoke(() => SetExpanded(false));
        }
        return CallNextHookEx(_mouseHook, nCode, wParam, lParam);
    }
}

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
    private const double CollapsedHeight = 46;
    private const double ExpandedWidth = 480;
    private const double DetailHeight = 432;
    private double MainHeight => _playerVisible ? 360 : 286;
    private const double CompactWidth = 110;
    private const double CompactHeight = 30;

    private readonly SystemMonitor _systemMonitor = new();
    private readonly WeatherService _weatherService = new();
    private readonly MediaService _mediaService = new();
    private readonly LyricService _lyricService = new();
    private readonly SystemControlsService _systemControls = new();
    private bool _playerVisible = true;
    private bool _syncingSliders;
    private readonly ProcessService _processService = new();
    private readonly SettingsService _settings = new();

    private bool _expanded;
    private string _page = "main";
    private MediaInfo? _media;
    private string? _currentLyric;
    private WeatherInfo? _weather;
    // 39：关闭的预警持久化到设置（按天），刷新/重启都不再常驻；文本规范化防微小变化复活
    private static string NormalizeWarning(string? w) =>
        string.Concat((w ?? "").Where(c => !char.IsWhiteSpace(c) && c is not '。' and not '，'));
    private string? ActiveWarning =>
        _weather?.Warning is not null &&
        !(NormalizeWarning(_weather.Warning) ==
              NormalizeWarning(_settings.Settings.DismissedWarning) &&
          _settings.Settings.DismissedWarningDate ==
              DateTime.Now.ToString("yyyy-MM-dd"))
            ? _weather.Warning : null;
    private int _displayMode; // 0 正常 1 紧凑(最大化) 2 隐藏(真全屏)
    private bool _lyricMode;
    private string _clockSongKey = "";
    private string _lyricSongKey = "";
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
        Top = 0;
        EnableAcrylicBlur(false);
        Capsule.SizeChanged += (_, _) => UpdateWindowRegion();
        Dispatcher.BeginInvoke(new Action(UpdateWindowRegion),
            System.Windows.Threading.DispatcherPriority.Loaded);
        InstallMouseHook();
        ApplySettingsToUi();
        _weatherService.ManualCity = _settings.Settings.ManualCity;
        Capsule.MouseEnter += Capsule_MouseEnter;
        Capsule.MouseLeave += Capsule_MouseLeave;
        DpiChanged += (_, _) => PositionIsland();
        PositionIsland();
        SetupTrayIcon();
        SetupHotkey();
        if (!_settings.Settings.FirstRunDone)
        {
            FirstRunGuide.Visibility = Visibility.Visible;
            SetExpanded(true);
        }
        UpdateCapsuleClip();
        // 音量/亮度实时同步：事件回调直接刷新滑杆（键盘改音量立刻跟随）
        _systemControls.VolumeChanged += v => Dispatcher.BeginInvoke(() =>
            SyncSliderValue(VolumeSlider, VolumeText, v));
        _systemControls.BrightnessChanged += v => Dispatcher.BeginInvoke(() =>
            SyncSliderValue(BrightnessSlider, BrightnessText, v));
        _systemControls.StartWatching();
        WireSmoothScroll(MainPage);
        WireSmoothScroll(WeatherPage);
        WireSmoothScroll(SettingsPage);
        WireSmoothScroll(ResourcePage);
        WireResourceDrag();
        WireHourlyDrag();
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
            var info = await _lyricService.GetCurrentLineInfoAsync(
                _media.Title, _media.Artist, pos);
            _currentLyric = info?.Text; // 75：无当前行就清空，不挂上一句/上一首
            if (_currentLyric is not null && info is not null)
            {
                // 45：滚动速度按本行剩余时长自适应，下一行开始前必须滚完
                var remaining = Math.Max(0, (info.NextStart - pos).TotalSeconds);
                SetMarqueeText(LyricText, LyricCanvas, _currentLyric,
                    Math.Max(0.8, remaining - 0.35), loop: false);
                if (!_expanded && _lyricMode)
                    SetMarqueeText(CapsuleLyricText, CapsuleLyricCanvas, _currentLyric,
                        Math.Max(0.8, remaining - 0.35), loop: false);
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
        modeTimer.Tick += (_, _) => { CheckDisplayMode(); CheckHoverSummon(); UpdateDateBattery(); }; // 84：150ms 查电源，插拔立刻推通知
        modeTimer.Start();


        var resourceTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(2) };
        resourceTimer.Tick += (_, _) =>
        {
            if (_expanded && _page == "resource") RefreshResourcePage();
        };
        resourceTimer.Start();

        await RefreshFastAsync();
        await RefreshSlowAsync();
    }

    // ---------- 设置 ----------
    private void ApplySettingsToUi()
    {
        var s = _settings.Settings;
        AutoStartCheck.IsChecked = IsAutoStartEnabled();
        OpacitySlider.Value = s.IslandOpacity;
        LiquidGlassCheck.IsChecked = s.LiquidGlass;
        AlbumColorCheck.IsChecked = s.AlbumColor;
        CustomColorBox.Text = s.IslandColor;
        GreetingBox.Text = s.GreetingText;
        HoverExpandCheck.IsChecked = s.ExpandMode == "hover";
        ScaleSlider.Value = s.IslandScale;
        ElasticitySlider.Value = s.Elasticity;
        LyricFontSlider.Value = s.LyricFontSize;
        AlbumIntensitySlider.Value = s.AlbumColorIntensity;
        AccentFollowCheck.IsChecked = s.AccentFollow;
        HotkeyFullscreenCheck.IsChecked = s.HotkeyOverridesFullscreen;
        WarningPriorityCheck.IsChecked = s.WarningTopPriority;
        MusicLockCheck.IsChecked = s.MusicSelectorLock;
        DragPositionCheck.IsChecked = s.DragPositionEnabled;
        DateInfoCheck.IsChecked = s.ShowDateInfo;
        BatteryCheck.IsChecked = s.ShowBattery;
        HotkeyText.Text = $"呼出快捷键：{s.HotkeyText}";
        BuildCityChips();
        LyricText.FontSize = s.LyricFontSize;
        CapsuleLyricText.FontSize = Math.Max(11, s.LyricFontSize - 1);
        ApplyIslandColor(s.IslandColor, s.IslandOpacity);
        BuildColorPresets();
        ApplyIslandTransform();
        ApplyAccent();
        UpdatePaletteEnabled();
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
            ApplyAccent();
            UpdatePaletteEnabled();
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
            // 岛背景：主色压暗做 tint；封面越亮压得越狠，保证白字/歌词对比度
            var luminance = (0.299 * baseColor.R + 0.587 * baseColor.G +
                             0.114 * baseColor.B) / 255;
            var factor = (luminance > 0.6 ? 0.28 : luminance > 0.4 ? 0.36 : 0.45) /
                         Math.Clamp(_settings.Settings.AlbumColorIntensity, 0.3, 1.6);
            var dark = Color.FromRgb((byte)(baseColor.R * factor),
                (byte)(baseColor.G * factor), (byte)(baseColor.B * factor));
            TransitionIslandColor(dark);
            // 歌词：主色提亮，并迭代到与岛背景对比度 >= 4.5
            var bright = Color.FromRgb(
                (byte)Math.Min(255, baseColor.R * 1.4 + 60),
                (byte)Math.Min(255, baseColor.G * 1.4 + 60),
                (byte)Math.Min(255, baseColor.B * 1.4 + 60));
            for (var i = 0; i < 12 && ContrastRatio(bright, dark) < 4.5; i++)
                bright = Color.FromRgb(
                    (byte)Math.Min(255, bright.R + (255 - bright.R) * 0.25),
                    (byte)Math.Min(255, bright.G + (255 - bright.G) * 0.25),
                    (byte)Math.Min(255, bright.B + (255 - bright.B) * 0.25));
            LyricText.Foreground = new SolidColorBrush(bright);
            CapsuleLyricText.Foreground = new SolidColorBrush(bright);
            _albumAccent = bright;
            ApplyAccent();
        }
        catch { }
    }

    private static double RelativeLuminance(Color c)
    {
        static double F(byte v)
        {
            var x = v / 255.0;
            return x <= 0.03928 ? x / 12.92 : Math.Pow((x + 0.055) / 1.055, 2.4);
        }
        return 0.2126 * F(c.R) + 0.7152 * F(c.G) + 0.0722 * F(c.B);
    }

    private static double ContrastRatio(Color a, Color b)
    {
        var (hi, lo) = (Math.Max(RelativeLuminance(a), RelativeLuminance(b)),
                        Math.Min(RelativeLuminance(a), RelativeLuminance(b)));
        return (hi + 0.05) / (lo + 0.05);
    }

    private Color _currentIslandColor = Color.FromRgb(26, 26, 32);
    private Color _colorFrom, _colorTo;
    private DateTime _colorStart;
    private bool _colorAnimating;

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
        _colorFrom = _currentIslandColor;
        _colorTo = target;
        _colorStart = DateTime.Now;
        if (!_colorAnimating)
        {
            _colorAnimating = true;
            CompositionTarget.Rendering += ColorTransitionStep;
        }
    }

    private void ColorTransitionStep(object? sender, EventArgs e)
    {
        var t = Math.Min(1, (DateTime.Now - _colorStart).TotalMilliseconds / 700);
        var ease = 1 - Math.Pow(1 - t, 3);
        ApplyIslandColorValue(Color.FromRgb(
            (byte)(_colorFrom.R + (_colorTo.R - _colorFrom.R) * ease),
            (byte)(_colorFrom.G + (_colorTo.G - _colorFrom.G) * ease),
            (byte)(_colorFrom.B + (_colorTo.B - _colorFrom.B) * ease)));
        if (t >= 1)
        {
            _colorAnimating = false;
            CompositionTarget.Rendering -= ColorTransitionStep;
        }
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
        UpdateDateBattery();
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
            if (songKey != _lyricSongKey)
            {
                // 75：切歌瞬间清空歌词显示，纯音乐不挂上一首最后一句
                _lyricSongKey = songKey;
                _currentLyric = null;
                LyricText.Text = "";
                CapsuleLyricText.Text = "";
                _marqueeKeys.Remove(LyricText);
                _marqueeKeys.Remove(CapsuleLyricText);
            }
            _currentLyric = await _lyricService.GetCurrentLineAsync(
                _media.Title, _media.Artist, displayPosition);
            if (_currentLyric is null && !_lyricService.IsFetching &&
                !_lyricService.HasLyrics)
            {
                LyricText.BeginAnimation(Canvas.LeftProperty, null);
                Canvas.SetLeft(LyricText, 0);
                LyricText.Text = "纯音乐 / 暂无歌词";
                _marqueeKeys.Remove(LyricText);
            }
            SetMarqueeText(SongTitleText, SongTitleCanvas, _media.Title, 7, loop: true);
            SongArtistText.Text = _media.Artist;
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
            if (!_settings.Settings.LyricOnIsland)
                LyricToggleButton.Foreground = Brush("#FFFFFF");
            else ApplyAccent();
        }
        else
        {
            _currentLyric = null;
            SongTitleText.Text = "暂无播放";
            SongArtistText.Text = "在音乐软件里播放歌曲后自动显示";
            LyricText.Text = "";
            MediaAppText.Text = "";
            PauseIcon.Visibility = Visibility.Collapsed;
            PlayIcon.Visibility = Visibility.Visible;
            AppBadge.Visibility = Visibility.Collapsed;
        }

        if (!_expanded)
            MusicNoteText.Visibility = _media is { IsPlaying: true } && _displayMode == 0
                ? Visibility.Visible : Visibility.Collapsed;
        UpdateGreeting();
        UpdatePaletteEnabled();
        await UpdatePlayerVisibilityAsync();
        SyncSystemSliders();
        UpdateCapsuleLayout();
    }

    private string _coverCacheKey = "";
    private int _coverHash;
    private void UpdateCover(MediaInfo media)
    {
        if (media.CoverBytes is null)
        {
            // 73：新歌封面未到先清旧图占位，不停在上一首
            if (CoverImage.Source is not null && _coverCacheKey !=
                media.Title + "|" + media.Artist)
            {
                CoverImage.Source = null;
                _coverCacheKey = media.Title + "|" + media.Artist;
                _coverHash = 0;
            }
            return;
        }
        var key = media.Title + "|" + media.Artist;
        // 73：按内容算 hash（只看长度会漏掉同大小的不同封面）
        var hash = media.CoverBytes.Length * 31 +
                   (media.CoverBytes.Length > 100
                       ? media.CoverBytes[50] * 256 + media.CoverBytes[^50] : 0);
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
            image.DecodePixelWidth = 160;
            image.StreamSource = ms;
            image.EndInit();
            image.Freeze();
            CoverImage.Source = image;
            if (_settings.Settings.AlbumColor) ApplyAlbumColor(media.CoverBytes);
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
        if (_weather is null)
        {
            WeatherText.Text = "天气暂时获取不到";
            WeatherSubText.Text = "检查网络后自动重试";
            WeatherCapsuleText.Text = "--°C";
        }
        if (_weather is not null)
        {
            WeatherText.Text = $"{_weather.City} {_weather.TempC:0}°C {_weather.Description}";
            WeatherSubText.Text = $"体感 {_weather.FeelsLikeC:0}°C · 湿度 {_weather.Humidity}%";
            if (ActiveWarning is not null)
            {
                // 天气提醒/官方预警推上小胶囊（优先级高于歌词），点击直达详情并关闭
                WeatherIconHost.Content = WeatherIcons.Create("warning", 22);
                WeatherCapsuleText.Text = ActiveWarning;
                WeatherCapsuleText.Foreground = Brush("#FDE68A");
            }
            else
            {
                WeatherIconHost.Content = WeatherIcons.Create(_weather.Icon, 22);
                AnimateCapsuleWeatherIcon(_weather.Icon);
                WeatherCapsuleText.Text = $"{_weather.TempC:0}°C {_weather.Description}";
                WeatherCapsuleText.Foreground = Brush("White");
            }
            FillWeatherPage();
            UpdateGreeting();
            UpdateCapsuleLayout();
        }
    }

    private void FillWeatherPage()
    {
        if (_weather is null) return;
        var w = _weather;
        WeatherBigIcon.Content = WeatherIcons.Create(w.Icon, 56);
        AnimateWeatherIcon(w.Icon);
        WeatherBigText.Text = $"{w.TempC:0}°C {w.Description}";
        WeatherDetailText.Text =
            $"{w.City} · {w.TodayMinC:0}°~{w.TodayMaxC:0}° · 体感 {w.FeelsLikeC:0}°C" +
            (w.Aqi is not null ? $" · AQI {w.Aqi} {w.AqiLabel}" : "");
        WeatherWarningBanner.Visibility =
            w.Warning is not null ? Visibility.Visible : Visibility.Collapsed;
        WeatherWarningText.Text = w.Warning is not null
            ? w.OfficialWarning
                ? $"⚠ {w.Warning}（中央气象台官方预警）"
                : $"⚠ {w.Warning}（本地提醒，非气象台官方预警）"
            : "";
        WeatherAdviceText.Text = w.LifeAdvice;
        CityCurrentText.Text = string.IsNullOrWhiteSpace(_settings.Settings.ManualCity)
            ? $"当前城市：{w.City}（自动定位）" : $"当前城市：{w.City}（手动）";

        // 逐小时卡片 + 温度曲线
        HourlyPanel.Children.Clear();
        foreach (var h in w.Hourly)
        {
            var panel = new StackPanel { Width = 52 };
            panel.Children.Add(Centered(h.Time, "#99FFFFFF", 11));
            panel.Children.Add(new ContentControl
            {
                Content = WeatherIcons.Create(h.Icon, 26),
                HorizontalAlignment = HorizontalAlignment.Center,
                Margin = new Thickness(0, 3, 0, 3),
            });
            panel.Children.Add(Centered($"{h.TempC:0}°", "White", 13));
            panel.Children.Add(Centered(
                h.PrecipProb > 0 ? $"💧{h.PrecipProb}%" : " ",
                "#7DD3FC", 10));
            panel.Children.Add(Centered(
                $"{WeatherService.WindLevel(h.WindKmh)}级", "#99FFFFFF", 10));
            HourlyPanel.Children.Add(new Border
            {
                Background = Brush("#1AFFFFFF"), CornerRadius = new CornerRadius(12),
                Padding = new Thickness(0, 8, 0, 8), Margin = new Thickness(0, 0, 6, 0),
                Child = panel,
            });
        }
        DrawHourlyCurve(w.Hourly);

        // 未来七天：温度区间条按全周极值比例定位
        DailyPanel.Children.Clear();
        var weekMin = w.Daily.Min(d => d.MinC);
        var weekMax = w.Daily.Max(d => d.MaxC);
        var span = Math.Max(1, weekMax - weekMin);
        foreach (var d in w.Daily)
        {
            var grid = new Grid { Margin = new Thickness(0, 4, 0, 4) };
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(44) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(30) });
            grid.ColumnDefinitions.Add(new ColumnDefinition());
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            grid.Children.Add(Cell(d.Day, "White", 13, 0));
            var dayIcon = new ContentControl
            {
                Content = WeatherIcons.Create(d.Icon, 22),
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
            };
            Grid.SetColumn(dayIcon, 1);
            grid.Children.Add(dayIcon);
            grid.Children.Add(Cell(
                d.PrecipProb > 0 ? $"{d.Description} 💧{d.PrecipProb}%" : d.Description,
                "#99FFFFFF", 12, 2));
            var range = new Grid { Width = 150, VerticalAlignment = VerticalAlignment.Center };
            range.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(34) });
            range.ColumnDefinitions.Add(new ColumnDefinition());
            range.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(34) });
            range.Children.Add(Cell($"{d.MinC:0}°", "#99FFFFFF", 12, 0));
            var trackCanvas = new Canvas
            {
                Height = 5, VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(4, 0, 4, 0),
            };
            trackCanvas.Children.Add(new Border
            {
                Width = 74, Height = 5, CornerRadius = new CornerRadius(2.5),
                Background = Brush("#26FFFFFF"),
            });
            var fillLeft = (d.MinC - weekMin) / span * 74;
            var fillWidth = Math.Max(6, (d.MaxC - d.MinC) / span * 74);
            var fill = new Border
            {
                Width = fillWidth, Height = 5, CornerRadius = new CornerRadius(2.5),
                Background = new LinearGradientBrush(
                    (Color)ColorConverter.ConvertFromString("#38BDF8"),
                    (Color)ColorConverter.ConvertFromString("#FBBF24"), 0),
            };
            Canvas.SetLeft(fill, fillLeft);
            trackCanvas.Children.Add(fill);
            Grid.SetColumn(trackCanvas, 1);
            range.Children.Add(trackCanvas);
            range.Children.Add(Cell($"{d.MaxC:0}°", "White", 12, 2));
            Grid.SetColumn(range, 3);
            grid.Children.Add(range);
            DailyPanel.Children.Add(grid);
        }

        // 详情卡片：UV/湿度/体感/风/日出日落/气压/能见度/降水/AQI
        WeatherDetailGrid.Children.Clear();
        WeatherDetailGrid.Children.Add(WeatherDetailCard("sun", "紫外线",
            $"{w.UvIndex:0} {w.UvLabel}", "#FACC15"));
        WeatherDetailGrid.Children.Add(WeatherDetailCard("drop", "湿度",
            $"{w.Humidity}%", "#38BDF8"));
        WeatherDetailGrid.Children.Add(WeatherDetailCard("thermometer", "体感温度",
            $"{w.FeelsLikeC:0}°C", "#FB923C"));
        WeatherDetailGrid.Children.Add(WeatherDetailCard("wind", "风",
            $"{w.WindDirection} {WeatherService.WindLevel(w.WindKmh)}级 · 阵风{w.WindGustKmh:0}km/h",
            "#4ADE80"));
        WeatherDetailGrid.Children.Add(WeatherDetailCard("sun-horizon", "日出 / 日落",
            $"{w.Sunrise} / {w.Sunset}", "#FDE68A"));
        WeatherDetailGrid.Children.Add(WeatherDetailCard("gauge", "气压",
            $"{w.PressureHpa:0} hPa", "#A78BFA"));
        WeatherDetailGrid.Children.Add(WeatherDetailCard("eye", "能见度",
            w.VisibilityKm > 0 ? $"{w.VisibilityKm:0.0} km" : "--", "#B8C5D6"));
        WeatherDetailGrid.Children.Add(WeatherDetailCard("cloud-rain", "降水",
            $"概率{w.PrecipProbMax}% · 当前{w.PrecipMm:0.0}mm", "#7DD3FC"));
        WeatherDetailGrid.Children.Add(WeatherDetailCard("leaf", "空气质量",
            w.Aqi is not null
                ? $"AQI {w.Aqi} {w.AqiLabel}" +
                  (w.Pm25 is not null ? $" · PM2.5 {w.Pm25:0}" : "")
                : "暂无数据",
            w.Aqi is >= 151 ? "#F87171" : w.Aqi is >= 101 ? "#FBBF24" : "#4ADE80"));
        WeatherDetailGrid.Children.Add(WeatherDetailCard("cloud", "云量",
            $"{w.CloudCover}%", "#E2E8F0"));
    }

    // 71：Phosphor duotone 图标（MIT）+ 标题，颜色按指标保留
    private static UIElement PhosphorIcon(string name, string color, double size = 18)
    {
        var canvas = new Canvas { Width = 256, Height = 256 };
        if (PhosphorIcons.Duotone.TryGetValue(name, out var paths))
        {
            canvas.Children.Add(new System.Windows.Shapes.Path
            {
                Data = Geometry.Parse(paths.Secondary), Fill = Brush(color), Opacity = 0.35,
            });
            canvas.Children.Add(new System.Windows.Shapes.Path
            {
                Data = Geometry.Parse(paths.Primary), Fill = Brush(color),
            });
        }
        return new Viewbox { Width = size, Height = size, Child = canvas };
    }

    private static Border WeatherDetailCard(string icon, string title, string value, string color)
    {
        var stack = new StackPanel();
        var header = new StackPanel { Orientation = Orientation.Horizontal };
        header.Children.Add(PhosphorIcon(icon, color));
        header.Children.Add(new TextBlock
        {
            Text = title, Foreground = Brush(color), FontSize = 11,
            Margin = new Thickness(6, 0, 0, 0), VerticalAlignment = VerticalAlignment.Center,
        });
        stack.Children.Add(header);
        stack.Children.Add(new TextBlock
        {
            Text = value, Foreground = Brush("White"), FontSize = 14,
            FontWeight = FontWeights.SemiBold, Margin = new Thickness(0, 4, 0, 0),
            TextTrimming = TextTrimming.CharacterEllipsis,
        });
        return new Border
        {
            Background = Brush("#1AFFFFFF"), CornerRadius = new CornerRadius(14),
            Padding = new Thickness(12, 9, 12, 9), Margin = new Thickness(0, 0, 8, 8),
            Child = stack,
        };
    }

    private void DrawHourlyCurve(List<HourForecast> hourly)
    {
        HourlyCurve.Children.Clear();
        if (hourly.Count < 2) return;
        HourlyCurve.Width = hourly.Count * 58;
        var min = hourly.Min(h => h.TempC);
        var max = hourly.Max(h => h.TempC);
        var span = Math.Max(1, max - min);
        var points = new PointCollection();
        for (var i = 0; i < hourly.Count; i++)
            points.Add(new Point(i * 58 + 26,
                30 - (hourly[i].TempC - min) / span * 24));
        HourlyCurve.Children.Add(new Polyline
        {
            Points = points, Stroke = Brush("#FBBF24"), StrokeThickness = 2,
            StrokeLineJoin = PenLineJoin.Round,
        });
        foreach (var point in points)
        {
            var dot = new Ellipse { Width = 5, Height = 5, Fill = Brush("#FDE68A") };
            Canvas.SetLeft(dot, point.X - 2.5);
            Canvas.SetTop(dot, point.Y - 2.5);
            HourlyCurve.Children.Add(dot);
        }
    }

    /// <summary>天气大图标动画：晴天慢转、雨雪上下浮动、云左右飘（GPU 合成，不占布局）。</summary>
    private string _capsuleIconAnim = "";
    private void AnimateCapsuleWeatherIcon(string icon)
    {
        if (_capsuleIconAnim == icon) return;
        _capsuleIconAnim = icon;
        WeatherIconHost.RenderTransformOrigin = new Point(0.5, 0.5);
        if (icon == "sunny")
        {
            var rotate = new RotateTransform();
            WeatherIconHost.RenderTransform = rotate;
            rotate.BeginAnimation(RotateTransform.AngleProperty,
                new DoubleAnimation(0, 360, TimeSpan.FromSeconds(18))
                { RepeatBehavior = RepeatBehavior.Forever });
        }
        else
        {
            var move = new TranslateTransform();
            WeatherIconHost.RenderTransform = move;
            var vertical = icon is "rain" or "drizzle" or "snow" or "thunder";
            var anim = new DoubleAnimation(-1.6, 1.6, TimeSpan.FromMilliseconds(1300))
            {
                AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever,
                EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut },
            };
            move.BeginAnimation(
                vertical ? TranslateTransform.YProperty : TranslateTransform.XProperty, anim);
        }
    }

    private void AnimateWeatherIcon(string icon)
    {
        WeatherBigIcon.BeginAnimation(OpacityProperty, null);
        WeatherBigIcon.Opacity = 1;
        if (icon == "sunny")
        {
            var rotate = new RotateTransform();
            WeatherBigIcon.RenderTransform = rotate;
            rotate.BeginAnimation(RotateTransform.AngleProperty,
                new DoubleAnimation(0, 360, TimeSpan.FromSeconds(24))
                { RepeatBehavior = RepeatBehavior.Forever });
        }
        else
        {
            var move = new TranslateTransform();
            WeatherBigIcon.RenderTransform = move;
            var vertical = icon is "rain" or "drizzle" or "snow" or "thunder";
            var anim = new DoubleAnimation(-3, 3, TimeSpan.FromMilliseconds(1400))
            {
                AutoReverse = true,
                RepeatBehavior = RepeatBehavior.Forever,
                EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut },
            };
            move.BeginAnimation(
                vertical ? TranslateTransform.YProperty : TranslateTransform.XProperty,
                anim);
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

    private bool _resourceRefreshing;
    private async void RefreshResourcePage()
    {
        if (_resourceRefreshing) return;
        _resourceRefreshing = true;
        try
        {
        // 63：进程枚举/GPU计数放后台线程，页面先开动画不卡
        var data = await Task.Run(() => (
            Cpu: _systemMonitor.GetCpuPercent(),
            Mem: _systemMonitor.GetMemory(),
            Gpu: _processService.GetGpuPercent(),
            Disk: _processService.GetStorage(),
            Procs: _processService.TopProcesses(_sortByCpu)));
        var cpu = data.Cpu;
        var (usedGb, totalGb, memPercent) = data.Mem;
        var gpu = data.Gpu;
        var (diskUsed, diskTotal, diskPercent) = data.Disk;

        PushHistory("cpu", cpu); PushHistory("ram", memPercent);
        PushHistory("gpu", Math.Max(0, gpu)); PushHistory("disk", diskPercent);
        UsageBarsPanel.Children.Clear();
        UsageBarsPanel.Children.Add(UsageCard("CPU", $"{cpu:0}%", "#38BDF8", "cpu"));
        UsageBarsPanel.Children.Add(UsageCard("RAM", $"{memPercent:0}%", "#A78BFA", "ram"));
        UsageBarsPanel.Children.Add(UsageCard("GPU", gpu < 0 ? "—" : $"{gpu:0}%", "#4ADE80", "gpu"));
        UsageBarsPanel.Children.Add(UsageCard("存储", $"{diskPercent:0}%", "#FBBF24", "disk"));

        TopProcessesPanel.Children.Clear();
        foreach (var p in data.Procs)
        {
            var own = p.Name.Contains("WindowsDecorator");
            var grid = new Grid { Margin = new Thickness(10, 6, 10, 6) };
            grid.ColumnDefinitions.Add(new ColumnDefinition());
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(76) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(92) });
            grid.Children.Add(Cell((own ? "● " : "") + p.Name, own ? "#BFE3FF" : "White", 13, 0));
            var cpuCell = Cell($"CPU {p.CpuPercent:0.0}%", "#7DD3FC", 12, 1);
            cpuCell.Typography.NumeralAlignment = FontNumeralAlignment.Tabular;
            grid.Children.Add(cpuCell);
            var memCell = Cell(p.MemoryMb >= 1024
                ? $"{p.MemoryMb / 1024:0.00} GB" : $"{p.MemoryMb:0} MB", "#99FFFFFF", 12, 2);
            memCell.Typography.NumeralAlignment = FontNumeralAlignment.Tabular;
            grid.Children.Add(memCell);
            TopProcessesPanel.Children.Add(new Border
            {
                CornerRadius = new CornerRadius(10),
                Background = own ? Brush("#1F38BDF8") : Brush("#0DFFFFFF"),
                BorderBrush = Brush("#1AFFFFFF"), BorderThickness = new Thickness(0, 0, 0, 1),
                Margin = new Thickness(0, 2, 0, 2), Child = grid,
            });
        }
        }
        catch { }
        finally { _resourceRefreshing = false; }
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

    private static TextBlock Centered(string text, string color, double size)
    {
        var tb = new TextBlock
        {
            Text = text, Foreground = Brush(color), FontSize = size,
            HorizontalAlignment = HorizontalAlignment.Center,
            Margin = new Thickness(0, 2, 0, 2),
        };
        tb.Typography.NumeralAlignment = FontNumeralAlignment.Tabular;
        return tb;
    }

    private static TextBlock Cell(string text, string color, double size, int column)
    {
        var tb = new TextBlock
        {
            Text = text, Foreground = Brush(color), FontSize = size,
            VerticalAlignment = VerticalAlignment.Center,
            TextTrimming = TextTrimming.CharacterEllipsis,
        };
        tb.Typography.NumeralAlignment = FontNumeralAlignment.Tabular;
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
        SettingsPage.Visibility = page == "settings" ? Visibility.Visible : Visibility.Collapsed;
        BackButton.Visibility = page == "main" ? Visibility.Collapsed : Visibility.Visible;
        if (BackButton.Visibility == Visibility.Visible) FadeTo(BackButton, true);
        UpdateClockPlacement();
        // 子页面时隐藏左上角天气，给返回箭头让位，避免重叠冲突
        WeatherIconHost.Visibility = page == "main"
            ? Visibility.Visible : Visibility.Collapsed;
        WeatherCapsuleText.Visibility = page == "main" && _displayMode == 0 && !_lyricMode
            ? Visibility.Visible : Visibility.Collapsed;
        if (WeatherCapsuleText.Visibility == Visibility.Visible)
        {
            WeatherCapsuleText.BeginAnimation(OpacityProperty, null);
            WeatherCapsuleText.Opacity = 1;
        }
        SettingsButton.Visibility = page == "main" && _expanded ? Visibility.Visible : Visibility.Collapsed;
        if (SettingsButton.Visibility == Visibility.Visible && !_animating)
            FadeTo(SettingsButton, true);
        if (page != "resource") SortPopupCard.Visibility = Visibility.Collapsed;
        if (page == "resource") RefreshResourcePage();
        if (_expanded)
            AnimateTo(ExpandedWidth, page == "main" ? MainHeight : DetailHeight, 36, 8, 1);
    }

    private void UpdateClockPlacement()
    {
        // 详情页或紧凑时间胶囊：时间居中，避免错位/与返回箭头重叠
        if (_expanded && _page != "main")
        {
            Grid.SetColumn(ClockText, 0);
            Grid.SetColumnSpan(ClockText, 5);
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

    private void Settings_Click(object sender, RoutedEventArgs e) => ShowPage("settings");

    private void Back_Click(object sender, RoutedEventArgs e) => ShowPage("main");

    // ---------- 展开 / 收起 / 布局 ----------
    private void Capsule_MouseLeftButtonUp(object sender, MouseButtonEventArgs e)
    {
        if (_displayMode == 2) return;
        // 岛内拖动（逐小时横拖/滚动）抬起时不切换展开/收起
        var upPoint = e.GetPosition(Capsule);
        if (_suppressCapsuleToggle ||
            Math.Abs(upPoint.X - _capsuleDownPoint.X) > 6 ||
            Math.Abs(upPoint.Y - _capsuleDownPoint.Y) > 6)
        {
            _suppressCapsuleToggle = false;
            return;
        }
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
            var hadWarning = ActiveWarning is not null;
            SetExpanded(true);
            // 小胶囊上有天气提醒时，点击直达天气详情页并关闭提醒（25：不常驻）
            if (hadWarning)
            {
                _settings.Settings.DismissedWarning = _weather!.Warning!;
                _settings.Settings.DismissedWarningDate =
                    DateTime.Now.ToString("yyyy-MM-dd");
                _settings.Save();
                // 立刻恢复胶囊天气显示，歌词随后按优先级回来
                WeatherIconHost.Content = WeatherIcons.Create(_weather.Icon, 22);
                AnimateCapsuleWeatherIcon(_weather.Icon);
                WeatherCapsuleText.Text = $"{_weather.TempC:0}°C {_weather.Description}";
                WeatherCapsuleText.Foreground = Brush("White");
                ShowPage("weather");
                UpdateGreeting();
            }
            return;
        }
        // 58：展开时点岛内空白不做任何事，收起只靠点岛外/快捷键/悬停离开
    }

    private void SetExpanded(bool expanded)
    {
        if (_expanded == expanded) return;
        _expanded = expanded;
        if (expanded)
        {
            // 先淡出音符、齿轮等动画末段再淡入，避免过渡中在右上角重叠
            FadeTo(MusicNoteText, false);
            PowerNoticePanel.Visibility = Visibility.Collapsed;
            _powerNoticeUntil = DateTime.MinValue;
            UpdateDateBattery();
            UpdateTopInfoVisibility(fadeIn: true);
            SettingsButton.Opacity = 0;
            CapsuleLyricCanvas.Visibility = Visibility.Collapsed;
            WeatherCapsuleText.Visibility = Visibility.Visible;
            WeatherCapsuleText.BeginAnimation(OpacityProperty, null);
            WeatherCapsuleText.Opacity = 1;
            InnerGrid.Margin = new Thickness(18, 10, 18, 12);
            // 79：展开时顶部栏加高，日期两行+电量圆环完整显示不截断
            TopBarGrid.BeginAnimation(HeightProperty,
                new DoubleAnimation(42, TimeSpan.FromMilliseconds(240))
                { EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut } });
            ExpandedPanel.Visibility = Visibility.Visible;
            ShowPage("main");
            AnimateTo(ExpandedWidth, MainHeight, 36, 8, 1);
        }
        else
        {
            // 齿轮/返回先淡出再收起，音符等收起完成才回来，永不重叠
            FadeTo(SettingsButton, false);
            FadeTo(BackButton, false);
            // 80：日期/电量只在大岛，收起瞬间立刻隐藏，绝不漏到小胶囊与歌词重叠
            TopInfoPanel.BeginAnimation(OpacityProperty, null);
            TopInfoPanel.Opacity = 0;
            TopInfoPanel.Visibility = Visibility.Collapsed;
            TopBarGrid.BeginAnimation(HeightProperty,
                new DoubleAnimation(24, TimeSpan.FromMilliseconds(200))
                { EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut } });
            UpdateCapsuleLayout(animate: true);
        }
    }

    private double MeasureTextWidth(string text, double fontSize, bool semiBold = false)
    {
        if (string.IsNullOrEmpty(text)) return 0;
        var ft = new FormattedText(text, System.Globalization.CultureInfo.CurrentCulture,
            FlowDirection.LeftToRight,
            new Typeface(new FontFamily("Microsoft YaHei UI, Segoe UI"),
                FontStyles.Normal, semiBold ? FontWeights.SemiBold : FontWeights.Normal,
                FontStretches.Normal),
            fontSize, Brushes.White, VisualTreeHelper.GetDpi(this).PixelsPerDip);
        return ft.Width;
    }

    private static void FadeTo(UIElement element, bool show)
    {
        if (show)
        {
            element.Visibility = Visibility.Visible;
            element.BeginAnimation(OpacityProperty,
                new DoubleAnimation(1, TimeSpan.FromMilliseconds(220))
                { EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut } });
        }
        else if (element.Visibility == Visibility.Visible)
        {
            var anim = new DoubleAnimation(0, TimeSpan.FromMilliseconds(180))
            { EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut } };
            anim.Completed += (_, _) =>
            {
                if (element.Opacity <= 0.01) element.Visibility = Visibility.Collapsed;
            };
            element.BeginAnimation(OpacityProperty, anim);
        }
    }

    private void UpdateCapsuleLayout(bool animate = false)
    {
        if (_expanded || _displayMode == 2) return;
        // 80：小胶囊永不显示日期/电量（防淡出动画被打断残留）
        TopInfoPanel.BeginAnimation(OpacityProperty, null);
        TopInfoPanel.Opacity = 0;
        TopInfoPanel.Visibility = Visibility.Collapsed;
        // 防重叠优先级：歌词 > 天气文字；歌词出现时天气文字淡出只留图标，不互相遮挡
        // 82：优先级 预警 > 插电/断电通知 > 歌词
        var wantNotice = _displayMode == 0 && DateTime.Now < _powerNoticeUntil &&
                         ActiveWarning is null;
        if (!wantNotice && PowerNoticePanel.Visibility == Visibility.Visible &&
            (DateTime.Now >= _powerNoticeUntil || ActiveWarning is not null))
            PowerNoticePanel.Visibility = Visibility.Collapsed;
        var wantLyric = !wantNotice && _displayMode == 0 && _settings.Settings.LyricOnIsland &&
                        (!_settings.Settings.WarningTopPriority || ActiveWarning is null) &&
                        _media is { IsPlaying: true } && !string.IsNullOrEmpty(_currentLyric);
        var lyricChanged = wantLyric != _lyricMode;
        _lyricMode = wantLyric;

        FadeTo(WeatherCapsuleText, !wantLyric && !wantNotice && _displayMode != 1);
        WeatherIconHost.Visibility = Visibility.Visible; // 29：最小胶囊也带天气图标
        CapsuleLyricCanvas.Visibility = wantLyric ? Visibility.Visible : Visibility.Collapsed;
        if (wantLyric) CapsuleLyricCanvas.Opacity = 1;
        InnerGrid.Margin = _displayMode == 1
            ? new Thickness(8, 2, 8, 2)
            : new Thickness(18, 10, 18, 12);
        if (_displayMode == 1)
        {
            MusicNoteText.Visibility = Visibility.Collapsed;
            CapsuleLyricCanvas.Visibility = Visibility.Collapsed;
        }
        CapsuleLyricText.Text = wantLyric ? _currentLyric : "";
        ClockText.Margin = _displayMode == 1
            ? new Thickness(6, 0, 0, 0)
            : new Thickness(wantLyric ? 8 : 14, 0, wantLyric ? 12 : 14, 0);

        // 小胶囊宽度按内容自适应：量出各段文字宽 + 间距，夹在合理范围
        double w, h, r, top;
        if (_displayMode == 1)
        {
            // 时间 + 天气图标（29），宽度按时间文字自适应
            w = 16 + 22 + 6 + MeasureTextWidth(ClockText.Text, 15, true) + 16;
            h = CompactHeight; r = 15; top = 8;
        }
        else
        {
            var content = 36 /*左右内边距*/
                + 22
                + (wantLyric || wantNotice ? 0 : 6 + MeasureTextWidth(WeatherCapsuleText.Text, 13, true))
                + ClockText.Margin.Left + MeasureTextWidth(ClockText.Text, 15, true)
                + ClockText.Margin.Right
                + (wantNotice
                    ? 26 + 7 + MeasureTextWidth(PowerNoticeText.Text, 13, true)
                    : wantLyric
                    ? Math.Clamp(MeasureTextWidth(_currentLyric ?? "", 13), 60, 300)
                    : 0)
                + (_media is { IsPlaying: true }
                    ? 11 + MeasureTextWidth("♪", 17) : 0);
            w = Math.Clamp(content, 210, 520);
            h = CollapsedHeight; r = 23; top = 12;
        }

        if (wantLyric)
            CapsuleLyricCanvas.Width = Math.Clamp(
                MeasureTextWidth(_currentLyric ?? "", CapsuleLyricText.FontSize), 60, 300);
        UpdateClockPlacement();
        if (animate || lyricChanged || Math.Abs(Capsule.Width - w) > 2)
            AnimateTo(w, h, r, top, 1);
    }

    // ---------- 播放器可见性 / 多音乐软件选择 / 音量亮度 ----------
    private string _selectorKey = "";

    private async Task UpdatePlayerVisibilityAsync()
    {
        var sessions = await _mediaService.GetMusicSessionsAsync();
        var visible = sessions.Count > 0 || MediaService.IsMusicAppRunning();
        if (visible != _playerVisible)
        {
            _playerVisible = visible;
            PlayerRow.Visibility = visible ? Visibility.Visible : Visibility.Collapsed;
            MediaAppText.Visibility = visible ? Visibility.Visible : Visibility.Collapsed;
            if (_expanded && _page == "main")
                AnimateTo(ExpandedWidth, MainHeight, 36, 8, 1);
        }

        // 多个音乐软件同时在跑：显示选择器（小圆角标签）
        var key = string.Join(",", sessions.Select(x => x.AppId)) +
                  "|" + (_mediaService.SelectedAppId ?? "");
        if (key == _selectorKey) return;
        _selectorKey = key;
        MusicAppSelector.Children.Clear();
        MusicAppSelector.Visibility = sessions.Count > 1
            ? Visibility.Visible : Visibility.Collapsed;
        foreach (var session in sessions)
        {
            var selected = _mediaService.SelectedAppId == session.AppId ||
                           (_mediaService.SelectedAppId is null &&
                            _media?.AppName == session.AppName);
            var chip = new Button
            {
                Style = (Style)Resources["PillButton"],
                Content = session.AppName + (session.IsPlaying ? " ♪" : ""),
                Margin = new Thickness(0, 0, 8, 0),
                Padding = new Thickness(12, 4, 12, 4),
                Background = Brush(selected ? "#4ADE80" : "#2EFFFFFF"),
                Foreground = Brush(selected ? "#0B1F14" : "White"),
                BorderThickness = new Thickness(0),
                Cursor = Cursors.Hand,
                FontSize = 12,
                Tag = session.AppId,
            };
            chip.Click += async (_, _) =>
            {
                _mediaService.SelectedAppId = (string)chip.Tag;
                _mediaService.SelectorLocked = _settings.Settings.MusicSelectorLock;
                _selectorKey = "";
                await RefreshFastAsync();
            };
            MusicAppSelector.Children.Add(chip);
        }
    }

    private int _sliderSyncCount;

    private void SyncSystemSliders()
    {
        if (!_expanded || _page != "main") return;
        var volume = _systemControls.GetVolumePercent();
        if (volume is not null) SyncSliderValue(VolumeSlider, VolumeText, volume.Value);
        else { VolumeSlider.IsEnabled = false; VolumeText.Text = "--%"; }
        // 亮度靠 WMI 事件实时推送；这里只在展开时偶尔全量校准一次
        if (++_sliderSyncCount % 10 == 1)
        {
            var brightness = _systemControls.GetBrightnessPercent();
            if (brightness is not null)
                SyncSliderValue(BrightnessSlider, BrightnessText, brightness.Value);
            else { BrightnessSlider.IsEnabled = false; BrightnessText.Text = "--%"; }
        }
    }

    private void VolumeSlider_Changed(object sender,
        RoutedPropertyChangedEventArgs<double> e)
    {
        if (_syncingSliders || !IsLoaded) return;
        VolumeText.Text = $"{e.NewValue:0}%";
        _systemControls.SetVolumePercent(e.NewValue);
    }

    private void BrightnessSlider_Changed(object sender,
        RoutedPropertyChangedEventArgs<double> e)
    {
        if (_syncingSliders || !IsLoaded) return;
        BrightnessText.Text = $"{e.NewValue:0}%";
        _systemControls.SetBrightnessPercent(e.NewValue);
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

            if (mode == 2 && _hotkeySummoned &&
                _settings.Settings.HotkeyOverridesFullscreen) mode = 0;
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
            if (!_expanded)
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

        // 42：欠阻尼弹簧，轻微过冲回弹（岛仔式弹性）；弹性可在设置调
        const double stiffness = 215;
        var damping = 29 - 15 * Math.Clamp(_settings.Settings.Elasticity, 0, 1);
        // 64：子步积分（每步≤1/240s），高弹性+高刷下弹簧不发散、末态稳定
        var steps = Math.Max(1, (int)Math.Ceiling(dt / (1.0 / 240)));
        var h = dt / steps;
        for (var i = 0; i < steps; i++)
        {
            var force = stiffness * (1 - _springX) - damping * _springV;
            _springV += force * h;
            _springX += _springV * h;
        }
        // 46/48：高弹性过冲夹紧，尺寸永不为负/消失；超时强制收尾
        var p = Math.Clamp(_springX, -0.06, 1.10);
        var t = Math.Clamp(p, 0, 1);

        Capsule.Width = Math.Max(60, Lerp(_fromW, _toW, p));
        Capsule.Height = Math.Max(28, Lerp(_fromH, _toH, p));
        Capsule.CornerRadius = new CornerRadius(Math.Max(0, Lerp(_fromR, _toR, p)));
        Capsule.Margin = new Thickness(0, Lerp(_fromTop, _toTop, p), 0, 0);
        Capsule.Opacity = Math.Clamp(Lerp(_fromOpacity, _toOpacity, t), 0, 1);
        UpdateCapsuleClip();
        UpdateWindowRegion();

        var contentP = Math.Clamp((t - 0.1) / 0.9, 0, 1);
        ExpandedPanel.Opacity = _expanded ? contentP : 1 - contentP;
        var scale = _expanded ? Lerp(0.96, 1.0, EaseOutCubic(contentP))
                              : Lerp(1.0, 0.96, EaseOutCubic(contentP));
        ExpandedScale.ScaleX = scale;
        ExpandedScale.ScaleY = scale;

        if ((Math.Abs(1 - _springX) < 0.002 && Math.Abs(_springV) < 0.03) ||
            _animClock.ElapsedMilliseconds > 1400)
        {
            CompositionTarget.Rendering -= OnRenderingFrame;
            _animating = false;
            ExpandedPanel.CacheMode = null;
            Capsule.Width = _toW; Capsule.Height = _toH;
            Capsule.CornerRadius = new CornerRadius(_toR);
            Capsule.Margin = new Thickness(0, _toTop, 0, 0);
            Capsule.Opacity = _toOpacity;
            // 48：收起落点必须可见（隐藏/全屏除外），防弹簧末态透明卡死
            if (!_expanded && !_islandHidden && _displayMode != 2)
            {
                Capsule.Opacity = 1;
                Capsule.Visibility = Visibility.Visible;
                Capsule.IsHitTestVisible = true;
            }
            PositionIsland();
            UpdateCapsuleClip();
            UpdateWindowRegion();
            if (!_expanded)
            {
                ExpandedPanel.Visibility = Visibility.Collapsed;
                SettingsButton.Visibility = Visibility.Collapsed;
                BackButton.Visibility = Visibility.Collapsed;
                if (_media is { IsPlaying: true } && _displayMode == 0)
                {
                    MusicNoteText.Visibility = Visibility.Visible;
                    MusicNoteText.BeginAnimation(OpacityProperty,
                        new DoubleAnimation(0.45, 1.0, TimeSpan.FromMilliseconds(650))
                        {
                            AutoReverse = true,
                            RepeatBehavior = RepeatBehavior.Forever,
                            EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut },
                        });
                }
            }
            else if (_page == "main")
            {
                SettingsButton.Visibility = Visibility.Visible;
                FadeTo(SettingsButton, true);
            }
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
        await RefreshFastAsync();
    }

    private async void Next_Click(object sender, RoutedEventArgs e)
    {
        await _mediaService.NextAsync();
        await Task.Delay(500);
        await RefreshFastAsync();
    }

    private async void Previous_Click(object sender, RoutedEventArgs e)
    {
        await _mediaService.PreviousAsync();
        await Task.Delay(500);
        await RefreshFastAsync();
    }

    private async void Shuffle_Click(object sender, RoutedEventArgs e)
    {
        if (_media?.Shuffle is bool current)
            await _mediaService.ToggleShuffleAsync(current);
        await Task.Delay(300);
        await RefreshFastAsync();
    }

    private async void Repeat_Click(object sender, RoutedEventArgs e)
    {
        if (_media?.RepeatMode is { } current)
            await _mediaService.CycleRepeatAsync(current);
        await Task.Delay(300);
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
        _settings.Save();
        ApplyAccent();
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
        var centerX = (SystemParameters.PrimaryScreenWidth / 2 +
                       _settings.Settings.IslandOffsetX) * dpi.DpiScaleX;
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

    // ---------- 平滑滚动（逐帧插值，满帧跟随） ----------
    private readonly Dictionary<ScrollViewer, double> _scrollTargets = new();
    private readonly HashSet<ScrollViewer> _scrollAnimating = new();

    private void WireSmoothScroll(ScrollViewer viewer)
    {
        viewer.PreviewMouseWheel += (_, e) =>
        {
            // 逐小时横向区上滚轮转横向，不拦截给外层
            var node = e.OriginalSource as DependencyObject;
            while (node is not null && node != viewer)
            {
                if (node == HourlyScroll) return;
                node = VisualTreeHelper.GetParent(node);
            }
            e.Handled = true;
            var target = _scrollTargets.TryGetValue(viewer, out var t)
                ? t : viewer.VerticalOffset;
            target = Math.Clamp(target - e.Delta * 0.9, 0, viewer.ScrollableHeight);
            _scrollTargets[viewer] = target;
            if (_scrollAnimating.Add(viewer))
                CompositionTarget.Rendering += SmoothScrollStep;
        };
    }

    private void SmoothScrollStep(object? sender, EventArgs e)
    {
        foreach (var viewer in _scrollAnimating.ToList())
        {
            var target = Math.Clamp(_scrollTargets[viewer], 0, viewer.ScrollableHeight);
            var next = viewer.VerticalOffset +
                       (target - viewer.VerticalOffset) * 0.22;
            if (Math.Abs(target - next) < 0.5)
            {
                viewer.ScrollToVerticalOffset(target);
                _scrollAnimating.Remove(viewer);
            }
            else viewer.ScrollToVerticalOffset(next);
        }
        if (_scrollAnimating.Count == 0)
            CompositionTarget.Rendering -= SmoothScrollStep;
    }

    // ---------- 逐小时横向拖动 + 滚轮 ----------
    private bool _hourlyDragging;
    private Point _hourlyDragStart;
    private double _hourlyStartOffset;

    private void WireHourlyDrag()
    {
        HourlyScroll.PreviewMouseLeftButtonDown += (_, e) =>
        {
            _hourlyDragging = true;
            _hourlyDragStart = e.GetPosition(HourlyScroll);
            _hourlyStartOffset = HourlyScroll.HorizontalOffset;
            HourlyScroll.CaptureMouse();
        };
        HourlyScroll.PreviewMouseMove += (_, e) =>
        {
            if (!_hourlyDragging) return;
            var dx = e.GetPosition(HourlyScroll).X - _hourlyDragStart.X;
            if (Math.Abs(dx) > 4) _suppressCapsuleToggle = true;
            HourlyScroll.ScrollToHorizontalOffset(
                Math.Clamp(_hourlyStartOffset - dx, 0, HourlyScroll.ScrollableWidth));
        };
        HourlyScroll.PreviewMouseLeftButtonUp += (_, _) =>
        {
            _hourlyDragging = false;
            HourlyScroll.ReleaseMouseCapture();
        };
        HourlyScroll.PreviewMouseWheel += (_, e) =>
        {
            e.Handled = true;
            HourlyScroll.ScrollToHorizontalOffset(Math.Clamp(
                HourlyScroll.HorizontalOffset - e.Delta * 0.9,
                0, HourlyScroll.ScrollableWidth));
        };
    }

    // 74：资源页拖拽滚动（滚轮走 WireSmoothScroll）
    private bool _resourceDragging;
    private Point _resourceDragStart;
    private double _resourceStartOffset;
    private void WireResourceDrag()
    {
        ResourcePage.PreviewMouseLeftButtonDown += (_, e) =>
        {
            if (e.OriginalSource is DependencyObject src)
            {
                var node = src;
                while (node is not null && node != ResourcePage)
                {
                    if (node is System.Windows.Controls.Primitives.ButtonBase) return;
                    node = VisualTreeHelper.GetParent(node);
                }
            }
            _resourceDragging = true;
            _resourceDragStart = e.GetPosition(ResourcePage);
            _resourceStartOffset = ResourcePage.VerticalOffset;
        };
        ResourcePage.PreviewMouseMove += (_, e) =>
        {
            if (!_resourceDragging || e.LeftButton != MouseButtonState.Pressed) return;
            var dy = e.GetPosition(ResourcePage).Y - _resourceDragStart.Y;
            if (Math.Abs(dy) > 4)
            {
                _suppressCapsuleToggle = true;
                ResourcePage.CaptureMouse();
            }
            var target = Math.Clamp(_resourceStartOffset - dy, 0,
                ResourcePage.ScrollableHeight);
            ResourcePage.ScrollToVerticalOffset(target);
            _scrollTargets[ResourcePage] = target;
        };
        ResourcePage.PreviewMouseLeftButtonUp += (_, _) =>
        {
            _resourceDragging = false;
            ResourcePage.ReleaseMouseCapture();
        };
    }

    // ---------- 岛内拖动不收起：按下位置与抬起位移 ----------
    private Point _capsuleDownPoint;
    private bool _suppressCapsuleToggle;

    private bool _draggingIsland;
    private double _dragStartScreenX;
    private double _dragStartOffset;

    private void Capsule_PreviewMouseLeftButtonDown(object sender, MouseButtonEventArgs e)
    {
        // 81：排序弹层开着时，点岛内其他地方收回（点排序按钮本身走开关逻辑，点选项走选中关闭）
        if (SortPopupCard.Visibility == Visibility.Visible)
        {
            var node = e.OriginalSource as DependencyObject;
            var inside = false;
            while (node is not null && node != Capsule)
            {
                if (node == SortPopupCard || node == SortButton) { inside = true; break; }
                node = VisualTreeHelper.GetParent(node);
            }
            if (!inside) SortPopupCard.Visibility = Visibility.Collapsed;
        }
        _capsuleDownPoint = e.GetPosition(Capsule);
        _suppressCapsuleToggle = false;
        // 50/54：拖动改横向位置（开关可关）；只在收起胶囊上拖，避免和岛内操作打架
        if (_settings.Settings.DragPositionEnabled && !_expanded &&
            _displayMode != 2)
        {
            _draggingIsland = false;
            _dragStartScreenX = PointToScreen(e.GetPosition(this)).X;
            _dragStartOffset = _settings.Settings.IslandOffsetX;
            Capsule.MouseMove += Capsule_DragMove;
            Capsule.MouseLeftButtonUp += Capsule_DragEnd;
        }
    }

    private void Capsule_DragMove(object sender, MouseEventArgs e)
    {
        if (e.LeftButton != MouseButtonState.Pressed) return;
        var dpi = VisualTreeHelper.GetDpi(this);
        var dx = (PointToScreen(e.GetPosition(this)).X - _dragStartScreenX) /
                 dpi.DpiScaleX;
        if (!_draggingIsland && Math.Abs(dx) < 6) return;
        if (!_draggingIsland)
        {
            _draggingIsland = true;
            Capsule.CaptureMouse(); // 捕获后不丢拖、不闪烁
        }
        _suppressCapsuleToggle = true;
        // 只改窗口 Left，不触发布局重算，逐帧跟随
        _settings.Settings.IslandOffsetX =
            Math.Clamp(_dragStartOffset + dx, -300, 300);
        PositionIsland();
    }

    private void Capsule_DragEnd(object sender, MouseButtonEventArgs e)
    {
        Capsule.MouseMove -= Capsule_DragMove;
        Capsule.MouseLeftButtonUp -= Capsule_DragEnd;
        if (_draggingIsland)
        {
            Capsule.ReleaseMouseCapture();
            _draggingIsland = false;
            _settings.Save();
        }
    }

    // ---------- 四角透明：圆角 Clip 随动画同步 ----------
    private void UpdateCapsuleClip()
    {
        var r = Capsule.CornerRadius.TopLeft;
        Capsule.Clip = new RectangleGeometry(
            new Rect(0, 0, Capsule.Width, Capsule.Height), r, r);
        HighlightBorder.CornerRadius = Capsule.CornerRadius;
    }

    // ---------- 音量/亮度滑杆同步（事件回调入口） ----------
    private void SyncSliderValue(Slider slider, TextBlock label, double value)
    {
        _syncingSliders = true;
        try
        {
            slider.IsEnabled = true;
            // 用户正拖着滑杆时不回写，避免和手指打架
            if (!slider.IsMouseCaptureWithin &&
                Math.Abs(slider.Value - value) > 0.01) slider.Value = value;
            label.Text = $"{value:0}%";
        }
        finally { _syncingSliders = false; }
    }

    // ---------- 问候语 / 提醒 ----------
    private void GreetingBox_TextChanged(object sender, TextChangedEventArgs e)
    {
        if (GreetingPlaceholder is not null)
            GreetingPlaceholder.Visibility = string.IsNullOrEmpty(GreetingBox.Text)
                ? Visibility.Visible : Visibility.Collapsed;
    }

    private void GreetingBox_LostFocus(object sender, RoutedEventArgs e)
    {
        _settings.Settings.GreetingText = GreetingBox.Text.Trim();
        _settings.Save();
        UpdateGreeting();
    }

    private void GreetingBox_KeyDown(object sender, KeyEventArgs e)
    {
        if (e.Key != Key.Enter) return;
        e.Handled = true;
        _settings.Settings.GreetingText = GreetingBox.Text.Trim();
        _settings.Save();
        UpdateGreeting();
        Keyboard.ClearFocus();
    }

    private void UpdateGreeting()
    {
        var custom = _settings.Settings.GreetingText;
        if (!string.IsNullOrWhiteSpace(custom))
        {
            GreetingText.Text = custom;
            return;
        }
        var now = DateTime.Now;
        var hello = now.Hour switch
        {
            < 6 => "夜深了",
            < 9 => "早上好",
            < 12 => "上午好",
            < 14 => "中午好",
            < 18 => "下午好",
            < 23 => "晚上好",
            _ => "夜深了",
        };
        var tips = new List<string>();
        if (_weather is not null)
        {
            if (ActiveWarning is not null) tips.Add(ActiveWarning);
            else if (_weather.PrecipProbMax >= 50)
                tips.Add($"今天降水概率 {_weather.PrecipProbMax}%，记得带伞");
            else if (_weather.Aqi is >= 151)
                tips.Add($"空气 AQI {_weather.Aqi}，出门戴口罩");
            else if (_weather.TempC <= 5) tips.Add("天冷注意保暖");
            else if (_weather.TempC >= 32) tips.Add("高温多喝水");
            if (_weather.SunsetTime is { } sunset &&
                sunset > now && sunset - now < TimeSpan.FromHours(1))
                tips.Add($"日落 {sunset:HH:mm}");
            else if (_weather.SunriseTime is { } sunrise &&
                     sunrise > now && sunrise - now < TimeSpan.FromHours(1))
                tips.Add($"日出 {sunrise:HH:mm}");
        }
        if (now.Hour >= 23 || now.Hour < 5) tips.Add("早点休息");
        GreetingText.Text = tips.Count > 0
            ? $"{hello} · {string.Join(" · ", tips)}"
            : $"{hello}，今天也要顺利";
    }

    private static void PressScale(UIElement element, double target)
    {
        element.RenderTransformOrigin = new Point(0.5, 0.5);
        if (element.RenderTransform is not ScaleTransform scale || scale.IsFrozen)
        {
            scale = new ScaleTransform(1, 1);
            element.RenderTransform = scale;
        }
        var anim = new DoubleAnimation(target, TimeSpan.FromMilliseconds(140))
        { EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut } };
        scale.BeginAnimation(ScaleTransform.ScaleXProperty, anim);
        scale.BeginAnimation(ScaleTransform.ScaleYProperty, anim);
    }


    // ---------- 30-45：悬停展开 / 位置缩放 / 托盘 / 热键 / 强调色 / 跑马灯 ----------
    private bool _sortByCpu;
    private bool _hotkeySummoned;
    private Color _albumAccent = Color.FromRgb(0x4A, 0xDE, 0x80);
    private System.Windows.Forms.NotifyIcon? _trayIcon;
    private DispatcherTimer? _hoverTimer;

    private void SortButton_Click(object sender, RoutedEventArgs e)
    {
        if (SortPopupCard.Visibility == Visibility.Visible)
        { SortPopupCard.Visibility = Visibility.Collapsed; return; }
        SortPopupCard.Background = new SolidColorBrush(Color.FromArgb(0xF2,
            _currentIslandColor.R, _currentIslandColor.G, _currentIslandColor.B));
        SortCpuButton.Background = _sortByCpu
            ? (Brush)Resources["AccentBrush"] : Brush("#2EFFFFFF");
        SortMemButton.Background = !_sortByCpu
            ? (Brush)Resources["AccentBrush"] : Brush("#2EFFFFFF");
        SortPopupCard.Visibility = Visibility.Visible;
        // 47：弹层弹簧弹出（过冲回稳），与岛弹性一致
        SortPopupScale.BeginAnimation(ScaleTransform.ScaleXProperty,
            new DoubleAnimation(0.7, 1, TimeSpan.FromMilliseconds(320))
            { EasingFunction = new BackEase { EasingMode = EasingMode.EaseOut, Amplitude = 0.55 } });
        SortPopupScale.BeginAnimation(ScaleTransform.ScaleYProperty,
            new DoubleAnimation(0.7, 1, TimeSpan.FromMilliseconds(320))
            { EasingFunction = new BackEase { EasingMode = EasingMode.EaseOut, Amplitude = 0.55 } });
        SortPopupCard.BeginAnimation(OpacityProperty,
            new DoubleAnimation(0, 1, TimeSpan.FromMilliseconds(180)));
    }
    private void SortCpu_Click(object sender, RoutedEventArgs e)
    { _sortByCpu = true; SortPopupCard.Visibility = Visibility.Collapsed; RefreshResourcePage(); }
    private void SortMem_Click(object sender, RoutedEventArgs e)
    { _sortByCpu = false; SortPopupCard.Visibility = Visibility.Collapsed; RefreshResourcePage(); }

    private void PositionIsland()
    {
        // 31/32：按工作区居中 + 用户横向偏移，DPI 变化时重定位并夹紧
        var work = SystemParameters.WorkArea;
        Left = Math.Clamp(work.Left + (work.Width - Width) / 2 +
                          _settings.Settings.IslandOffsetX,
                          work.Left - Width / 2, work.Right - Width / 2);
        Top = work.Top;
    }

    private void ApplyIslandTransform()
    {
        // 31/44：整体等比缩放（含字体图标）；胶囊自适应宽度在缩放前计算
        var scale = Math.Clamp(_settings.Settings.IslandScale, 0.85, 1.12);
        Capsule.LayoutTransform = new ScaleTransform(scale, scale);
        PositionIsland();
    }

    private void Capsule_MouseEnter(object sender, MouseEventArgs e)
    {
        if (_settings.Settings.ExpandMode != "hover" || _islandHidden ||
            _displayMode == 2) return; // 44：隐藏态悬停只呼出胶囊，不直接展开
        _hoverTimer?.Stop();
        _hoverTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(280) };
        _hoverTimer.Tick += (_, _) =>
        {
            _hoverTimer?.Stop();
            if (Capsule.IsMouseOver && !_expanded) SetExpanded(true);
        };
        _hoverTimer.Start();
    }

    private void Capsule_MouseLeave(object sender, MouseEventArgs e)
    {
        _hoverTimer?.Stop();
        if (_settings.Settings.ExpandMode != "hover" || !_expanded) return;
        if (_page == "settings") return; // 设置页不因移开误收
        _hoverTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(650) };
        _hoverTimer.Tick += (_, _) =>
        {
            _hoverTimer?.Stop();
            if (!Capsule.IsMouseOver && _expanded) SetExpanded(false);
        };
        _hoverTimer.Start();
    }

    private void ToggleIsland_Click(object sender, RoutedEventArgs e) => ToggleIsland();

    private void ToggleIsland()
    {
        if (_islandHidden || Capsule.Opacity < 0.05)
        {
            _islandHidden = false;
            _hoverSummoned = false;
            Capsule.IsHitTestVisible = true;
            UpdateCapsuleLayout(animate: true);
        }
        else if (_expanded) SetExpanded(false);
        else
        {
            _islandHidden = true;
            AnimateTo(Capsule.Width, Capsule.Height, Capsule.CornerRadius.TopLeft,
                Capsule.Margin.Top, 0);
            Capsule.IsHitTestVisible = false;
        }
    }

    private void OpenSettings_Click(object sender, RoutedEventArgs e)
    {
        _islandHidden = false;
        Capsule.IsHitTestVisible = true;
        if (!_expanded) SetExpanded(true);
        ShowPage("settings");
    }

    private void SetupTrayIcon()
    {
        try
        {
            _trayIcon = new System.Windows.Forms.NotifyIcon
            {
                Icon = System.Drawing.SystemIcons.Application,
                Text = "Windows Decorator",
                Visible = true,
            };
            var menu = new System.Windows.Forms.ContextMenuStrip();
            menu.Items.Add("显示/隐藏灵动岛", null, (_, _) =>
                Dispatcher.BeginInvoke(ToggleIsland));
            menu.Items.Add("打开设置", null, (_, _) =>
                Dispatcher.BeginInvoke(() => OpenSettings_Click(this, new RoutedEventArgs())));
            menu.Items.Add("退出", null, (_, _) =>
                Dispatcher.BeginInvoke(() => Application.Current.Shutdown()));
            _trayIcon.ContextMenuStrip = menu;
            _trayIcon.DoubleClick += (_, _) => Dispatcher.BeginInvoke(ToggleIsland);
            Closing += (_, _) => { _trayIcon.Visible = false; _trayIcon.Dispose(); };
        }
        catch { }
    }

    [DllImport("user32.dll")]
    private static extern bool RegisterHotKey(IntPtr hWnd, int id, uint modifiers, uint vk);
    [DllImport("user32.dll")]
    private static extern bool UnregisterHotKey(IntPtr hWnd, int id);

    private void SetupHotkey()
    {
        try
        {
            var hwnd = new System.Windows.Interop.WindowInteropHelper(this).Handle;
            if (!RegisterHotKey(hwnd, 0xD001, _settings.Settings.HotkeyModifiers,
                    _settings.Settings.HotkeyVk))
                HotkeyConflictText.Text =
                    $"快捷键 {_settings.Settings.HotkeyText} 注册失败，可能与其他应用冲突，请在设置里重新录制。";
            var source = System.Windows.Interop.HwndSource.FromHwnd(hwnd);
            source?.AddHook((IntPtr h, int msg, IntPtr w, IntPtr l, ref bool handled) =>
            {
                if (msg == 0x0312 && w.ToInt32() == 0xD001)
                {
                    handled = true;
                    _hotkeySummoned = !_expanded;
                    if (_displayMode == 2 && _settings.Settings.HotkeyOverridesFullscreen)
                    {
                        _displayMode = 0;
                        Capsule.IsHitTestVisible = true;
                    }
                    if (_islandHidden) ToggleIsland();
                    else SetExpanded(!_expanded);
                    if (!_expanded) _hotkeySummoned = false;
                }
                return IntPtr.Zero;
            });
            Closing += (_, _) => UnregisterHotKey(hwnd, 0xD001);
        }
        catch { }
    }

    // ---------- 77：大岛顶部日期/农历/节日 + 电量圆环 ----------
    private string _dateInfoKey = "";
    private int _batteryPercent = -1;
    private bool _batteryCharging;
    private bool _hasBattery;
    private bool _batteryInitialized;
    private DateTime _powerNoticeUntil = DateTime.MinValue;
    private DispatcherTimer? _powerNoticeTimer;

    private void UpdateTopInfoVisibility(bool fadeIn = false)
    {
        var s = _settings.Settings;
        DateInfoPanel.Visibility = s.ShowDateInfo
            ? Visibility.Visible : Visibility.Collapsed;
        BatteryRing.Visibility = s.ShowBattery && _hasBattery
            ? Visibility.Visible : Visibility.Collapsed;
        var show = _expanded && (s.ShowDateInfo || (s.ShowBattery && _hasBattery));
        if (show && fadeIn) FadeTo(TopInfoPanel, true);
        else TopInfoPanel.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
        if (show) TopInfoPanel.Opacity = fadeIn ? TopInfoPanel.Opacity : 1;
    }

    private void UpdateDateBattery()
    {
        var now = DateTime.Now;
        var key = now.ToString("yyyy-MM-dd");
        if (key != _dateInfoKey)
        {
            _dateInfoKey = key;
            var festival = CalendarService.FestivalText(now);
            SolarDateText.Text = $"{now.Month}月{now.Day}日 {CalendarService.WeekText(now)}" +
                (festival.Length > 0 ? $" · {festival}" : "");
            var lunar = CalendarService.LunarText(now);
            LunarDateText.Text = lunar.Length > 0 ? $"农历{lunar}" : "";
        }
        var (hasBattery, percent, charging) = CalendarService.Battery();
        // 84：插电推「正在充电」、断电推「断开电源」到小岛（首次读取不推；
        // 展开时也推——通知在顶栏中间，不与日期/电量重叠；隐藏/全屏/紧凑不推）
        if (_batteryInitialized && hasBattery && charging != _batteryCharging &&
            _displayMode == 0 && !_islandHidden)
            ShowPowerNotice(charging, percent);
        if (hasBattery) _batteryInitialized = true;
        if (hasBattery != _hasBattery || percent != _batteryPercent ||
            charging != _batteryCharging)
        {
            _hasBattery = hasBattery;
            _batteryPercent = percent;
            _batteryCharging = charging;
            UpdateBatteryRing();
            if (_expanded) UpdateTopInfoVisibility();
        }
    }

    private void ShowPowerNotice(bool charging, int percent)
    {
        PowerNoticeText.Text = charging ? $"正在充电 {percent}" : $"断开电源 {percent}"; // 84 原话文案；85 数字不带百分号
        var color = charging ? Color.FromRgb(0x4A, 0xDE, 0x80)
            : percent is >= 0 and <= 20 ? Color.FromRgb(0xF8, 0x71, 0x71)
            : EnsureAccentContrast(_albumAccent);
        var brush = new SolidColorBrush(color);
        NoticeArc.Stroke = brush;
        NoticeFullRing.Stroke = brush;
        NoticeChargeArc.Stroke = brush;
        foreach (var dot in NoticeDots.Children.OfType<Ellipse>()) dot.Fill = brush;
        NoticeChargeGroup.Visibility = charging ? Visibility.Visible : Visibility.Collapsed;
        NoticeTrack.Visibility = charging ? Visibility.Collapsed : Visibility.Visible;
        NoticeFullRing.Visibility = !charging && percent >= 100
            ? Visibility.Visible : Visibility.Collapsed;
        NoticeArc.Visibility = !charging && percent is > 0 and < 100
            ? Visibility.Visible : Visibility.Collapsed;
        if (charging)
        {
            var a0 = 50 * Math.PI / 180; var a1 = 130 * Math.PI / 180;
            var fig = new PathFigure { StartPoint = new Point(
                13 + 10.5 * Math.Sin(a0), 13 - 10.5 * Math.Cos(a0)) };
            fig.Segments.Add(new ArcSegment(new Point(
                13 + 10.5 * Math.Sin(a1), 13 - 10.5 * Math.Cos(a1)),
                new Size(10.5, 10.5), 0, true, SweepDirection.Counterclockwise, true));
            NoticeChargeArc.Data = new PathGeometry(new[] { fig });
        }
        else if (percent is > 0 and < 100)
        {
            var angle = percent / 100.0 * Math.PI * 2;
            var fig = new PathFigure { StartPoint = new Point(13, 2.5) };
            fig.Segments.Add(new ArcSegment(new Point(
                13 + 10.5 * Math.Sin(angle), 13 - 10.5 * Math.Cos(angle)),
                new Size(10.5, 10.5), 0, angle > Math.PI, SweepDirection.Clockwise, true));
            NoticeArc.Data = new PathGeometry(new[] { fig });
        }
        _powerNoticeUntil = DateTime.Now.AddSeconds(3.5);
        PowerNoticePanel.Visibility = Visibility.Visible;
        // 弹簧弹出：缩放过冲回稳 + 淡入；胶囊宽度由 UpdateCapsuleLayout 弹簧撑开
        var pop = new DoubleAnimation(0.6, 1, TimeSpan.FromMilliseconds(420))
        { EasingFunction = new BackEase { EasingMode = EasingMode.EaseOut, Amplitude = 0.6 } };
        PowerNoticeScale.BeginAnimation(ScaleTransform.ScaleXProperty, pop);
        PowerNoticeScale.BeginAnimation(ScaleTransform.ScaleYProperty, pop);
        PowerNoticePanel.BeginAnimation(OpacityProperty,
            new DoubleAnimation(0, 1, TimeSpan.FromMilliseconds(180)));
        UpdateCapsuleLayout(animate: true);
        _powerNoticeTimer?.Stop();
        _powerNoticeTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(3.5) };
        _powerNoticeTimer.Tick += (_, _) =>
        {
            _powerNoticeTimer?.Stop();
            _powerNoticeUntil = DateTime.MinValue;
            FadeTo(PowerNoticePanel, false);
            UpdateCapsuleLayout(animate: true); // 歌词按优先级回来
        };
        _powerNoticeTimer.Start();
    }

    private void UpdateBatteryRing(Color? accentOverride = null)
    {
        if (BatteryArc is null) return;
        var accent = accentOverride ?? (_settings.Settings.AccentFollow &&
                _settings.Settings.AlbumColor
            ? EnsureAccentContrast(_albumAccent)
            : EnsureAccentContrast(
                (Color)ColorConverter.ConvertFromString(_settings.Settings.ManualAccent)));
        var ringColor = _batteryCharging ? Color.FromRgb(0x4A, 0xDE, 0x80)
            : _batteryPercent is >= 0 and <= 20 ? Color.FromRgb(0xF8, 0x71, 0x71)
            : accent;
        var brush = new SolidColorBrush(ringColor);
        BatteryFullRing.Stroke = brush;
        BatteryArc.Stroke = brush;
        BatteryChargeArc.Stroke = brush;
        foreach (var dot in BatteryDots.Children.OfType<Ellipse>())
            dot.Fill = brush;
        // 79 照 Edward 样本：充电=左粗 C 弧+右 5 圆点+大闪电（无百分比/无灰轨道）；
        // 非充电=灰轨道完整圆环+顶部顺时针进度弧+中间百分比。插拔由每秒刷新实时切换。
        BatteryChargeGroup.Visibility = _batteryCharging
            ? Visibility.Visible : Visibility.Collapsed;
        BatteryTrack.Visibility = _batteryCharging
            ? Visibility.Collapsed : Visibility.Visible;
        BatteryPercentText.Visibility = _batteryCharging
            ? Visibility.Collapsed : Visibility.Visible;
        BatteryPercentText.Text = $"{_batteryPercent}"; // 85：只留数字，去掉百分号（充电时只闪电不显示电量，见上）
        if (_batteryCharging)
        {
            BatteryFullRing.Visibility = Visibility.Collapsed;
            BatteryArc.Visibility = Visibility.Collapsed;
            // C 弧：半径 17、中心 (20,20)，从右上 50° 逆时针绕左到右下 130°
            var a0 = 50 * Math.PI / 180;
            var a1 = 130 * Math.PI / 180;
            var start = new Point(20 + 17 * Math.Sin(a0), 20 - 17 * Math.Cos(a0));
            var end = new Point(20 + 17 * Math.Sin(a1), 20 - 17 * Math.Cos(a1));
            var figure = new PathFigure { StartPoint = start };
            figure.Segments.Add(new ArcSegment(end, new Size(17, 17), 0,
                true, SweepDirection.Counterclockwise, true));
            BatteryChargeArc.Data = new PathGeometry(new[] { figure });
            return;
        }
        if (_batteryPercent >= 100)
        {
            BatteryFullRing.Visibility = Visibility.Visible;
            BatteryArc.Visibility = Visibility.Collapsed;
            return;
        }
        BatteryFullRing.Visibility = Visibility.Collapsed;
        if (_batteryPercent <= 0)
        {
            BatteryArc.Visibility = Visibility.Collapsed;
            return;
        }
        BatteryArc.Visibility = Visibility.Visible;
        var angle = _batteryPercent / 100.0 * Math.PI * 2;
        var arcEnd = new Point(20 + 17 * Math.Sin(angle), 20 - 17 * Math.Cos(angle));
        var arcFigure = new PathFigure { StartPoint = new Point(20, 3) };
        arcFigure.Segments.Add(new ArcSegment(arcEnd, new Size(17, 17), 0,
            angle > Math.PI, SweepDirection.Clockwise, true));
        BatteryArc.Data = new PathGeometry(new[] { arcFigure });
    }

    private void ApplyAccent()
    {
        // 41：强调色跟随专辑/背景色（平滑由专辑色过渡驱动），问候语同步
        var accent = _settings.Settings.AccentFollow && _settings.Settings.AlbumColor
            ? _albumAccent
            : (Color)ColorConverter.ConvertFromString(_settings.Settings.ManualAccent);
        accent = EnsureAccentContrast(accent);
        if (Resources["AccentBrush"] is SolidColorBrush brush && !brush.IsFrozen)
            brush.Color = accent;
        else
            Resources["AccentBrush"] = new SolidColorBrush(accent);
        GreetingText.Foreground = new SolidColorBrush(accent);
        MusicNoteText.Foreground = new SolidColorBrush(accent);
        UpdateBatteryRing(accent);
        // 67：词按钮开=实心强调色药丸+圆点+对比字，关=描边药丸+暗字无圆点，一眼可辨
        var lyricOn = _settings.Settings.LyricOnIsland;
        // 药丸底压暗一档跟强调色走，不刺眼；开=实心+圆点+粗字，关=描边幽灵+暗字，形状也不同
        var pill = Color.FromRgb((byte)(accent.R * 0.82), (byte)(accent.G * 0.82),
            (byte)(accent.B * 0.82));
        var lum = 0.299 * pill.R + 0.587 * pill.G + 0.114 * pill.B;
        var onFg = lum > 150 ? Brushes.Black : Brushes.White;
        LyricTogglePill.Background = lyricOn
            ? new SolidColorBrush(pill) : Brushes.Transparent;
        LyricTogglePill.BorderBrush = lyricOn
            ? new SolidColorBrush(pill)
            : new SolidColorBrush(Color.FromArgb(0x66, 255, 255, 255));
        LyricToggleDot.Visibility = lyricOn ? Visibility.Visible : Visibility.Collapsed;
        LyricToggleDot.Fill = onFg;
        LyricToggleGlyph.Foreground = lyricOn
            ? onFg : new SolidColorBrush(Color.FromArgb(0xB3, 255, 255, 255));
        LyricToggleGlyph.FontWeight = lyricOn ? FontWeights.Bold : FontWeights.Normal;
    }

    // 57：强调色保底对比度——太淡就加深饱和，开关轨道/滑杆永远可辨
    private static Color EnsureAccentContrast(Color c)
    {
        double r=c.R/255.0,g=c.G/255.0,b=c.B/255.0;
        var max=Math.Max(r,Math.Max(g,b)); var min=Math.Min(r,Math.Min(g,b));
        var l=(max+min)/2; var d=max-min;
        var sat=d<0.001?0:(l>0.5?d/(2-max-min):d/(max+min));
        var hue=0.0;
        if(d>0.001){ if(max==r) hue=((g-b)/d+(g<b?6:0))*60; else if(max==g) hue=((b-r)/d+2)*60; else hue=((r-g)/d+4)*60; }
        sat=Math.Clamp(Math.Max(sat,0.55),0,1);
        l=Math.Clamp(l,0.38,0.58);
        var chroma=(1-Math.Abs(2*l-1))*sat; var xx=chroma*(1-Math.Abs(hue/60%2-1)); var m=l-chroma/2;
        double rr=0,gg=0,bb=0;
        if(hue<60){rr=chroma;gg=xx;}else if(hue<120){rr=xx;gg=chroma;}
        else if(hue<180){gg=chroma;bb=xx;}else if(hue<240){gg=xx;bb=chroma;}
        else if(hue<300){rr=xx;bb=chroma;}else{rr=chroma;bb=xx;}
        return Color.FromRgb((byte)((rr+m)*255),(byte)((gg+m)*255),(byte)((bb+m)*255));
    }

    private void UpdatePaletteEnabled()
    {
        // 43/44：专辑自动变色生效（播放中）时手动调色板置灰禁用
        var autoActive = _settings.Settings.AlbumColor &&
                         _media is { IsPlaying: true } && _media.CoverBytes is not null;
        foreach (var element in new UIElement[]
                 {
                     ColorPresetsPanel, RedSlider, GreenSlider, BlueSlider,
                     CustomColorBox, ApplyColorButton, ColorPreview,
                 })
        {
            element.IsEnabled = !autoActive;
            element.Opacity = autoActive ? 0.4 : 1;
        }
    }

    private readonly Dictionary<TextBlock, string> _marqueeKeys = new();

    private void SetMarqueeText(TextBlock text, Canvas canvas, string value,
        double durationSeconds, bool loop)
    {
        // 56重做：去重只看 key（旧代码拿双份文本和单份比，永远不等，
        // 每秒刷新都重启动画，看起来就是滚一下跳回开头）。
        var available = canvas.ActualWidth > 10 ? canvas.ActualWidth
            : canvas == CapsuleLyricCanvas ? 300 : 150;
        var key = value + "|" + loop + "|" + Math.Round(available / 20);
        if (_marqueeKeys.TryGetValue(text, out var old) && old == key) return;
        _marqueeKeys[text] = key;
        text.BeginAnimation(Canvas.LeftProperty, null);
        Canvas.SetLeft(text, 0);
        var width = MeasureTextWidth(value, text.FontSize,
            text.FontWeight == FontWeights.SemiBold);
        if (width - available + 6 <= 4) { text.Text = value; return; }
        if (loop)
        {
            // 尾接首：双份文本+空格间隔，滚完一份宽度恰好与起点重合，无缝循环
            text.Text = value + "        " + value;
            text.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
            var half = text.DesiredSize.Width / 2;
            // 恒速约 45px/s，长标题不飞快、短标题不拖沓；首停 0.8s
            var scrollSec = Math.Max(2.5, half / 45.0);
            var total = scrollSec + 0.8;
            var frames = new DoubleAnimationUsingKeyFrames
            {
                Duration = TimeSpan.FromSeconds(total),
                RepeatBehavior = RepeatBehavior.Forever,
            };
            frames.KeyFrames.Add(new LinearDoubleKeyFrame(0, KeyTime.FromTimeSpan(TimeSpan.Zero)));
            frames.KeyFrames.Add(new LinearDoubleKeyFrame(0, KeyTime.FromTimeSpan(TimeSpan.FromSeconds(0.8))));
            frames.KeyFrames.Add(new LinearDoubleKeyFrame(-half, KeyTime.FromTimeSpan(TimeSpan.FromSeconds(total))));
            text.BeginAnimation(Canvas.LeftProperty, frames);
            return;
        }
        text.Text = value;
        var overflow = width - available + 6;
        var total2 = Math.Max(1.2, durationSeconds);
        var frames2 = new DoubleAnimationUsingKeyFrames
        {
            Duration = TimeSpan.FromSeconds(total2),
            RepeatBehavior = new RepeatBehavior(1),
        };
        frames2.KeyFrames.Add(new LinearDoubleKeyFrame(0, KeyTime.FromPercent(0)));
        frames2.KeyFrames.Add(new LinearDoubleKeyFrame(0, KeyTime.FromPercent(0.08)));
        frames2.KeyFrames.Add(new LinearDoubleKeyFrame(-overflow, KeyTime.FromPercent(0.92)));
        frames2.KeyFrames.Add(new LinearDoubleKeyFrame(-overflow, KeyTime.FromPercent(1)));
        text.BeginAnimation(Canvas.LeftProperty, frames2);
    }

    private void LogicSetting_Changed(object sender, RoutedEventArgs e)
    {
        if (!IsLoaded) return;
        var s = _settings.Settings;
        s.ExpandMode = HoverExpandCheck.IsChecked == true ? "hover" : "click";
        s.AccentFollow = AccentFollowCheck.IsChecked == true;
        s.HotkeyOverridesFullscreen = HotkeyFullscreenCheck.IsChecked == true;
        s.WarningTopPriority = WarningPriorityCheck.IsChecked == true;
        s.MusicSelectorLock = MusicLockCheck.IsChecked == true;
        s.DragPositionEnabled = DragPositionCheck.IsChecked == true;
        s.ShowDateInfo = DateInfoCheck.IsChecked == true;
        s.ShowBattery = BatteryCheck.IsChecked == true;
        _mediaService.SelectorLocked = s.MusicSelectorLock;
        _settings.Save();
        ApplyAccent();
        UpdateTopInfoVisibility();
        UpdateCapsuleLayout(animate: true);
    }


    private void ScaleSlider_Changed(object sender,
        RoutedPropertyChangedEventArgs<double> e)
    {
        if (!IsLoaded) return;
        _settings.Settings.IslandScale = e.NewValue;
        ApplyIslandTransform();
        _settings.Save();
    }

    private void ElasticitySlider_Changed(object sender,
        RoutedPropertyChangedEventArgs<double> e)
    {
        if (!IsLoaded) return;
        _settings.Settings.Elasticity = e.NewValue;
        _settings.Save();
    }

    private void LyricFontSlider_Changed(object sender,
        RoutedPropertyChangedEventArgs<double> e)
    {
        if (!IsLoaded) return;
        _settings.Settings.LyricFontSize = e.NewValue;
        LyricText.FontSize = e.NewValue;
        CapsuleLyricText.FontSize = Math.Max(11, e.NewValue - 1);
        _marqueeKeys.Clear();
        _settings.Save();
    }

    private void AlbumIntensitySlider_Changed(object sender,
        RoutedPropertyChangedEventArgs<double> e)
    {
        if (!IsLoaded) return;
        _settings.Settings.AlbumColorIntensity = e.NewValue;
        if (_media?.CoverBytes is not null && _settings.Settings.AlbumColor)
            ApplyAlbumColor(_media.CoverBytes);
        _settings.Save();
    }

    // ---------- 51 天气城市搜索（天气页内） ----------
    private CancellationTokenSource? _citySearchCts;
    private static readonly string[] CommonCities =
        { "北京", "上海", "广州", "深圳", "武汉", "成都", "杭州", "西安", "南京", "重庆" };

    private void BuildCityChips()
    {
        CityChipsPanel.Children.Clear();
        foreach (var city in _settings.Settings.RecentCities
                     .Concat(CommonCities).Distinct().Take(10))
        {
            var name = city;
            var chip = new Button
            {
                Style = (Style)Resources["PillButton"],
                Content = name, Padding = new Thickness(10, 4, 10, 4),
                Margin = new Thickness(0, 0, 6, 6), Background = Brush("#2EFFFFFF"),
                Foreground = Brush("White"), BorderThickness = new Thickness(0),
                Cursor = Cursors.Hand,
            };
            chip.Click += async (_, _) => await SelectCityAsync(name);
            CityChipsPanel.Children.Add(chip);
        }
    }

    private async Task SelectCityAsync(string city)
    {
        _settings.Settings.ManualCity = city;
        _weatherService.ManualCity = city;
        var recent = _settings.Settings.RecentCities;
        recent.Remove(city); recent.Insert(0, city);
        while (recent.Count > 5) recent.RemoveAt(recent.Count - 1);
        _settings.Save();
        BuildCityChips();
        CityResultsPanel.Children.Clear();
        await RefreshSlowAsync();
    }

    private async void CityAuto_Click(object sender, RoutedEventArgs e)
    {
        _settings.Settings.ManualCity = "";
        _weatherService.ManualCity = "";
        _settings.Save();
        await RefreshSlowAsync();
    }

    private async void CitySearch_TextChanged(object sender, TextChangedEventArgs e)
    {
        var query = CitySearchBox.Text.Trim();
        _citySearchCts?.Cancel();
        if (query.Length == 0) { CityResultsPanel.Children.Clear(); return; }
        var cts = _citySearchCts = new CancellationTokenSource();
        try
        {
            await Task.Delay(350, cts.Token);
            using var http = new System.Net.Http.HttpClient
            { Timeout = TimeSpan.FromSeconds(8) };
            var json = await http.GetStringAsync(
                "https://geocoding-api.open-meteo.com/v1/search?count=8&language=zh&name=" +
                Uri.EscapeDataString(query), cts.Token);
            using var doc = System.Text.Json.JsonDocument.Parse(json);
            CityResultsPanel.Children.Clear();
            if (!doc.RootElement.TryGetProperty("results", out var results) ||
                results.GetArrayLength() == 0)
            {
                CityResultsPanel.Children.Add(new TextBlock
                {
                    Text = "没找到这个城市，换个关键词试试",
                    Foreground = Brush("#99FFFFFF"), FontSize = 12,
                });
                return;
            }
            foreach (var r in results.EnumerateArray())
            {
                var name = r.GetProperty("name").GetString() ?? "";
                var admin = r.TryGetProperty("admin1", out var a)
                    ? a.GetString() : "";
                var label = string.IsNullOrEmpty(admin) || admin == name
                    ? name : $"{name} · {admin}";
                var btn = new Button
                {
                    Style = (Style)Resources["PillButton"],
                    Content = label, Padding = new Thickness(10, 7, 10, 7),
                    Background = Brush("#1AFFFFFF"), Foreground = Brush("White"),
                    BorderThickness = new Thickness(0), Cursor = Cursors.Hand,
                    HorizontalContentAlignment = HorizontalAlignment.Left,
                    Margin = new Thickness(0, 0, 0, 4),
                };
                btn.Click += async (_, _) => await SelectCityAsync(name);
                CityResultsPanel.Children.Add(btn);
            }
        }
        catch (OperationCanceledException) { }
        catch { }
    }

    // ---------- 55 自定义快捷键录制 + 冲突提示 ----------
    private bool _recordingHotkey;
    private void HotkeyRecord_Click(object sender, RoutedEventArgs e)
    {
        _recordingHotkey = true;
        HotkeyRecordButton.Content = "按下组合键…";
        HotkeyConflictText.Text = "";
        Focus();
        Keyboard.Focus(this);
    }

    protected override void OnPreviewKeyDown(KeyEventArgs e)
    {
        if (_recordingHotkey)
        {
            e.Handled = true;
            var key = e.Key == Key.System ? e.SystemKey : e.Key;
            if (key is Key.LeftCtrl or Key.RightCtrl or Key.LeftShift or
                Key.RightShift or Key.LeftAlt or Key.RightAlt or Key.LWin or Key.RWin)
                return; // 等主键
            _recordingHotkey = false;
            HotkeyRecordButton.Content = "录制";
            uint mods = 0;
            var parts = new List<string>();
            if ((Keyboard.Modifiers & ModifierKeys.Control) != 0) { mods |= 0x0002; parts.Add("Ctrl"); }
            if ((Keyboard.Modifiers & ModifierKeys.Shift) != 0) { mods |= 0x0004; parts.Add("Shift"); }
            if ((Keyboard.Modifiers & ModifierKeys.Alt) != 0) { mods |= 0x0001; parts.Add("Alt"); }
            if ((Keyboard.Modifiers & ModifierKeys.Windows) != 0) { mods |= 0x0008; parts.Add("Win"); }
            if (mods == 0)
            {
                HotkeyConflictText.Text = "至少带一个修饰键（Ctrl/Shift/Alt/Win），已取消录制。";
                return;
            }
            parts.Add(key == Key.Space ? "空格" : key.ToString());
            var vk = (uint)KeyInterop.VirtualKeyFromKey(key);
            var hwnd = new System.Windows.Interop.WindowInteropHelper(this).Handle;
            UnregisterHotKey(hwnd, 0xD001);
            if (!RegisterHotKey(hwnd, 0xD001, mods, vk))
            {
                HotkeyConflictText.Text =
                    $"快捷键 {string.Join("+", parts)} 与其他应用/系统冲突，注册失败，已恢复原快捷键。";
                RegisterHotKey(hwnd, 0xD001, _settings.Settings.HotkeyModifiers,
                    _settings.Settings.HotkeyVk);
                return;
            }
            _settings.Settings.HotkeyModifiers = mods;
            _settings.Settings.HotkeyVk = vk;
            _settings.Settings.HotkeyText = string.Join("+", parts);
            _settings.Save();
            HotkeyText.Text = $"呼出快捷键：{_settings.Settings.HotkeyText}";
            return;
        }
        // 81：Esc 收回排序弹层
        if (e.Key == Key.Escape &&
            SortPopupCard.Visibility == Visibility.Visible)
        {
            SortPopupCard.Visibility = Visibility.Collapsed;
            e.Handled = true;
            return;
        }
        base.OnPreviewKeyDown(e);
    }

    private void FirstRunDone_Click(object sender, RoutedEventArgs e)
    {
        FirstRunGuide.Visibility = Visibility.Collapsed;
        _settings.Settings.FirstRunDone = true;
        _settings.Save();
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

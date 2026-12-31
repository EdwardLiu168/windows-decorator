using System.IO;
using System.Text.Json;

namespace WindowsDecorator.Services;

public sealed class AppSettings
{
    public string CoverMode { get; set; } = "side"; // side | background
    public bool LyricOnIsland { get; set; } = true;
    public string IslandColor { get; set; } = "#1A1A20";
    public double IslandOpacity { get; set; } = 0.95;
    public bool LiquidGlass { get; set; } = false;
    public bool AlbumColor { get; set; } = true;
    public string GreetingText { get; set; } = "";
    // 30-45 / 44 自定义宗旨：逻辑规则进设置，默认值=已批准的优先规则
    public string ExpandMode { get; set; } = "click"; // click | hover（30）
    public double IslandOffsetX { get; set; } = 0;     // 31 横向位置 -300..300
    public double IslandScale { get; set; } = 1.0;     // 31/44 整体等比缩放含字体图标
    public string ManualCity { get; set; } = "";        // 36 空=自动定位；填了完全覆盖自动
    public double LyricFontSize { get; set; } = 14;    // 38
    public double AlbumColorIntensity { get; set; } = 1.0; // 38 0.3..1.6
    public bool AccentFollow { get; set; } = true;      // 41 强调色跟随背景
    public string ManualAccent { get; set; } = "#4ADE80"; // 41/44 跟随开启时置灰
    public double Elasticity { get; set; } = 0.65;      // 42 弹簧弹性 0..1
    public bool HotkeyOverridesFullscreen { get; set; } = true; // 44
    public bool WarningTopPriority { get; set; } = true;        // 44 预警>歌词，关则歌词优先
    public bool MusicSelectorLock { get; set; } = true;         // 44 手动选的音乐软件锁定
    public bool FirstRunDone { get; set; } = false;             // 37
    public string DismissedWarning { get; set; } = "";          // 39 持久化关闭的预警
    public string DismissedWarningDate { get; set; } = "";
    public List<string> LikedSongs { get; set; } = new();
    public bool DragPositionEnabled { get; set; } = true; // 54 拖动改位置开关
    public uint HotkeyModifiers { get; set; } = 0x0002 | 0x0004; // 55 Ctrl+Shift
    public uint HotkeyVk { get; set; } = 0x20; // Space
    public string HotkeyText { get; set; } = "Ctrl+Shift+空格";
    public List<string> RecentCities { get; set; } = new(); // 51
    public bool ShowDateInfo { get; set; } = true;  // 77 大岛顶部日期/农历/节日
    public bool ShowBattery { get; set; } = true;   // 77 大岛顶部电量圆环
}

public sealed class SettingsService
{
    private static readonly string Dir =
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
            "WindowsDecorator");
    private static readonly string FilePath = Path.Combine(Dir, "settings.json");

    public AppSettings Settings { get; private set; } = new();

    public SettingsService() => Load();

    public void Load()
    {
        try
        {
            if (File.Exists(FilePath))
                Settings = JsonSerializer.Deserialize<AppSettings>(File.ReadAllText(FilePath))
                           ?? new AppSettings();
                Settings.LikedSongs ??= new();
                Settings.RecentCities ??= new();
        }
        catch { Settings = new AppSettings(); }
    }

    public void Save()
    {
        try
        {
            Directory.CreateDirectory(Dir);
            var tmp = FilePath + ".tmp";
            File.WriteAllText(tmp,
                JsonSerializer.Serialize(Settings, new JsonSerializerOptions { WriteIndented = true }));
            File.Move(tmp, FilePath, overwrite: true);
        }
        catch { /* 设置保存失败不打扰用户 */ }
    }

}

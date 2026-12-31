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
    public List<string> LikedSongs { get; set; } = new();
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

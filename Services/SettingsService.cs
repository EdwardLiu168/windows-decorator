using System.IO;
using System.Runtime.InteropServices;
using System.Text;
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
    public string? DeepSeekKeyProtected { get; set; }
    public List<BalanceSample> BalanceHistory { get; set; } = new();
    public List<string> LikedSongs { get; set; } = new();
}

public sealed class BalanceSample
{
    public DateTime Time { get; set; }
    public double Balance { get; set; }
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
                Settings.BalanceHistory ??= new();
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

    public string? GetDeepSeekKey() =>
        Settings.DeepSeekKeyProtected is null ? null : Unprotect(Settings.DeepSeekKeyProtected);

    public void SetDeepSeekKey(string key)
    {
        Settings.DeepSeekKeyProtected = Protect(key.Trim());
        Save();
    }

    public void RecordBalance(double balance)
    {
        var last = Settings.BalanceHistory.LastOrDefault();
        if (last is null || Math.Abs(last.Balance - balance) > 0.0001 ||
            DateTime.Now - last.Time > TimeSpan.FromHours(6))
        {
            Settings.BalanceHistory.Add(new BalanceSample { Time = DateTime.Now, Balance = balance });
            if (Settings.BalanceHistory.Count > 60)
                Settings.BalanceHistory.RemoveRange(0, Settings.BalanceHistory.Count - 60);
            Save();
        }
    }

    // Windows DPAPI：密文与当前 Windows 账户绑定，保存在本地
    [StructLayout(LayoutKind.Sequential)]
    private struct DataBlob
    {
        public int Size;
        public IntPtr Data;
    }

    [DllImport("crypt32.dll", SetLastError = true)]
    private static extern bool CryptProtectData(ref DataBlob dataIn, string? description,
        IntPtr optionalEntropy, IntPtr reserved, IntPtr promptStruct, int flags, out DataBlob dataOut);

    [DllImport("crypt32.dll", SetLastError = true)]
    private static extern bool CryptUnprotectData(ref DataBlob dataIn, IntPtr description,
        IntPtr optionalEntropy, IntPtr reserved, IntPtr promptStruct, int flags, out DataBlob dataOut);

    [DllImport("kernel32.dll")]
    private static extern IntPtr LocalFree(IntPtr handle);

    private static string? Protect(string plain)
    {
        var bytes = Encoding.UTF8.GetBytes(plain);
        var inBlob = new DataBlob { Size = bytes.Length, Data = Marshal.AllocHGlobal(bytes.Length) };
        try
        {
            Marshal.Copy(bytes, 0, inBlob.Data, bytes.Length);
            if (!CryptProtectData(ref inBlob, null, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, 0, out var outBlob))
                return null;
            try
            {
                var result = new byte[outBlob.Size];
                Marshal.Copy(outBlob.Data, result, 0, outBlob.Size);
                return Convert.ToBase64String(result);
            }
            finally { LocalFree(outBlob.Data); }
        }
        finally { Marshal.FreeHGlobal(inBlob.Data); }
    }

    private static string? Unprotect(string protectedBase64)
    {
        try
        {
            var bytes = Convert.FromBase64String(protectedBase64);
            var inBlob = new DataBlob { Size = bytes.Length, Data = Marshal.AllocHGlobal(bytes.Length) };
            try
            {
                Marshal.Copy(bytes, 0, inBlob.Data, bytes.Length);
                if (!CryptUnprotectData(ref inBlob, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero,
                        IntPtr.Zero, 0, out var outBlob))
                    return null;
                try
                {
                    var result = new byte[outBlob.Size];
                    Marshal.Copy(outBlob.Data, result, 0, outBlob.Size);
                    return Encoding.UTF8.GetString(result);
                }
                finally { LocalFree(outBlob.Data); }
            }
            finally { Marshal.FreeHGlobal(inBlob.Data); }
        }
        catch { return null; }
    }
}

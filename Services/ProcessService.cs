using System.IO;
using System.Diagnostics;

namespace WindowsDecorator.Services;

public sealed record ProcessUsage(string Name, double MemoryMb);

public sealed class ProcessService
{
    private List<PerformanceCounter>? _gpuCounters;

    public List<ProcessUsage> TopByMemory(int count = 5)
    {
        var groups = new Dictionary<string, long>();
        foreach (var p in Process.GetProcesses())
        {
            try
            {
                var name = FriendlyName(p.ProcessName);
                groups[name] = groups.GetValueOrDefault(name) + p.WorkingSet64;
            }
            catch { }
            finally { p.Dispose(); }
        }
        return groups
            .OrderByDescending(kv => kv.Value)
            .Take(count)
            .Select(kv => new ProcessUsage(kv.Key, kv.Value / 1024.0 / 1024.0))
            .ToList();
    }

    private static string FriendlyName(string name) => name.ToLowerInvariant() switch
    {
        "chrome" => "Chrome",
        "msedge" => "Edge",
        "weixin" or "wechat" => "微信",
        "qq" => "QQ",
        "qqmusic" => "QQ音乐",
        "cloudmusic" => "网易云音乐",
        "explorer" => "资源管理器",
        "dwm" => "桌面窗口管理器",
        _ => name,
    };

    public double GetGpuPercent()
    {
        try
        {
            if (_gpuCounters is null)
            {
                var category = new PerformanceCounterCategory("GPU Engine");
                _gpuCounters = category.GetInstanceNames()
                    .Where(n => n.Contains("engtype_3D"))
                    .Select(n => new PerformanceCounter("GPU Engine", "Utilization Percentage", n, true))
                    .ToList();
                foreach (var c in _gpuCounters) c.NextValue();
                return 0;
            }
            return Math.Min(100, _gpuCounters.Sum(c =>
            {
                try { return c.NextValue(); } catch { return 0f; }
            }));
        }
        catch { return -1; }
    }

    public (double UsedGb, double TotalGb, double Percent) GetStorage()
    {
        try
        {
            var drive = new DriveInfo(Path.GetPathRoot(Environment.SystemDirectory) ?? "C:\\");
            var total = drive.TotalSize / 1024.0 / 1024 / 1024;
            var used = total - drive.AvailableFreeSpace / 1024.0 / 1024 / 1024;
            return (used, total, used / total * 100);
        }
        catch { return (0, 0, 0); }
    }
}

using System.IO;
using System.Diagnostics;

namespace WindowsDecorator.Services;

public sealed record ProcessUsage(string Name, double MemoryMb, double CpuPercent = 0);

public sealed class ProcessService
{
    private List<PerformanceCounter>? _gpuCounters;
    private Dictionary<int, (string Name, TimeSpan Cpu, long Mem)> _prev = new();
    private DateTime _prevAt = DateTime.MinValue;

    /// <summary>35：按应用聚合 CPU%（两次采样差分）+ 内存，可按 CPU 或内存排序。</summary>
    public List<ProcessUsage> TopProcesses(bool sortByCpu, int count = 8)
    {
        var now = DateTime.Now;
        var elapsed = Math.Max(0.2, (now - _prevAt).TotalSeconds);
        var current = new Dictionary<int, (string, TimeSpan, long)>();
        var byName = new Dictionary<string, (double Cpu, long Mem)>();
        foreach (var p in Process.GetProcesses())
        {
            try
            {
                var name = FriendlyName(p.ProcessName);
                var cpu = p.TotalProcessorTime;
                var mem = p.WorkingSet64;
                current[p.Id] = (name, cpu, mem);
                var cpuPct = 0.0;
                if (_prev.TryGetValue(p.Id, out var prev) && prev.Name == name)
                    cpuPct = Math.Max(0, (cpu - prev.Cpu).TotalSeconds) /
                             elapsed / Environment.ProcessorCount * 100;
                var agg = byName.GetValueOrDefault(name);
                byName[name] = (agg.Cpu + cpuPct, agg.Mem + mem);
            }
            catch { }
            finally { p.Dispose(); }
        }
        _prev = current;
        _prevAt = now;
        var list = byName.Select(kv => new ProcessUsage(
            kv.Key, kv.Value.Mem / 1024.0 / 1024.0, kv.Value.Cpu));
        return (sortByCpu
            ? list.OrderByDescending(x => x.CpuPercent)
            : list.OrderByDescending(x => x.MemoryMb)).Take(count).ToList();
    }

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

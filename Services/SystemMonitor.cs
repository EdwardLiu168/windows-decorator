using System.Runtime.InteropServices;

namespace WindowsDecorator.Services;

/// <summary>CPU / 内存占用读取（纯 Win32，无第三方依赖）。</summary>
public sealed class SystemMonitor
{
    private ulong _prevIdle, _prevKernel, _prevUser;
    private bool _hasPrev;
    private double _cachedCpu;
    private DateTime _lastSample = DateTime.MinValue;

    [StructLayout(LayoutKind.Sequential)]
    private struct FileTime
    {
        public uint Low;
        public uint High;
        public ulong ToUlong() => ((ulong)High << 32) | Low;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetSystemTimes(out FileTime idle, out FileTime kernel, out FileTime user);

    [StructLayout(LayoutKind.Sequential)]
    private struct MemoryStatusEx
    {
        public uint Length;
        public uint MemoryLoad;
        public ulong TotalPhys;
        public ulong AvailPhys;
        public ulong TotalPageFile;
        public ulong AvailPageFile;
        public ulong TotalVirtual;
        public ulong AvailVirtual;
        public ulong AvailExtendedVirtual;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GlobalMemoryStatusEx(ref MemoryStatusEx buffer);

    /// <summary>返回 CPU 占用百分比（0-100）。第一次调用返回 0。</summary>
    public double GetCpuPercent()
    {
        // 多处调用共享同一采样基线：800ms 内返回缓存，避免互相污染
        if (DateTime.Now - _lastSample < TimeSpan.FromMilliseconds(800))
            return _cachedCpu;
        _lastSample = DateTime.Now;
        if (!GetSystemTimes(out var idle, out var kernel, out var user))
            return 0;

        var idleNow = idle.ToUlong();
        var kernelNow = kernel.ToUlong();
        var userNow = user.ToUlong();

        if (!_hasPrev)
        {
            _prevIdle = idleNow; _prevKernel = kernelNow; _prevUser = userNow;
            _hasPrev = true;
            return 0;
        }

        var idleDiff = idleNow - _prevIdle;
        var totalDiff = (kernelNow - _prevKernel) + (userNow - _prevUser);
        _prevIdle = idleNow; _prevKernel = kernelNow; _prevUser = userNow;

        if (totalDiff == 0) return 0;
        var percent = 100.0 * (1.0 - (double)idleDiff / totalDiff);
        _cachedCpu = Math.Clamp(percent, 0, 100);
        return _cachedCpu;
    }

    /// <summary>返回 (已用 GB, 总 GB, 占用百分比)。</summary>
    public (double UsedGb, double TotalGb, double Percent) GetMemory()
    {
        var status = new MemoryStatusEx { Length = (uint)Marshal.SizeOf<MemoryStatusEx>() };
        if (!GlobalMemoryStatusEx(ref status))
            return (0, 0, 0);

        var totalGb = status.TotalPhys / 1024.0 / 1024 / 1024;
        var usedGb = (status.TotalPhys - status.AvailPhys) / 1024.0 / 1024 / 1024;
        return (usedGb, totalGb, status.MemoryLoad);
    }
}

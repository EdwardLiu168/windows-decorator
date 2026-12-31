using System.Management;
using System.Runtime.InteropServices;

namespace WindowsDecorator.Services;

/// <summary>
/// 系统音量（CoreAudio，事件回调实时同步）与屏幕亮度
/// （WMI WmiMonitorBrightnessMethods，笔记本内置屏；WMI 事件监听实时同步）。
/// 失败时返回 null，界面显示 --。
/// </summary>
public sealed class SystemControlsService : IDisposable
{
    public event Action<double>? VolumeChanged;
    public event Action<double>? BrightnessChanged;

    // ---------- 音量：CoreAudio IAudioEndpointVolume ----------
    [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
    private class MMDeviceEnumerator { }

    [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"),
     InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IMMDeviceEnumerator
    {
        int EnumAudioEndpoints(int dataFlow, int stateMask, out IntPtr devices);
        int GetDefaultAudioEndpoint(int dataFlow, int role, out IMMDevice device);
    }

    [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"),
     InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IMMDevice
    {
        int Activate(ref Guid iid, int clsCtx, IntPtr activationParams,
            [MarshalAs(UnmanagedType.IUnknown)] out object iface);
    }

    [ComImport, Guid("5CDF2C82-841E-4546-9722-0CF74078229A"),
     InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IAudioEndpointVolume
    {
        int RegisterControlChangeNotify(IAudioEndpointVolumeCallback notify);
        int UnregisterControlChangeNotify(IAudioEndpointVolumeCallback notify);
        int GetChannelCount(out uint count);
        int SetMasterVolumeLevel(float levelDb, Guid eventContext);
        int SetMasterVolumeLevelScalar(float level, Guid eventContext);
        int GetMasterVolumeLevel(out float levelDb);
        int GetMasterVolumeLevelScalar(out float level);
        int SetChannelVolumeLevel(uint channel, float levelDb, Guid eventContext);
        int SetChannelVolumeLevelScalar(uint channel, float level, Guid eventContext);
        int GetChannelVolumeLevel(uint channel, out float levelDb);
        int GetChannelVolumeLevelScalar(uint channel, out float level);
        int SetMute([MarshalAs(UnmanagedType.Bool)] bool mute, Guid eventContext);
        int GetMute(out bool mute);
    }

    [ComImport, Guid("657804FA-D6AD-4496-8A60-352752AF4F89"),
     InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IAudioEndpointVolumeCallback
    {
        [PreserveSig]
        int OnNotify(IntPtr notifyData);
    }

    private sealed class VolumeCallback : IAudioEndpointVolumeCallback
    {
        private readonly SystemControlsService _owner;
        public VolumeCallback(SystemControlsService owner) => _owner = owner;

        public int OnNotify(IntPtr notifyData)
        {
            try
            {
                // AUDIO_VOLUME_NOTIFICATION_DATA:
                // GUID(16) + BOOL bMuted(4) + float fMasterVolume(4) + ...
                var master = Marshal.PtrToStructure<float>(notifyData + 20);
                _owner.VolumeChanged?.Invoke(Math.Clamp(master, 0, 1) * 100);
            }
            catch { }
            return 0;
        }
    }

    private IAudioEndpointVolume? _endpoint;
    private VolumeCallback? _volumeCallback;
    private bool _watching;

    private IAudioEndpointVolume? GetVolumeEndpoint()
    {
        if (_endpoint is not null) return _endpoint;
        try
        {
            var enumerator = (IMMDeviceEnumerator)new MMDeviceEnumerator();
            if (enumerator.GetDefaultAudioEndpoint(0, 1, out var device) != 0) return null;
            var iid = typeof(IAudioEndpointVolume).GUID;
            if (device.Activate(ref iid, 23 /*CLSCTX_ALL*/, IntPtr.Zero, out var obj) != 0)
                return null;
            _endpoint = (IAudioEndpointVolume)obj;
            return _endpoint;
        }
        catch { return null; }
    }

    public double? GetVolumePercent()
    {
        var ep = GetVolumeEndpoint();
        if (ep is null) return null;
        try
        {
            return ep.GetMasterVolumeLevelScalar(out var level) == 0
                ? Math.Clamp(level, 0, 1) * 100 : null;
        }
        catch { _endpoint = null; return null; }
    }

    public void SetVolumePercent(double percent)
    {
        try
        {
            GetVolumeEndpoint()?.SetMasterVolumeLevelScalar(
                (float)Math.Clamp(percent / 100, 0, 1), Guid.Empty);
        }
        catch { _endpoint = null; }
    }

    // ---------- 亮度：WMI（System.Management 正规调用） ----------
    private ManagementEventWatcher? _brightnessWatcher;
    private double? _cachedBrightness;
    private byte[]? _brightnessLevels;
    private double _pendingBrightness = -1;
    private bool _brightnessWriting;

    private static ManagementObject? FirstWmi(string className)
    {
        // 先找 Active 的内置屏，没有再退到任意一个（部分机型 Active 标记不可靠）
        foreach (var query in new[]
                 {
                     $"SELECT * FROM {className} WHERE Active=TRUE",
                     $"SELECT * FROM {className}",
                 })
        {
            using var searcher = new ManagementObjectSearcher(
                @"root\wmi", query);
            foreach (ManagementObject item in searcher.Get())
                return item;
        }
        return null;
    }

    public double? GetBrightnessPercent()
    {
        try
        {
            using var item = FirstWmi("WmiMonitorBrightness");
            if (item is null) return _cachedBrightness;
            if (item["Level"] is byte[] levels && levels.Length > 0)
                _brightnessLevels = levels;
            _cachedBrightness = Convert.ToDouble(item["CurrentBrightness"]);
            return _cachedBrightness;
        }
        catch { return _cachedBrightness; }
    }

    /// <summary>把百分比吸附到显示器支持的亮度档位（Level 数组），
    /// 直接传任意值在很多笔记本上会被驱动忽略——这正是之前「亮度改不了」的原因之一。</summary>
    private byte SnapBrightness(double percent)
    {
        var value = (byte)Math.Clamp(Math.Round(percent), 0, 100);
        if (_brightnessLevels is null || _brightnessLevels.Length == 0)
        {
            try { GetBrightnessPercent(); } catch { }
        }
        if (_brightnessLevels is { Length: > 0 } levels)
            value = levels.OrderBy(l => Math.Abs(l - value)).First();
        return value;
    }

    public void SetBrightnessPercent(double percent)
    {
        // 节流：拖动时只保留最新值，后台串行写 WMI，不阻塞 UI、不堆积调用
        _pendingBrightness = percent;
        _cachedBrightness = percent;
        if (_brightnessWriting) return;
        _brightnessWriting = true;
        Task.Run(async () =>
        {
            try
            {
                while (true)
                {
                    var target = _pendingBrightness;
                    _pendingBrightness = -1;
                    if (target < 0) break;
                    try
                    {
                        using var item = FirstWmi("WmiMonitorBrightnessMethods");
                        item?.InvokeMethod("WmiSetBrightness",
                            new object[] { (uint)1, SnapBrightness(target) });
                    }
                    catch { }
                    await Task.Delay(60);
                    if (_pendingBrightness < 0) break;
                }
            }
            finally { _brightnessWriting = false; }
        });
    }

    // ---------- 实时监听：音量回调 + 亮度 WMI 事件 ----------
    public void StartWatching()
    {
        if (_watching) return;
        _watching = true;
        try
        {
            var ep = GetVolumeEndpoint();
            if (ep is not null)
            {
                _volumeCallback = new VolumeCallback(this);
                ep.RegisterControlChangeNotify(_volumeCallback);
            }
        }
        catch { }
        Task.Run(() =>
        {
            try
            {
                var scope = new ManagementScope(@"root\wmi");
                var query = new WqlEventQuery(
                    "SELECT * FROM __InstanceModificationEvent WITHIN 1 " +
                    "WHERE TargetInstance ISA 'WmiMonitorBrightness'");
                _brightnessWatcher = new ManagementEventWatcher(scope, query);
                _brightnessWatcher.EventArrived += (_, e) =>
                {
                    try
                    {
                        if (e.NewEvent["TargetInstance"] is ManagementBaseObject target)
                        {
                            var value = Convert.ToDouble(target["CurrentBrightness"]);
                            _cachedBrightness = value;
                            BrightnessChanged?.Invoke(value);
                        }
                    }
                    catch { }
                };
                _brightnessWatcher.Start();
            }
            catch { /* 监听失败时界面还有展开时的同步兜底 */ }
        });
    }

    public void Dispose()
    {
        try
        {
            if (_endpoint is not null && _volumeCallback is not null)
                _endpoint.UnregisterControlChangeNotify(_volumeCallback);
        }
        catch { }
        try { _brightnessWatcher?.Stop(); _brightnessWatcher?.Dispose(); }
        catch { }
    }
}

using System.Runtime.InteropServices;

namespace WindowsDecorator.Services;

/// <summary>系统音量（CoreAudio）与屏幕亮度（WMI，笔记本内置屏）。失败时返回 null，界面显示 --。</summary>
public sealed class SystemControlsService
{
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
        int RegisterControlChangeNotify(IntPtr notify);
        int UnregisterControlChangeNotify(IntPtr notify);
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

    private IAudioEndpointVolume? GetVolumeEndpoint()
    {
        try
        {
            var enumerator = (IMMDeviceEnumerator)new MMDeviceEnumerator();
            // eRender=0, eMultimedia=1
            if (enumerator.GetDefaultAudioEndpoint(0, 1, out var device) != 0) return null;
            var iid = typeof(IAudioEndpointVolume).GUID;
            if (device.Activate(ref iid, 23 /*CLSCTX_ALL*/, IntPtr.Zero, out var obj) != 0)
                return null;
            return (IAudioEndpointVolume)obj;
        }
        catch { return null; }
    }

    public double? GetVolumePercent()
    {
        var ep = GetVolumeEndpoint();
        if (ep is null) return null;
        return ep.GetMasterVolumeLevelScalar(out var level) == 0
            ? Math.Clamp(level, 0, 1) * 100 : null;
    }

    public void SetVolumePercent(double percent)
    {
        var ep = GetVolumeEndpoint();
        ep?.SetMasterVolumeLevelScalar((float)Math.Clamp(percent / 100, 0, 1), Guid.Empty);
    }

    // ---------- 亮度：WMI WmiMonitorBrightness / Methods（晚绑定，免 NuGet 包） ----------
    private static dynamic? WmiQuery(string query)
    {
        var locatorType = Type.GetTypeFromProgID("WbemScripting.SWbemLocator")
            ?? throw new InvalidOperationException("no WMI");
        dynamic locator = Activator.CreateInstance(locatorType)!;
        dynamic services = locator.ConnectServer(".", @"root\wmi");
        return services.ExecQuery(query);
    }

    public double? GetBrightnessPercent()
    {
        try
        {
            foreach (dynamic item in WmiQuery(
                         "SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE"))
                return Convert.ToDouble(item.CurrentBrightness);
        }
        catch { }
        return null;
    }

    public void SetBrightnessPercent(double percent)
    {
        try
        {
            var value = (byte)Math.Clamp(percent, 0, 100);
            foreach (dynamic item in WmiQuery(
                         "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE"))
                item.WmiSetBrightness(1, value);
        }
        catch { }
    }
}

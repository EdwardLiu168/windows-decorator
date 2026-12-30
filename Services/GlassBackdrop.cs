using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace WindowsDecorator.Services;

/// <summary>
/// 液态玻璃背景：截取胶囊正后方的屏幕（BitBlt 不带 CAPTUREBLT，
/// 分层窗口不会被截进去，所以不会截到岛自己），交给 WPF 做模糊+放大。
/// </summary>
public static class GlassBackdrop
{
    [DllImport("user32.dll")] private static extern IntPtr GetDC(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern int ReleaseDC(IntPtr hwnd, IntPtr dc);
    [DllImport("gdi32.dll")] private static extern IntPtr CreateCompatibleDC(IntPtr dc);
    [DllImport("gdi32.dll")] private static extern IntPtr CreateCompatibleBitmap(IntPtr dc, int w, int h);
    [DllImport("gdi32.dll")] private static extern IntPtr SelectObject(IntPtr dc, IntPtr obj);
    [DllImport("gdi32.dll")] private static extern bool BitBlt(IntPtr dst, int x, int y, int w, int h,
        IntPtr src, int sx, int sy, uint rop);
    [DllImport("gdi32.dll")] private static extern bool DeleteObject(IntPtr obj);
    [DllImport("gdi32.dll")] private static extern bool DeleteDC(IntPtr dc);
    [DllImport("gdi32.dll")] private static extern int GetDIBits(IntPtr dc, IntPtr bmp, uint start,
        uint lines, byte[] bits, ref BitmapInfo info, uint usage);

    [StructLayout(LayoutKind.Sequential)]
    private struct BitmapInfoHeader
    {
        public uint Size; public int Width; public int Height;
        public ushort Planes; public ushort BitCount; public uint Compression;
        public uint SizeImage; public int XPelsPerMeter; public int YPelsPerMeter;
        public uint ClrUsed; public uint ClrImportant;
    }
    [StructLayout(LayoutKind.Sequential)]
    private struct BitmapInfo { public BitmapInfoHeader Header; public uint Colors; }

    public static ImageSource? Capture(int x, int y, int width, int height)
    {
        if (width <= 0 || height <= 0) return null;
        var screenDc = GetDC(IntPtr.Zero);
        var memDc = CreateCompatibleDC(screenDc);
        var bmp = CreateCompatibleBitmap(screenDc, width, height);
        var old = SelectObject(memDc, bmp);
        try
        {
            // SRCCOPY，不带 CAPTUREBLT：分层窗口（我们的岛）不入镜
            if (!BitBlt(memDc, 0, 0, width, height, screenDc, x, y, 0x00CC0020))
                return null;
            var info = new BitmapInfo
            {
                Header = new BitmapInfoHeader
                {
                    Size = (uint)Marshal.SizeOf<BitmapInfoHeader>(),
                    Width = width, Height = -height, // top-down
                    Planes = 1, BitCount = 32, Compression = 0,
                },
            };
            var pixels = new byte[width * height * 4];
            if (GetDIBits(memDc, bmp, 0, (uint)height, pixels, ref info, 0) == 0)
                return null;
            for (var i = 3; i < pixels.Length; i += 4) pixels[i] = 255;
            var image = BitmapSource.Create(width, height, 96, 96,
                PixelFormats.Bgra32, null, pixels, width * 4);
            image.Freeze();
            return image;
        }
        catch { return null; }
        finally
        {
            SelectObject(memDc, old);
            DeleteObject(bmp);
            DeleteDC(memDc);
            ReleaseDC(IntPtr.Zero, screenDc);
        }
    }
}

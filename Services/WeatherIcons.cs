using System.IO;
using System.Windows;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Shapes;

namespace WindowsDecorator.Services;

/// <summary>
/// 彩色矢量天气图标（27）：纯 WPF 形状绘制，任意尺寸清晰，
/// 替代旧的单字字形（☀☾☁☂）。kind 取值见 WeatherService.IconFor / KindForText。
/// </summary>
public static class WeatherIcons
{
    private static SolidColorBrush B(string hex) =>
        new((Color)ColorConverter.ConvertFromString(hex));

    private static Ellipse Ell(double x, double y, double w, double h, string fill) =>
        new() { Width = w, Height = h, Fill = B(fill), Margin = new Thickness(x, y, 0, 0) };

    private static void Place(Canvas c, UIElement e, double x, double y)
    {
        Canvas.SetLeft(e, x);
        Canvas.SetTop(e, y);
        c.Children.Add(e);
    }

    private static void Sun(Canvas c, double cx, double cy, double r, bool rays = true)
    {
        if (rays)
            for (var i = 0; i < 8; i++)
            {
                var a = i * Math.PI / 4;
                var line = new Line
                {
                    X1 = cx + Math.Cos(a) * (r + 2.2), Y1 = cy + Math.Sin(a) * (r + 2.2),
                    X2 = cx + Math.Cos(a) * (r + 5.2), Y2 = cy + Math.Sin(a) * (r + 5.2),
                    Stroke = B("#FFB020"), StrokeThickness = 2.4,
                    StrokeStartLineCap = PenLineCap.Round,
                    StrokeEndLineCap = PenLineCap.Round,
                };
                c.Children.Add(line);
            }
        Place(c, Ell(0, 0, r * 2, r * 2, "#FFC53D"), cx - r, cy - r);
        Place(c, Ell(0, 0, r * 1.25, r * 1.25, "#FFD97A"), cx - r * 0.85, cy - r * 0.95);
    }

    private static void Moon(Canvas c, double cx, double cy, double r)
    {
        // 月牙：金色圆 + 同位置偏移的透明挖洞（用 EvenOdd 路径）
        var geo = new GeometryGroup { FillRule = FillRule.EvenOdd };
        geo.Children.Add(new EllipseGeometry(new Point(cx, cy), r, r));
        geo.Children.Add(new EllipseGeometry(new Point(cx + r * 0.55, cy - r * 0.35), r * 0.85, r * 0.85));
        c.Children.Add(new System.Windows.Shapes.Path { Data = geo, Fill = B("#FDE68A") });
        // 小星星
        Place(c, Ell(0, 0, 2.6, 2.6, "#FFF7D6"), cx + r * 0.75, cy + r * 0.45);
        Place(c, Ell(0, 0, 1.8, 1.8, "#FFF7D6"), cx + r * 0.35, cy + r * 0.95);
    }

    private static void Cloud(Canvas c, double x, double y, double s, string fill = "#E8EEF6",
        string shade = "#B9C7DB")
    {
        Place(c, Ell(0, 0, 15 * s, 11 * s, shade), x + 1.5 * s, y + 6.5 * s);
        Place(c, Ell(0, 0, 13 * s, 13 * s, fill), x + 2 * s, y + 1 * s);
        Place(c, Ell(0, 0, 16 * s, 12 * s, fill), x + 9 * s, y + 3.5 * s);
        var body = new Border
        {
            Width = 24 * s, Height = 9 * s, CornerRadius = new CornerRadius(4.5 * s),
            Background = B(fill),
        };
        Place(c, body, x, y + 8 * s);
    }

    private static void Drops(Canvas c, double y, string color = "#38BDF8")
    {
        foreach (var x in new[] { 7.0, 14.0, 21.0 })
            c.Children.Add(new Line
            {
                X1 = x, Y1 = y, X2 = x - 2.2, Y2 = y + 6,
                Stroke = B(color), StrokeThickness = 2.6,
                StrokeStartLineCap = PenLineCap.Round,
                StrokeEndLineCap = PenLineCap.Round,
            });
    }

    private static void Flakes(Canvas c, double y)
    {
        foreach (var x in new[] { 7.0, 14.0, 21.0 })
            for (var i = 0; i < 3; i++)
            {
                var a = i * Math.PI / 3;
                c.Children.Add(new Line
                {
                    X1 = x - Math.Cos(a) * 3, Y1 = y + 3 - Math.Sin(a) * 3,
                    X2 = x + Math.Cos(a) * 3, Y2 = y + 3 + Math.Sin(a) * 3,
                    Stroke = B("#BAE6FD"), StrokeThickness = 1.7,
                    StrokeStartLineCap = PenLineCap.Round,
                    StrokeEndLineCap = PenLineCap.Round,
                });
            }
    }

    private static readonly Dictionary<string, BitmapImage> Cache = new();

    private static BitmapImage? Meteocon(string kind)
    {
        if (Cache.TryGetValue(kind, out var cached)) return cached;
        if (!WeatherIconAssets.ByKind.TryGetValue(kind, out var b64)) return null;
        try
        {
            var image = new BitmapImage();
            using var ms = new MemoryStream(Convert.FromBase64String(b64));
            image.BeginInit();
            image.CacheOption = BitmapCacheOption.OnLoad;
            image.StreamSource = ms;
            image.EndInit();
            image.Freeze();
            Cache[kind] = image;
            return image;
        }
        catch { return null; }
    }

    /// <summary>40：Meteocons 彩色图标（MIT，见 THIRD-PARTY-NOTICES.md）；
    /// 预警图标单独重绘。size>=40 时加轻微上下浮动（满帧合成动画）。</summary>
    public static UIElement Create(string kind, double size)
    {
        if (kind != "warning" && Meteocon(kind) is { } source)
        {
            var image = new Image
            {
                Source = source, Width = size, Height = size,
                Stretch = Stretch.Uniform, IsHitTestVisible = false,
            };
            RenderOptions.SetBitmapScalingMode(image, BitmapScalingMode.HighQuality);
            if (size >= 40)
            {
                var move = new TranslateTransform();
                image.RenderTransform = move;
                move.BeginAnimation(TranslateTransform.YProperty,
                    new DoubleAnimation(-1.5, 1.5, TimeSpan.FromSeconds(2.2))
                    {
                        AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever,
                        EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut },
                    });
            }
            return image;
        }
        var c = new Canvas { Width = 32, Height = 32, IsHitTestVisible = false };
        if (kind == "warning")
        {
            // 39：圆角三角 + 渐变 + 形绘制感叹号，不再用粗糙文字
            var tri = new System.Windows.Shapes.Path
            {
                Data = Geometry.Parse("M16,3.5 L28.5,25.5 Q29.8,28.5 26.5,28.5 L5.5,28.5 Q2.2,28.5 3.5,25.5 Z"),
                Fill = new LinearGradientBrush(
                    (Color)ColorConverter.ConvertFromString("#FBBF24"),
                    (Color)ColorConverter.ConvertFromString("#F97316"), 90),
                Stroke = B("#FDE68A"), StrokeThickness = 1.4,
                StrokeLineJoin = PenLineJoin.Round,
            };
            c.Children.Add(tri);
            var bar = new Border
            {
                Width = 3.4, Height = 10, CornerRadius = new CornerRadius(1.7),
                Background = B("#451A03"),
            };
            Place(c, bar, 14.3, 12);
            Place(c, Ell(0, 0, 3.6, 3.6, "#451A03"), 14.2, 23.6);
        }
        else Sun(c, 16, 16, 7.5);
        if (Math.Abs(size - 32) > 0.01)
        {
            var scale = size / 32;
            c.RenderTransform = new ScaleTransform(scale, scale);
            c.Width = size;
            c.Height = size;
        }
        return c;
    }
}

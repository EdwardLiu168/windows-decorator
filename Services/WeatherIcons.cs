using System.Windows;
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
        c.Children.Add(new Path { Data = geo, Fill = B("#FDE68A") });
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

    /// <summary>按 kind 生成图标画布，基准 32x32 后整体缩放。</summary>
    public static Canvas Create(string kind, double size)
    {
        var c = new Canvas { Width = 32, Height = 32, IsHitTestVisible = false };
        switch (kind)
        {
            case "clear-night": Moon(c, 15, 16, 10); break;
            case "partly": Sun(c, 11, 11, 6); Cloud(c, 6, 14, 0.95); break;
            case "partly-night": Moon(c, 11, 11, 7); Cloud(c, 6, 14, 0.95); break;
            case "cloudy": Cloud(c, 4, 6, 1.0, "#DCE6F2", "#A9BCD4"); break;
            case "overcast": Cloud(c, 4, 4, 1.0, "#C3D0E2", "#8FA3BC"); break;
            case "fog":
                Cloud(c, 4, 2, 0.9, "#DCE6F2", "#A9BCD4");
                foreach (var (y, x2) in new[] { (22.0, 26.0), (26.5, 22.0) })
                    c.Children.Add(new Line
                    {
                        X1 = 6, Y1 = y, X2 = x2, Y2 = y, Stroke = B("#A8B8C8"),
                        StrokeThickness = 2.6, StrokeStartLineCap = PenLineCap.Round,
                        StrokeEndLineCap = PenLineCap.Round,
                    });
                break;
            case "drizzle": Cloud(c, 4, 3, 1.0); Drops(c, 22, "#7DD3FC"); break;
            case "rain": Cloud(c, 4, 3, 1.0, "#D7E3F2", "#9DB4CE"); Drops(c, 22); break;
            case "snow": Cloud(c, 4, 3, 1.0, "#EDF4FC", "#C4D6EA"); Flakes(c, 21); break;
            case "thunder":
                Cloud(c, 4, 2, 1.0, "#C9D6E8", "#8FA3BC");
                c.Children.Add(new Polygon
                {
                    Points = new PointCollection
                    {
                        new(17, 17), new(11, 27), new(15.5, 27), new(13.5, 32),
                        new(21, 22), new(16.5, 22),
                    },
                    Fill = B("#FACC15"), Stroke = B("#F59E0B"), StrokeThickness = 0.8,
                    StrokeLineJoin = PenLineJoin.Round,
                });
                break;
            case "warning":
                c.Children.Add(new Polygon
                {
                    Points = new PointCollection { new(16, 4), new(29, 27), new(3, 27) },
                    Fill = B("#F59E0B"), Stroke = B("#FDE68A"), StrokeThickness = 1.6,
                    StrokeLineJoin = PenLineJoin.Round,
                });
                var bang = new TextBlock
                {
                    Text = "!", Foreground = B("#451A03"), FontSize = 15,
                    FontWeight = FontWeights.Bold,
                };
                Place(c, bang, 13.8, 12.5);
                break;
            default: Sun(c, 16, 16, 7.5); break; // sunny
        }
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

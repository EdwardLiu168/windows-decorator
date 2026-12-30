using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Effects;

namespace WindowsDecorator.Services;

/// <summary>GPU 液态玻璃：HLSL 像素着色器做边缘折射 + 色散 + 镜面高光。</summary>
public sealed class LiquidGlassEffect : ShaderEffect
{
    private static readonly PixelShader Shader = LoadShader();

    private static PixelShader LoadShader()
    {
        var ps = new PixelShader();
        ps.UriSource = new Uri(
            "pack://application:,,,/LiquidGlass.ps", UriKind.Absolute);
        return ps;
    }

    public LiquidGlassEffect()
    {
        PixelShader = Shader;
        UpdateShaderValue(InputProperty);
        UpdateShaderValue(SizeProperty);
        UpdateShaderValue(RadiusProperty);
        UpdateShaderValue(RefractionProperty);
        UpdateShaderValue(DispersionProperty);
    }

    public Brush? Input
    {
        get => (Brush?)GetValue(InputProperty);
        set => SetValue(InputProperty, value);
    }
    public static readonly DependencyProperty InputProperty =
        RegisterPixelShaderSamplerProperty("Input", typeof(LiquidGlassEffect), 0);

    public Point Size
    {
        get => (Point)GetValue(SizeProperty);
        set => SetValue(SizeProperty, value);
    }
    public static readonly DependencyProperty SizeProperty =
        DependencyProperty.Register("Size", typeof(Point), typeof(LiquidGlassEffect),
            new UIPropertyMetadata(new Point(300, 46), PixelShaderConstantCallback(0)));

    public double Radius
    {
        get => (double)GetValue(RadiusProperty);
        set => SetValue(RadiusProperty, value);
    }
    public static readonly DependencyProperty RadiusProperty =
        DependencyProperty.Register("Radius", typeof(double), typeof(LiquidGlassEffect),
            new UIPropertyMetadata(23.0, PixelShaderConstantCallback(1)));

    public double Refraction
    {
        get => (double)GetValue(RefractionProperty);
        set => SetValue(RefractionProperty, value);
    }
    public static readonly DependencyProperty RefractionProperty =
        DependencyProperty.Register("Refraction", typeof(double), typeof(LiquidGlassEffect),
            new UIPropertyMetadata(14.0, PixelShaderConstantCallback(2)));

    public double Dispersion
    {
        get => (double)GetValue(DispersionProperty);
        set => SetValue(DispersionProperty, value);
    }
    public static readonly DependencyProperty DispersionProperty =
        DependencyProperty.Register("Dispersion", typeof(double), typeof(LiquidGlassEffect),
            new UIPropertyMetadata(0.35, PixelShaderConstantCallback(3)));
}

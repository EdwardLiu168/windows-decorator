using System.Windows;

namespace WindowsDecorator;

public partial class App : Application
{
    private static Mutex? _mutex;
    protected override void OnStartup(StartupEventArgs e)
    {
        _mutex = new Mutex(true, "WindowsDecoratorSingleInstance", out var createdNew);
        if (!createdNew)
        {
            Shutdown();
            return;
        }
        base.OnStartup(e);
        // 岛是常驻程序，任何未处理异常都不应让它崩溃消失
        DispatcherUnhandledException += (_, args) =>
        {
            try
            {
                var dir = System.IO.Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
                    "WindowsDecorator");
                System.IO.Directory.CreateDirectory(dir);
                System.IO.File.AppendAllText(
                    System.IO.Path.Combine(dir, "crash.log"),
                    DateTime.Now + " " + args.Exception + "\n\n");
            }
            catch { }
            args.Handled = true;
        };
        AppDomain.CurrentDomain.UnhandledException += (_, _) => { };
        TaskScheduler.UnobservedTaskException += (_, args) => args.SetObserved();
    }
}

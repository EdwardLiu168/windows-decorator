using System.IO;
using System.Windows;

namespace WindowsDecorator;

public partial class App : Application
{
    private static Mutex? _mutex;

    protected override void OnStartup(StartupEventArgs e)
    {
        // 防僵尸：互斥体被上一个崩溃进程遗弃时接管，而不是误判"已在运行"退出
        _mutex = new Mutex(true, "WindowsDecoratorSingleInstance", out var createdNew);
        if (!createdNew)
        {
            try
            {
                if (!_mutex.WaitOne(0)) { Shutdown(); return; }
            }
            catch (AbandonedMutexException) { /* 上个进程崩了没释放，接管 */ }
        }

        DispatcherUnhandledException += (_, args) =>
        {
            LogCrash(args.Exception);
            args.Handled = true; // 常驻程序：单次异常不让岛消失
        };
        AppDomain.CurrentDomain.UnhandledException += (_, args) =>
        {
            if (args.ExceptionObject is Exception ex) LogCrash(ex);
            CleanupAndExit();
        };
        TaskScheduler.UnobservedTaskException += (_, args) => args.SetObserved();

        try
        {
            base.OnStartup(e);
        }
        catch (Exception ex)
        {
            // 启动失败：记日志、释放互斥体干净退出，不留僵尸挡下一次启动
            LogCrash(ex);
            CleanupAndExit();
        }
    }

    private void CleanupAndExit()
    {
        try { _mutex?.ReleaseMutex(); } catch { }
        try { _mutex?.Dispose(); } catch { }
        _mutex = null;
        try { Shutdown(); } catch { }
        Environment.Exit(1);
    }

    private static void LogCrash(Exception ex)
    {
        try
        {
            var dir = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
                "WindowsDecorator");
            Directory.CreateDirectory(dir);
            var log = Path.Combine(dir, "crash.log");
            // 日志封顶，避免无限长大
            if (File.Exists(log) && new FileInfo(log).Length > 512 * 1024)
                File.WriteAllText(log, "");
            File.AppendAllText(log, DateTime.Now + " " + ex + "\n\n");
        }
        catch { }
    }
}

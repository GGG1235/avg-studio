using System.Windows;
using AvgStudio.Win.State;
using AvgStudio.Win.Views;

namespace AvgStudio.Win;

/// <summary>
/// Windows 原生壳启动入口：采用直接构造函数装配，不引入重型 DI 容器。
/// </summary>
public sealed class Program
{
    [STAThread]
    public static void Main()
    {
        var app = new Application();
        var store = new StudioViewStore();
        var window = new MainWindow(store);
        app.Run(window);
    }
}

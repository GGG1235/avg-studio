using System.Windows;
using AvgStudio.Win.State;

namespace AvgStudio.Win.Views;

/// <summary>
/// Windows 主工作台窗口：仅负责将 UI 事件路由给 `StudioViewStore`，不在窗口层保存业务状态。
/// </summary>
public sealed partial class MainWindow : Window
{
    private readonly StudioViewStore _store;

    public MainWindow(StudioViewStore store)
    {
        InitializeComponent();
        _store = store;
        DataContext = _store;
        Closed += (_, _) => _store.Dispose();
    }

    private void OnUndoClick(object sender, RoutedEventArgs e) => _store.Undo();

    private void OnRedoClick(object sender, RoutedEventArgs e) => _store.Redo();

    private void OnInsertDialogueClick(object sender, RoutedEventArgs e) => _store.InsertSampleDialogue();

    private void OnSwitchZhCnClick(object sender, RoutedEventArgs e) => _store.SwitchLocale("zh-CN");

    private void OnSwitchEnUsClick(object sender, RoutedEventArgs e) => _store.SwitchLocale("en-US");

    private void OnExitClick(object sender, RoutedEventArgs e) => Close();
}

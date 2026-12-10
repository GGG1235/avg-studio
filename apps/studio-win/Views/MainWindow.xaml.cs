using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using AvgStudio.Win.Interop;
using AvgStudio.Win.State;
using Microsoft.Win32;

namespace AvgStudio.Win.Views;

/// <summary>
/// Windows 主工作台窗口：装配原生 `StageViewportHost` 并路由菜单、主题、九宫格锚点及检查器事件至 `StudioViewStore`。
/// </summary>
public sealed partial class MainWindow : Window
{
    private readonly StudioViewStore _store;

    public MainWindow(StudioViewStore store)
    {
        InitializeComponent();
        _store = store;
        DataContext = _store;
        ViewportContainer.Child = new StageViewportHost(_store);
        SourceInitialized += (_, _) => Win11Backdrop.ApplyDarkGlassBackdrop(this);
        PreviewKeyDown += OnWindowKeyDown;
        Closed += (_, _) => _store.Dispose();
    }

    private void OnWindowKeyDown(object sender, KeyEventArgs e)
    {
        bool ctrl = (Keyboard.Modifiers & ModifierKeys.Control) != 0;
        if (ctrl && e.Key == Key.Z)
        {
            _store.Undo();
            e.Handled = true;
        }
        else if (ctrl && e.Key == Key.Y)
        {
            _store.Redo();
            e.Handled = true;
        }
        else if (ctrl && e.Key == Key.S)
        {
            OnSaveProjectClick(sender, e);
            e.Handled = true;
        }
    }

    private void OnNewProjectClick(object sender, RoutedEventArgs e) => _store.CreateNewBlankProject();

    private void OnOpenProjectClick(object sender, RoutedEventArgs e)
    {
        var dialog = new OpenFileDialog { Filter = "AVG Project (*.json)|*.json" };
        if (dialog.ShowDialog(this) == true)
        {
            _store.OpenProjectFromDisk(dialog.FileName);
        }
    }

    private void OnSaveProjectClick(object sender, RoutedEventArgs e)
    {
        if (!string.IsNullOrEmpty(_store.CurrentProjectFilePath))
        {
            _store.SaveProjectToDisk(_store.CurrentProjectFilePath);
            return;
        }

        var dialog = new SaveFileDialog
        {
            Filter = "AVG Project (*.json)|*.json",
            FileName = "project.json"
        };
        if (dialog.ShowDialog(this) == true)
        {
            _store.SaveProjectToDisk(dialog.FileName);
        }
    }

    private void OnExportGameClick(object sender, RoutedEventArgs e)
    {
        var folderDialog = new OpenFolderDialog();
        if (folderDialog.ShowDialog(this) == true)
        {
            _store.ExportStandalonePackage(folderDialog.FolderName, "windows_desktop");
        }
    }

    private void OnExportMacOsClick(object sender, RoutedEventArgs e)
    {
        var folderDialog = new OpenFolderDialog();
        if (folderDialog.ShowDialog(this) == true)
        {
            _store.ExportStandalonePackage(folderDialog.FolderName, "mac_os_app_bundle");
        }
    }

    private void OnExportWebClick(object sender, RoutedEventArgs e)
    {
        var folderDialog = new OpenFolderDialog();
        if (folderDialog.ShowDialog(this) == true)
        {
            _store.ExportStandalonePackage(folderDialog.FolderName, "web_playable_demo");
        }
    }

    private void OnUndoClick(object sender, RoutedEventArgs e) => _store.Undo();

    private void OnRedoClick(object sender, RoutedEventArgs e) => _store.Redo();

    private void OnInsertDialogueClick(object sender, RoutedEventArgs e) => _store.InsertStandardBlock("dialogue");

    private void OnInsertNarrationClick(object sender, RoutedEventArgs e) => _store.InsertStandardBlock("narration");

    private void OnInsertFloatingTextClick(object sender, RoutedEventArgs e) => _store.InsertStandardBlock("floatingText");

    private void OnInsertSceneClick(object sender, RoutedEventArgs e) => _store.InsertStandardBlock("scene");

    private void OnInsertCharacterClick(object sender, RoutedEventArgs e) => _store.InsertStandardBlock("characterStage");

    private void OnInsertCameraClick(object sender, RoutedEventArgs e) => _store.InsertStandardBlock("camera");

    private void OnInsertCurtainClick(object sender, RoutedEventArgs e) => _store.InsertStandardBlock("curtain");

    private void OnInsertParticleClick(object sender, RoutedEventArgs e) => _store.InsertStandardBlock("particle");

    private void OnInsertBranchClick(object sender, RoutedEventArgs e) => _store.InsertStandardBlock("branch");

    private void OnInsertIfClick(object sender, RoutedEventArgs e) => _store.InsertStandardBlock("if");

    private void OnInsertSetVarClick(object sender, RoutedEventArgs e) => _store.InsertStandardBlock("setVar");

    private void OnInsertSoundClick(object sender, RoutedEventArgs e) => _store.InsertStandardBlock("sound");

    private void OnInsertCallFragmentClick(object sender, RoutedEventArgs e) => _store.InsertStandardBlock("callFragment");

    private void OnInsertPerformanceClick(object sender, RoutedEventArgs e) => _store.InsertStandardBlock("performanceSegment");

    private void OnRemoveSelectedClick(object sender, RoutedEventArgs e) => _store.RemoveSelectedBlock();

    private void OnThemeModernClick(object sender, RoutedEventArgs e) => _store.SwitchTheme("modern-minimal");

    private void OnThemeCampusClick(object sender, RoutedEventArgs e) => _store.SwitchTheme("campus-notes");

    private void OnThemeComicClick(object sender, RoutedEventArgs e) => _store.SwitchTheme("comic-ink");

    private void OnThemeClassicalClick(object sender, RoutedEventArgs e) => _store.SwitchTheme("classical-folio");

    private void OnCreateSnapshotClick(object sender, RoutedEventArgs e) => _store.CreateTimeMachineSnapshot();

    private void OnRestoreSnapshotClick(object sender, RoutedEventArgs e) => _store.RestoreLatestSnapshot();

    private void OnExportCsvClick(object sender, RoutedEventArgs e)
    {
        var dialog = new SaveFileDialog { Filter = "CSV (*.csv)|*.csv", FileName = "script.csv" };
        if (dialog.ShowDialog(this) == true)
        {
            _store.ExportScriptCsv(dialog.FileName);
        }
    }

    private void OnImportCsvClick(object sender, RoutedEventArgs e)
    {
        var dialog = new OpenFileDialog { Filter = "CSV (*.csv)|*.csv" };
        if (dialog.ShowDialog(this) == true)
        {
            _store.ImportScriptCsv(dialog.FileName);
        }
    }

    private void OnExportMarkdownClick(object sender, RoutedEventArgs e)
    {
        var dialog = new SaveFileDialog { Filter = "Markdown (*.md)|*.md", FileName = "screenplay.md" };
        if (dialog.ShowDialog(this) == true)
        {
            _store.ExportScriptMarkdown(dialog.FileName);
        }
    }

    private void OnAddDbItemClick(object sender, RoutedEventArgs e) => _store.AddSampleDatabaseItem();

    private void OnRunVramAuditClick(object sender, RoutedEventArgs e) => _store.RunPerformanceAudit();

    private void OnAnchorGridClick(object sender, RoutedEventArgs e)
    {
        if (sender is Button { Tag: string payload })
        {
            string[] parts = payload.Split(',');
            if (parts.Length == 3
                && float.TryParse(parts[0], CultureInfo.InvariantCulture, out float x)
                && float.TryParse(parts[1], CultureInfo.InvariantCulture, out float y)
                && float.TryParse(parts[2], CultureInfo.InvariantCulture, out float scale))
            {
                _store.ApplyStageMatrix(x, y, scale);
                return;
            }
            _store.ApplyAnchor(payload);
        }
    }

    private void OnApplyInspectorClick(object sender, RoutedEventArgs e) => _store.ApplyInspectorChanges();

    private void OnPlayFromStartClick(object sender, RoutedEventArgs e) => _store.PlayFromStart();

    private void OnPlayFromSelectedClick(object sender, RoutedEventArgs e) => _store.PlayFromSelected();

    private void OnStepPreviewClick(object sender, RoutedEventArgs e) => _store.StepPreview();

    private void OnRollbackPreviewClick(object sender, RoutedEventArgs e) => _store.RollbackPreview();

    private void OnQuickSaveClick(object sender, RoutedEventArgs e) => _store.QuickSavePreview();

    private void OnQuickLoadClick(object sender, RoutedEventArgs e) => _store.QuickLoadPreview();

    private void OnSwitchZhCnClick(object sender, RoutedEventArgs e) => _store.SwitchLocale("zh-CN");

    private void OnSwitchEnUsClick(object sender, RoutedEventArgs e) => _store.SwitchLocale("en-US");

    private void OnToggleLocaleClick(object sender, RoutedEventArgs e) => _store.ToggleLocale();

    private void OnMoveBlockUpClick(object sender, RoutedEventArgs e)
    {
        if (sender is Button { Tag: string blockId })
        {
            _store.MoveBlock(blockId, -1);
            e.Handled = true;
        }
    }

    private void OnMoveBlockDownClick(object sender, RoutedEventArgs e)
    {
        if (sender is Button { Tag: string blockId })
        {
            _store.MoveBlock(blockId, 1);
            e.Handled = true;
        }
    }

    private void OnDeleteBlockInlineClick(object sender, RoutedEventArgs e)
    {
        if (sender is Button { Tag: string blockId })
        {
            _store.RemoveBlockById(blockId);
            e.Handled = true;
        }
    }

    private void OnResetFiltersClick(object sender, RoutedEventArgs e) => _store.ResetPreviewFilters();

    private void OnMinimizeWindowClick(object sender, RoutedEventArgs e) => WindowState = WindowState.Minimized;

    private void OnMaximizeWindowClick(object sender, RoutedEventArgs e) =>
        WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized;

    private void OnExitClick(object sender, RoutedEventArgs e) => Close();
}

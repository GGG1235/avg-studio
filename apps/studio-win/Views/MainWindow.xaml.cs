using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using AvgStudio.Win.Interop;
using AvgStudio.Win.State;
using Microsoft.Win32;

namespace AvgStudio.Win.Views;

/// <summary>
/// Windows 主工作台窗口：装配原生 `StageViewportHost`、Win11 毛玻璃深浅外观切换、多片段导航、素材库缩略图与实时调色滑块。
/// </summary>
public sealed partial class MainWindow : Window
{
    private readonly StudioViewStore _store;
    private bool _isDarkMode = true;
    private bool _isFlowFullscreen;
    private bool _isPanningFlow;
    private Point _panStartScreen;
    private double _panOriginX;
    private double _panOriginY;

    public MainWindow(StudioViewStore store)
    {
        InitializeComponent();
        _store = store;
        DataContext = _store;
        ViewportContainer.Child = new StageViewportHost(_store);
        SourceInitialized += (_, _) => Win11Backdrop.ApplyGlassBackdrop(this, _isDarkMode);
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
        else if (e.Key == Key.Escape && _isFlowFullscreen)
        {
            ToggleFlowMapFullscreen();
            e.Handled = true;
        }
    }

    private void OnReturnWelcomeClick(object sender, RoutedEventArgs e) => _store.ReturnToWelcome();

    private void OnNewProjectClick(object sender, RoutedEventArgs e) => _store.CreateNewBlankProject();

    private void OnOpenRecentProjectClick(object sender, RoutedEventArgs e)
    {
        if (sender is Button { Tag: string path } && System.IO.File.Exists(path))
        {
            _store.OpenProjectFromDisk(path);
        }
    }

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

    private void OnCopyMcpConfigClick(object sender, RoutedEventArgs e)
    {
        string json = _store.BuildMcpClientConfigJson();
        Clipboard.SetText(json);
    }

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

    private void OnSwitchJaJpClick(object sender, RoutedEventArgs e) => _store.SwitchLocale("ja-JP");

    private void OnSwitchDeDeClick(object sender, RoutedEventArgs e) => _store.SwitchLocale("de-DE");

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

    private void OnSkinAccentClick(object sender, RoutedEventArgs e)
    {
        if (sender is Button { Tag: string hex })
        {
            _store.SetSkinAccent(hex);
        }
    }

    private void OnSkinBackdropClick(object sender, RoutedEventArgs e)
    {
        if (sender is Button { Tag: string payload })
        {
            string[] parts = payload.Split('|');
            if (parts.Length == 2)
            {
                _store.SetSkinBackdrop(parts[0], parts[1]);
            }
        }
    }

    private void OnResetSkinClick(object sender, RoutedEventArgs e) => _store.ResetInGameUiSkin();

    private void OnAssetCategoryClick(object sender, RoutedEventArgs e)
    {
        if (sender is Button { Tag: string category })
        {
            _store.SetAssetCategory(category);
        }
    }

    private void OnLaunchStandalonePlayerClick(object sender, RoutedEventArgs e) => _store.LaunchStandalonePlayer();

    private void OnSelectFragmentClick(object sender, RoutedEventArgs e)
    {
        if (sender is Button { Tag: string fragmentId })
        {
            _store.SelectFragment(fragmentId);
        }
    }

    private void OnCreateFragmentClick(object sender, RoutedEventArgs e) => _store.CreateNewFragment();

    private void OnAddBranchOptionClick(object sender, RoutedEventArgs e) => _store.AddBranchOptionRow();

    private void OnRemoveBranchOptionClick(object sender, RoutedEventArgs e)
    {
        if (sender is Button { DataContext: EditableBranchOption opt })
        {
            _store.RemoveBranchOptionRow(opt);
        }
    }

    private void OnFlowNodeClick(object sender, MouseButtonEventArgs e)
    {
        if (sender is FrameworkElement { DataContext: FlowNodeCard card })
        {
            _store.SelectFragment(card.FragmentId);
            if (_isFlowFullscreen)
            {
                ToggleFlowMapFullscreen();
            }
            e.Handled = true;
        }
    }

    private void OnFlowMapMouseWheel(object sender, MouseWheelEventArgs e)
    {
        double factor = e.Delta > 0 ? 1.12 : 0.89;
        SetFlowZoom(FlowMapScale.ScaleX * factor);
        e.Handled = true;
    }

    private void OnFlowZoomInClick(object sender, RoutedEventArgs e) => SetFlowZoom(FlowMapScale.ScaleX * 1.18);

    private void OnFlowZoomOutClick(object sender, RoutedEventArgs e) => SetFlowZoom(FlowMapScale.ScaleX * 0.84);

    private void OnFlowResetViewClick(object sender, RoutedEventArgs e)
    {
        FlowMapScale.ScaleX = 1.0;
        FlowMapScale.ScaleY = 1.0;
        FlowMapTranslate.X = 0.0;
        FlowMapTranslate.Y = 0.0;
        FlowZoomLabel.Text = "100%";
    }

    private void SetFlowZoom(double targetScale)
    {
        double clamped = Math.Clamp(targetScale, 0.35, 2.5);
        FlowMapScale.ScaleX = clamped;
        FlowMapScale.ScaleY = clamped;
        FlowZoomLabel.Text = $"{Math.Round(clamped * 100)}%";
    }

    private void OnFlowMapMouseDown(object sender, MouseButtonEventArgs e)
    {
        _isPanningFlow = true;
        _panStartScreen = e.GetPosition(FlowMapContainer);
        _panOriginX = FlowMapTranslate.X;
        _panOriginY = FlowMapTranslate.Y;
        FlowMapContainer.CaptureMouse();
    }

    private void OnFlowMapMouseMove(object sender, MouseEventArgs e)
    {
        if (!_isPanningFlow)
        {
            return;
        }
        Point cur = e.GetPosition(FlowMapContainer);
        FlowMapTranslate.X = _panOriginX + (cur.X - _panStartScreen.X);
        FlowMapTranslate.Y = _panOriginY + (cur.Y - _panStartScreen.Y);
    }

    private void OnFlowMapMouseUp(object sender, MouseButtonEventArgs e)
    {
        if (_isPanningFlow)
        {
            _isPanningFlow = false;
            FlowMapContainer.ReleaseMouseCapture();
        }
    }

    private void OnToggleFlowFullscreenClick(object sender, RoutedEventArgs e) => ToggleFlowMapFullscreen();

    /// <summary>
    /// 在小抽屉模式与全工作区大画布模式之间无缝切换叙事地图（规避 Win32 HwndHost 置顶遮挡）。
    /// </summary>
    private void ToggleFlowMapFullscreen()
    {
        _isFlowFullscreen = !_isFlowFullscreen;
        if (_isFlowFullscreen)
        {
            FlowMapTabSlot.Child = null;
            FlowMapFullscreenSlot.Child = FlowMapContainer;
            FlowMapFullscreenSlot.Visibility = Visibility.Visible;
            MainWorkspaceGrid.Visibility = Visibility.Collapsed;
            FlowExpandButton.Content = _store["flow.collapse"];
        }
        else
        {
            FlowMapFullscreenSlot.Child = null;
            FlowMapFullscreenSlot.Visibility = Visibility.Collapsed;
            FlowMapTabSlot.Child = FlowMapContainer;
            MainWorkspaceGrid.Visibility = Visibility.Visible;
            FlowExpandButton.Content = _store["flow.expand"];
        }
    }

    private void OnAssetTileClick(object sender, RoutedEventArgs e)
    {
        if (sender is Button { DataContext: AssetTileItem tile })
        {
            _store.InsertAssetTile(tile);
        }
    }

    /// <summary>
    /// 一键热切换深色毛玻璃与浅色雅致毛玻璃工作台外观（同步更新 Win11 DWM 标题栏与全部共享画刷）。
    /// </summary>
    private void OnToggleAppearanceClick(object sender, RoutedEventArgs e)
    {
        _isDarkMode = !_isDarkMode;
        Win11Backdrop.ApplyGlassBackdrop(this, _isDarkMode);

        if (_isDarkMode)
        {
            SetBrushColor("BgCanvasBrush", "#B80D0F14");
            SetBrushColor("BgHeaderBrush", "#A613161D");
            SetBrushColor("BgSurfaceBrush", "#9E171A23");
            SetBrushColor("BgInputBrush", "#88101218");
            SetBrushColor("BorderHairlineBrush", "#1EFFFFFF");
            SetBrushColor("TextPrimaryBrush", "#F3F5F9");
            SetBrushColor("TextSecondaryBrush", "#9DA5B6");
            SetBrushColor("TextMutedBrush", "#6B7385");
            Foreground = new SolidColorBrush((Color)ColorConverter.ConvertFromString("#F3F5F9"));
        }
        else
        {
            SetBrushColor("BgCanvasBrush", "#CCF4F5F8");
            SetBrushColor("BgHeaderBrush", "#D8FFFFFF");
            SetBrushColor("BgSurfaceBrush", "#D4FFFFFF");
            SetBrushColor("BgInputBrush", "#E6F8FAFC");
            SetBrushColor("BorderHairlineBrush", "#220F172A");
            SetBrushColor("TextPrimaryBrush", "#18181B");
            SetBrushColor("TextSecondaryBrush", "#52525B");
            SetBrushColor("TextMutedBrush", "#71717A");
            Foreground = new SolidColorBrush((Color)ColorConverter.ConvertFromString("#18181B"));
        }
    }

    private void SetBrushColor(string key, string hex)
    {
        if (TryFindResource(key) is SolidColorBrush brush && !brush.IsFrozen)
        {
            brush.Color = (Color)ColorConverter.ConvertFromString(hex);
        }
    }

    private void OnMinimizeWindowClick(object sender, RoutedEventArgs e) => WindowState = WindowState.Minimized;

    private void OnMaximizeWindowClick(object sender, RoutedEventArgs e) =>
        WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized;

    private void OnExitClick(object sender, RoutedEventArgs e) => Close();
}

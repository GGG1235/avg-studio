using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Text.Json;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using AvgStudio.Win.Interop;

namespace AvgStudio.Win.State;

/// <summary>
/// 列表中单条指令积木的轻量只读视图项（含行号、分类强调色与角色首字徽标）。
/// </summary>
public sealed record BlockListItem(
    string IndexLabel,
    string BlockId,
    string BlockKind,
    string TypeKey,
    string DisplayTitle,
    string PrimaryText,
    string SecondaryText,
    string AccentHex,
    string AvatarInitial);

/// <summary>
/// 叙事流程图画布中的单个可视化节点卡片数据。
/// </summary>
public sealed record FlowNodeCard(
    string FragmentId,
    string Name,
    double X,
    double Y,
    string BlockBadge,
    bool IsEntry);

/// <summary>
/// 叙事流程图节点之间的平滑贝塞尔连线几何数据。
/// </summary>
public sealed record FlowEdgeCurve(Geometry PathGeometry);

/// <summary>
/// 当前章节内可切换的剧本片段标签项（激活态带珊瑚红边框高光）。
/// </summary>
public sealed record FragmentTabItem(string FragmentId, string Name, bool IsActive, string BorderHex);

/// <summary>
/// 欢迎页历史项目 / 示例工程条目（持久化至 `%LOCALAPPDATA%\AvgStudio\recent_projects.json`）。
/// </summary>
public sealed record RecentProjectItem(string Name, string FilePath, string LastOpenedLabel);

/// <summary>
/// 检查器中可零代码直接编辑的单条分支选项（选项文字 + 目标跳转片段 + 保留既有条件标志）。
/// </summary>
public sealed class EditableBranchOption : INotifyPropertyChanged
{
    private string _label;
    private string _targetFragmentId;

    public EditableBranchOption(
        string label,
        string targetFragmentId,
        string? visibleIfFlag = null,
        string? requiredFlag = null)
    {
        _label = label;
        _targetFragmentId = targetFragmentId;
        VisibleIfFlag = visibleIfFlag;
        RequiredFlag = requiredFlag;
    }

    public event PropertyChangedEventHandler? PropertyChanged;

    public string? VisibleIfFlag { get; }

    public string? RequiredFlag { get; }

    public string Label
    {
        get => _label;
        set
        {
            _label = value ?? string.Empty;
            PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(Label)));
        }
    }

    public string TargetFragmentId
    {
        get => _targetFragmentId;
        set
        {
            _targetFragmentId = value ?? "frag-main";
            PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(TargetFragmentId)));
        }
    }
}

/// <summary>
/// 素材库中的单个资源缩略图卡片（支持 PNG/JPG/WebP 实时缩略图与音频条目）。
/// </summary>
public sealed record AssetTileItem(
    string RelativeUri,
    string FileName,
    string Kind,
    string KindBadge,
    string SizeLabel,
    ImageSource? Thumbnail,
    System.Windows.Visibility PlaceholderVisibility,
    Stretch ThumbnailStretch);

/// <summary>
/// Windows 原生壳视图状态仓库：驱动 M2 全量 28 种积木、4 套 11 槽位主题、叙事流程图静态诊断与九宫格智能检查器。
/// </summary>
public sealed class StudioViewStore : INotifyPropertyChanged, IDisposable
{
    private nint _handle;
    private ulong _revision = 1;
    private int _undoCount;
    private int _redoCount;
    private string? _currentProjectFilePath;
    private FileSystemWatcher? _projectWatcher;
    private DateTime _lastSelfSaveUtc = DateTime.MinValue;
    private DateTime _lastExternalReloadUtc = DateTime.MinValue;
    private BlockListItem? _selectedBlock;
    private string _editPrimaryText = string.Empty;
    private string _editSecondaryText = string.Empty;
    private string _onStageSummary = "-";
    private string _activeChapterId = "ch-01";
    private string _activeFragmentId = "frag-main";
    private string _blockSearchQuery = string.Empty;
    private readonly List<BlockListItem> _allFragmentBlocks = [];
    private readonly Dictionary<string, Dictionary<string, string>> _scriptTranslations = [];
    private string _scriptEditLocale = "default";
    private string _activeAssetCategory = "all";
    private readonly List<AssetTileItem> _allProjectAssets = [];
    private double _previewZoom = 1.0;
    private double _previewVignette;
    private double _previewBloom;
    private double _previewSaturation = 1.0;
    private double _previewTemperature;
    private string _skinAccentHex = "#F25C66";
    private string _skinBgHex = "#0F121A";
    private string _skinTextHex = "#F5F7FA";
    private double _skinOpacity = 0.86;
    private double _skinCornerRadius = 14.0;
    private long? _latestSnapshotId;
    private string _statusBanner = string.Empty;
    private bool _isWelcomeOpen = true;

    public StudioViewStore()
    {
        _handle = AvgFfiNative.Create();
        LoadRecentProjects();
        ReloadFromCoreSnapshot();
    }

    private static string RecentProjectsFilePath =>
        Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "AvgStudio",
            "recent_projects.json");

    private void LoadRecentProjects()
    {
        RecentProjects.Clear();
        HashSet<string> seen = new(StringComparer.OrdinalIgnoreCase);

        if (File.Exists(RecentProjectsFilePath))
        {
            try
            {
                string raw = File.ReadAllText(RecentProjectsFilePath);
                List<RecentProjectItem>? saved = JsonSerializer.Deserialize<List<RecentProjectItem>>(raw);
                if (saved is not null)
                {
                    foreach (RecentProjectItem item in saved)
                    {
                        if (File.Exists(item.FilePath) && seen.Add(item.FilePath))
                        {
                            RecentProjects.Add(item);
                        }
                    }
                }
            }
            catch
            {
                // 历史列表文件损坏时忽略并重新构建
            }
        }

        // 自动枚举仓库 examples/*/project.json 下的全部内置示例（无需硬编码列表）
        string? dir = AppContext.BaseDirectory;
        for (int depth = 0; depth < 7 && !string.IsNullOrEmpty(dir); depth++)
        {
            string examplesDir = Path.Combine(dir, "examples");
            if (Directory.Exists(examplesDir))
            {
                foreach (string subDir in Directory.EnumerateDirectories(examplesDir))
                {
                    string candidate = Path.Combine(subDir, "project.json");
                    if (File.Exists(candidate) && seen.Add(candidate))
                    {
                        string slug = Path.GetFileName(subDir);
                        RecentProjects.Add(new RecentProjectItem(
                            ReadProjectDisplayName(candidate, slug),
                            candidate,
                            "Example"));
                    }
                }
                break;
            }
            dir = Directory.GetParent(dir)?.FullName;
        }
        Notify(nameof(HasRecentProjects));
        Notify(nameof(EmptyRecentVisibility));
    }

    private void RecordRecentProject(string filePath)
    {
        string full = Path.GetFullPath(filePath);
        string name = ReadProjectDisplayName(full, Path.GetFileName(Path.GetDirectoryName(full)) ?? "Project");
        string stamp = DateTime.Now.ToString("yyyy-MM-dd HH:mm");

        for (int i = RecentProjects.Count - 1; i >= 0; i--)
        {
            if (string.Equals(RecentProjects[i].FilePath, full, StringComparison.OrdinalIgnoreCase))
            {
                RecentProjects.RemoveAt(i);
            }
        }
        RecentProjects.Insert(0, new RecentProjectItem(name, full, stamp));
        while (RecentProjects.Count > 12)
        {
            RecentProjects.RemoveAt(RecentProjects.Count - 1);
        }

        try
        {
            string? dir = Path.GetDirectoryName(RecentProjectsFilePath);
            if (!string.IsNullOrEmpty(dir))
            {
                Directory.CreateDirectory(dir);
            }
            File.WriteAllText(
                RecentProjectsFilePath,
                JsonSerializer.Serialize(RecentProjects.ToList(), new JsonSerializerOptions { WriteIndented = true }));
        }
        catch
        {
            // 写历史记录失败不影响主编辑流程
        }
        Notify(nameof(HasRecentProjects));
        Notify(nameof(EmptyRecentVisibility));
    }

    private static string ReadProjectDisplayName(string projectJsonPath, string fallback)
    {
        try
        {
            using JsonDocument doc = JsonDocument.Parse(File.ReadAllText(projectJsonPath));
            if (doc.RootElement.TryGetProperty("name", out JsonElement nameEl)
                && nameEl.ValueKind == JsonValueKind.String
                && !string.IsNullOrWhiteSpace(nameEl.GetString()))
            {
                return nameEl.GetString()!;
            }
        }
        catch
        {
            // 回退目录名
        }
        return fallback;
    }

    public ObservableCollection<RecentProjectItem> RecentProjects { get; } = [];

    public bool HasRecentProjects => RecentProjects.Count > 0;

    public System.Windows.Visibility EmptyRecentVisibility =>
        RecentProjects.Count == 0 ? System.Windows.Visibility.Visible : System.Windows.Visibility.Collapsed;

    public bool IsWelcomeOpen
    {
        get => _isWelcomeOpen;
        private set
        {
            if (_isWelcomeOpen == value)
            {
                return;
            }
            _isWelcomeOpen = value;
            Notify(nameof(IsWelcomeOpen));
            Notify(nameof(WelcomeVisibility));
            Notify(nameof(EditorVisibility));
        }
    }

    public System.Windows.Visibility WelcomeVisibility =>
        _isWelcomeOpen ? System.Windows.Visibility.Visible : System.Windows.Visibility.Collapsed;

    public System.Windows.Visibility EditorVisibility =>
        _isWelcomeOpen ? System.Windows.Visibility.Collapsed : System.Windows.Visibility.Visible;

    public void ReturnToWelcome()
    {
        LoadRecentProjects();
        IsWelcomeOpen = true;
    }

    public event PropertyChangedEventHandler? PropertyChanged;

    public ObservableCollection<BlockListItem> Blocks { get; } = [];

    public ObservableCollection<string> FlowGraphItems { get; } = [];

    public ObservableCollection<FlowNodeCard> FlowNodes { get; } = [];

    public ObservableCollection<FlowEdgeCurve> FlowEdges { get; } = [];

    public ObservableCollection<FragmentTabItem> Fragments { get; } = [];

    public ObservableCollection<AssetTileItem> ProjectAssets { get; } = [];

    public ObservableCollection<string> SpeakerSuggestions { get; } = [];

    public ObservableCollection<string> ScriptLocaleOptions { get; } = ["default", "en-US", "ja-JP", "de-DE"];

    /// <summary>
    /// 独立于编辑器界面语言的剧本译文编辑语种（`"default"` 编辑默认原文；`"en-US"`/`"ja-JP"`/`"de-DE"` 或任意自定义代码如 `"ko-KR"` 编辑该语种译文）。
    /// </summary>
    public string ScriptEditLocale
    {
        get => _scriptEditLocale;
        set
        {
            string normalized = string.IsNullOrWhiteSpace(value) ? "default" : value.Trim();
            if (_scriptEditLocale == normalized)
            {
                return;
            }
            _scriptEditLocale = normalized;
            if (!ScriptLocaleOptions.Contains(normalized))
            {
                ScriptLocaleOptions.Add(normalized);
            }
            Notify(nameof(ScriptEditLocale));
            Notify(nameof(InspectorTextFieldLabel));
            ReloadFromCoreSnapshot();
        }
    }

    private string EffectiveScriptLocale =>
        _scriptEditLocale == "default" ? ActiveLocale : _scriptEditLocale;

    public ObservableCollection<EditableBranchOption> EditableBranchOptions { get; } = [];

    public System.Windows.Visibility BranchEditorVisibility =>
        _selectedBlock?.BlockKind == "branch"
            ? System.Windows.Visibility.Visible
            : System.Windows.Visibility.Collapsed;

    public string this[string i18nKey] => AvgFfiNative.Translate(_handle, i18nKey);

    public string ActiveLocale => AvgFfiNative.CurrentLocale(_handle);

    public string WindowTitle => $"{this["app.title"]} — {this["app.subtitle"]}";

    public string BlockCountLabel => $"{Blocks.Count} {this["panel.blocks.count_suffix"]}";

    public string OnStageCharactersText => _onStageSummary;

    public string StatusText =>
        string.IsNullOrEmpty(_statusBanner)
            ? $"{ActiveLocale} | v{_revision} | Undo: {_undoCount} | Redo: {_redoCount}"
            : $"{_statusBanner} | {ActiveLocale} | v{_revision}";

    public string? CurrentProjectFilePath => _currentProjectFilePath;

    public bool HasSelectedBlock => _selectedBlock is not null;

    public BlockListItem? SelectedBlock
    {
        get => _selectedBlock;
        set
        {
            _selectedBlock = value;
            _editPrimaryText = value?.PrimaryText ?? string.Empty;
            _editSecondaryText = value?.SecondaryText ?? string.Empty;
            Notify(nameof(SelectedBlock));
            Notify(nameof(HasSelectedBlock));
            Notify(nameof(EditPrimaryText));
            Notify(nameof(EditSecondaryText));
            LoadBranchOptionsForSelected(value?.BlockId);
            Notify(nameof(BranchEditorVisibility));
            if (value is not null)
            {
                DispatchAndRefresh(
                    new { cmd = "start_preview_at_block", block_id = value.BlockId },
                    reloadList: false);
            }
        }
    }

    public string EditPrimaryText
    {
        get => _editPrimaryText;
        set
        {
            _editPrimaryText = value;
            Notify(nameof(EditPrimaryText));
        }
    }

    public string EditSecondaryText
    {
        get => _editSecondaryText;
        set
        {
            _editSecondaryText = value;
            Notify(nameof(EditSecondaryText));
        }
    }

    /// <summary>
    /// 左侧剧本积木流实时关键词搜索过滤词（同时匹配台词正文、说话人与积木类型）。
    /// </summary>
    public string BlockSearchQuery
    {
        get => _blockSearchQuery;
        set
        {
            _blockSearchQuery = value ?? string.Empty;
            Notify(nameof(BlockSearchQuery));
            ApplyBlockSearchFilter();
        }
    }

    public bool AttachViewport(nint hwnd, uint width, uint height) =>
        _handle != nint.Zero && AvgFfiNative.AttachWin32Viewport(_handle, hwnd, width, height);

    public void ResizeViewport(uint width, uint height)
    {
        if (_handle != nint.Zero)
        {
            AvgFfiNative.ResizeViewport(_handle, width, height);
        }
    }

    public void RenderViewport()
    {
        if (_handle != nint.Zero)
        {
            _ = AvgFfiNative.RenderViewport(_handle);
        }
    }

    public void DetachViewport()
    {
        if (_handle != nint.Zero)
        {
            AvgFfiNative.DetachViewport(_handle);
        }
    }

    public string InspectorTextFieldLabel =>
        _scriptEditLocale == "default"
            ? (ActiveLocale == "zh-CN"
                ? this["inspector.field.text"]
                : $"{this["inspector.field.text"]} [{ActiveLocale}]")
            : $"{this["inspector.field.text"]} [{_scriptEditLocale}]";

    public void SwitchLocale(string localeCode)
    {
        DispatchAndRefresh(new { cmd = "set_locale", locale = localeCode }, reloadList: true);
        Notify("Item[]");
        Notify(nameof(WindowTitle));
        Notify(nameof(ActiveLocale));
        Notify(nameof(BlockCountLabel));
        Notify(nameof(InspectorTextFieldLabel));
        NotifyAssetCategoryBindings();
    }

    public void ToggleLocale() =>
        SwitchLocale(ActiveLocale switch
        {
            "zh-CN" => "en-US",
            "en-US" => "ja-JP",
            "ja-JP" => "de-DE",
            _ => "zh-CN",
        });

    public void SwitchTheme(string themeSlug) =>
        DispatchAndRefresh(new { cmd = "set_project_theme", theme = themeSlug }, reloadList: true);

    public void CreateTimeMachineSnapshot() =>
        DispatchAndRefresh(
            new { cmd = "create_time_machine_snapshot", label = $"v{_revision}" },
            reloadList: true);

    public void RestoreLatestSnapshot()
    {
        if (_latestSnapshotId is long id)
        {
            DispatchAndRefresh(
                new { cmd = "restore_time_machine_snapshot", snapshot_id = id },
                reloadList: true);
        }
    }

    public void ExportScriptCsv(string path) =>
        DispatchAndRefresh(new { cmd = "export_script_csv", path }, reloadList: false);

    public void ImportScriptCsv(string path) =>
        DispatchAndRefresh(new { cmd = "import_script_csv", path }, reloadList: true);

    public void ExportScriptMarkdown(string path) =>
        DispatchAndRefresh(new { cmd = "export_script_markdown", path }, reloadList: false);

    public void AddSampleDatabaseItem() =>
        DispatchAndRefresh(
            new
            {
                cmd = "upsert_database_row",
                collection_id = "items",
                row = new
                {
                    id = $"item-{_revision + 1}",
                    fields = new Dictionary<string, object> { ["title"] = "Charm", ["count"] = 1 }
                }
            },
            reloadList: true);

    public void ApplyAnchor(string anchorCode)
    {
        if (_selectedBlock is null)
        {
            return;
        }

        DispatchAndRefresh(
            new
            {
                cmd = "apply_anchor_preset",
                chapter_id = _activeChapterId,
                fragment_id = _activeFragmentId,
                block_id = _selectedBlock.BlockId,
                anchor = anchorCode
            },
            reloadList: true);
    }

    public void CreateNewBlankProject()
    {
        _currentProjectFilePath = null;
        _statusBanner = string.Empty;
        DispatchAndRefresh(
            new { cmd = "create_blank_project", project_id = "proj-new", project_name = "New Project" },
            reloadList: true);
        IsWelcomeOpen = false;
    }

    public void OpenProjectFromDisk(string filePath)
    {
        _currentProjectFilePath = filePath;
        _statusBanner = string.Empty;
        DispatchAndRefresh(new { cmd = "open_project_file", path = filePath }, reloadList: true);
        StartWatchingCurrentProject();
        RecordRecentProject(filePath);
        IsWelcomeOpen = false;
    }

    public void SaveProjectToDisk(string filePath)
    {
        _currentProjectFilePath = filePath;
        _lastSelfSaveUtc = DateTime.UtcNow;
        DispatchAndRefresh(new { cmd = "save_project_file", path = filePath }, reloadList: false);
        StartWatchingCurrentProject();
        RecordRecentProject(filePath);
    }

    /// <summary>
    /// 生成可供 Claude Desktop / Cursor / Codex / Antigravity 直接粘贴使用的标准 MCP JSON 配置。
    /// </summary>
    public string BuildMcpClientConfigJson()
    {
        string exePath = ResolveMcpServerExecutablePath();
        List<string> argsList = [];
        if (!string.IsNullOrEmpty(_currentProjectFilePath))
        {
            argsList.Add("--project");
            argsList.Add(_currentProjectFilePath);
        }

        var config = new
        {
            mcpServers = new Dictionary<string, object>
            {
                ["avg-studio"] = new
                {
                    command = exePath,
                    args = argsList
                }
            }
        };
        _statusBanner = this["status.mcp_config_copied"];
        Notify(nameof(StatusText));
        return JsonSerializer.Serialize(config, new JsonSerializerOptions { WriteIndented = true });
    }

    private static string ResolveMcpServerExecutablePath()
    {
        string? dir = AppContext.BaseDirectory;
        for (int depth = 0; depth < 7 && !string.IsNullOrEmpty(dir); depth++)
        {
            string releaseExe = Path.Combine(dir, "target", "release", "avg-mcp-server.exe");
            string debugExe = Path.Combine(dir, "target", "debug", "avg-mcp-server.exe");
            if (File.Exists(releaseExe))
            {
                return releaseExe;
            }
            if (File.Exists(debugExe))
            {
                return debugExe;
            }
            dir = Directory.GetParent(dir)?.FullName;
        }
        return "avg-mcp-server.exe";
    }

    /// <summary>
    /// 监听当前工程 `project.json` 的外部写入（例如外部 AI 通过 MCP 修改剧本），自动在 UI 线程热重载。
    /// </summary>
    private void StartWatchingCurrentProject()
    {
        _projectWatcher?.Dispose();
        _projectWatcher = null;
        if (string.IsNullOrEmpty(_currentProjectFilePath) || !File.Exists(_currentProjectFilePath))
        {
            return;
        }
        string? dir = Path.GetDirectoryName(_currentProjectFilePath);
        string file = Path.GetFileName(_currentProjectFilePath);
        if (string.IsNullOrEmpty(dir) || string.IsNullOrEmpty(file))
        {
            return;
        }

        var watcher = new FileSystemWatcher(dir, file)
        {
            NotifyFilter = NotifyFilters.LastWrite | NotifyFilters.Size,
            EnableRaisingEvents = true
        };
        watcher.Changed += OnExternalProjectFileChanged;
        _projectWatcher = watcher;
    }

    private void OnExternalProjectFileChanged(object sender, FileSystemEventArgs e)
    {
        DateTime now = DateTime.UtcNow;
        if ((now - _lastSelfSaveUtc).TotalMilliseconds < 600
            || (now - _lastExternalReloadUtc).TotalMilliseconds < 250)
        {
            return;
        }
        _lastExternalReloadUtc = now;

        System.Windows.Application.Current?.Dispatcher.BeginInvoke(() =>
        {
            if (!string.IsNullOrEmpty(_currentProjectFilePath) && File.Exists(_currentProjectFilePath))
            {
                DispatchAndRefresh(
                    new { cmd = "open_project_file", path = _currentProjectFilePath },
                    reloadList: true);
            }
        });
    }

    public void ExportStandalonePackage(string outputDir, string target = "windows_desktop")
    {
        DispatchAndRefresh(
            new { cmd = "export_standalone_package", output_dir = outputDir, target },
            reloadList: false);
        _statusBanner = $"{target}: {outputDir}";
        Notify(nameof(StatusText));
    }

    public void RunPerformanceAudit() =>
        DispatchAndRefresh(new { cmd = "run_performance_audit" }, reloadList: false);

    public void InsertStandardBlock(string blockKind)
    {
        string id = $"blk-{blockKind}-{_revision + 1}";
        object blockPayload = BuildDefaultBlockPayload(blockKind, id);

        DispatchAndRefresh(
            new
            {
                cmd = "insert_block",
                chapter_id = _activeChapterId,
                fragment_id = _activeFragmentId,
                index = Blocks.Count,
                block = blockPayload
            },
            reloadList: true);
    }

    public void RemoveSelectedBlock()
    {
        if (_selectedBlock is null)
        {
            return;
        }

        DispatchAndRefresh(
            new
            {
                cmd = "remove_block",
                chapter_id = _activeChapterId,
                fragment_id = _activeFragmentId,
                block_id = _selectedBlock.BlockId
            },
            reloadList: true);
        SelectedBlock = null;
    }

    public void ApplyInspectorChanges()
    {
        if (_selectedBlock is null)
        {
            return;
        }

        string id = _selectedBlock.BlockId;
        string targetLoc = _scriptEditLocale == "default" ? ActiveLocale : _scriptEditLocale;
        bool editingTranslation = _scriptEditLocale != "default" || ActiveLocale != "zh-CN";
        bool isTextBlock = _selectedBlock.BlockKind is ("dialogue" or "narration" or "floatingText");

        // 编辑指定译文语言时，仅写入对应语种的 script_translations（不覆盖默认原文；清空即恢复回退原文）
        if (editingTranslation && isTextBlock)
        {
            DispatchAndRefresh(
                new { cmd = "set_block_translation", key = id, locale = targetLoc, text = _editPrimaryText },
                reloadList: true);
            return;
        }
        if (editingTranslation && _selectedBlock.BlockKind == "branch")
        {
            for (int i = 0; i < EditableBranchOptions.Count; i++)
            {
                DispatchAndRefresh(
                    new
                    {
                        cmd = "set_block_translation",
                        key = $"{id}#opt{i}",
                        locale = targetLoc,
                        text = EditableBranchOptions[i].Label
                    },
                    reloadList: i == EditableBranchOptions.Count - 1);
            }
            return;
        }

        object? replacement = _selectedBlock.BlockKind switch
        {
            "dialogue" => new { type = "dialogue", id, speaker = _editSecondaryText, text = _editPrimaryText },
            "narration" => new { type = "narration", id, text = _editPrimaryText },
            "floatingText" => new
            {
                type = "floatingText",
                id,
                text = _editPrimaryText,
                x_percent = 50.0,
                y_percent = 40.0,
                duration_ms = 1200
            },
            "scene" => new
            {
                type = "scene",
                id,
                scene_id = _editSecondaryText,
                background_uri = _editPrimaryText,
                transition_ms = 500
            },
            "characterStage" => new
            {
                type = "characterStage",
                id,
                character_id = _editSecondaryText,
                portrait_uri = _editPrimaryText,
                x_percent = 50.0,
                y_percent = 55.0,
                scale = 1.0
            },
            "sound" => new
            {
                type = "sound",
                id,
                channel = string.IsNullOrWhiteSpace(_editSecondaryText) ? "bgm" : _editSecondaryText,
                audio_uri = _editPrimaryText,
                loop_playback = true
            },
            "branch" => new
            {
                type = "branch",
                id,
                options = EditableBranchOptions.Select(o => new
                {
                    label = o.Label,
                    target_fragment_id = o.TargetFragmentId,
                    visible_if_flag = o.VisibleIfFlag,
                    required_flag = o.RequiredFlag,
                }).ToArray()
            },
            "particle" => new
            {
                type = "particle",
                id,
                enabled = true,
                preset = string.IsNullOrWhiteSpace(_editPrimaryText) ? "snow" : _editPrimaryText.Trim(),
                intensity = 0.6
            },
            "switchDialogueStyle" => new
            {
                type = "switchDialogueStyle",
                id,
                style = string.IsNullOrWhiteSpace(_editPrimaryText) ? "bottom_adv" : _editPrimaryText.Trim()
            },
            "callFragment" => new
            {
                type = "callFragment",
                id,
                target_fragment_id = string.IsNullOrWhiteSpace(_editPrimaryText) ? _activeFragmentId : _editPrimaryText.Trim()
            },
            "setVar" => new
            {
                type = "setVar",
                id,
                variable_key = string.IsNullOrWhiteSpace(_editSecondaryText) ? "flag_a" : _editSecondaryText.Trim(),
                value = ParseVariableLiteral(_editPrimaryText),
                persistent_global = false
            },
            _ => null,
        };

        if (replacement is not null)
        {
            DispatchAndRefresh(
                new { cmd = "replace_block", chapter_id = _activeChapterId, fragment_id = _activeFragmentId, block = replacement },
                reloadList: true);
        }
    }

    public double PreviewZoom
    {
        get => _previewZoom;
        set
        {
            _previewZoom = value;
            Notify(nameof(PreviewZoom));
            ApplyLiveCameraFilters();
        }
    }

    public double PreviewVignette
    {
        get => _previewVignette;
        set
        {
            _previewVignette = value;
            Notify(nameof(PreviewVignette));
            ApplyLiveCameraFilters();
        }
    }

    public double PreviewBloom
    {
        get => _previewBloom;
        set
        {
            _previewBloom = value;
            Notify(nameof(PreviewBloom));
            ApplyLiveCameraFilters();
        }
    }

    public double PreviewSaturation
    {
        get => _previewSaturation;
        set
        {
            _previewSaturation = value;
            Notify(nameof(PreviewSaturation));
            ApplyLiveCameraFilters();
        }
    }

    public double PreviewTemperature
    {
        get => _previewTemperature;
        set
        {
            _previewTemperature = value;
            Notify(nameof(PreviewTemperature));
            ApplyLiveCameraFilters();
        }
    }

    public double SkinOpacity
    {
        get => _skinOpacity;
        set
        {
            _skinOpacity = value;
            Notify(nameof(SkinOpacity));
            ApplyInGameUiSkin();
        }
    }

    public double SkinCornerRadius
    {
        get => _skinCornerRadius;
        set
        {
            _skinCornerRadius = value;
            Notify(nameof(SkinCornerRadius));
            ApplyInGameUiSkin();
        }
    }

    public void SetSkinAccent(string hex)
    {
        _skinAccentHex = hex;
        ApplyInGameUiSkin();
    }

    public void SetSkinBackdrop(string bgHex, string textHex)
    {
        _skinBgHex = bgHex;
        _skinTextHex = textHex;
        ApplyInGameUiSkin();
    }

    public void ResetInGameUiSkin()
    {
        _skinAccentHex = "#F25C66";
        _skinBgHex = "#0F121A";
        _skinTextHex = "#F5F7FA";
        _skinOpacity = 0.86;
        _skinCornerRadius = 14.0;
        Notify(nameof(SkinOpacity));
        Notify(nameof(SkinCornerRadius));
        ApplyInGameUiSkin();
    }

    private void ApplyInGameUiSkin() =>
        DispatchAndRefresh(
            new
            {
                cmd = "update_in_game_ui_skin",
                skin = new
                {
                    accent_hex = _skinAccentHex,
                    dialogue_bg_hex = _skinBgHex,
                    dialogue_opacity = (float)_skinOpacity,
                    text_hex = _skinTextHex,
                    corner_radius_px = (float)_skinCornerRadius,
                    hud_visible = true
                }
            },
            reloadList: false);

    public void ResetPreviewFilters()
    {
        _previewZoom = 1.0;
        _previewVignette = 0.0;
        _previewBloom = 0.0;
        _previewSaturation = 1.0;
        _previewTemperature = 0.0;
        Notify(nameof(PreviewZoom));
        Notify(nameof(PreviewVignette));
        Notify(nameof(PreviewBloom));
        Notify(nameof(PreviewSaturation));
        Notify(nameof(PreviewTemperature));
        ApplyLiveCameraFilters();
    }

    private void ApplyLiveCameraFilters() =>
        DispatchAndRefresh(
            new
            {
                cmd = "set_preview_camera_filter",
                zoom = (float)_previewZoom,
                vignette = (float)_previewVignette,
                bloom = (float)_previewBloom,
                saturation = (float)_previewSaturation,
                temperature = (float)_previewTemperature
            },
            reloadList: false);

    public void MoveBlock(string blockId, int delta) =>
        DispatchAndRefresh(
            new
            {
                cmd = "move_block",
                chapter_id = _activeChapterId,
                fragment_id = _activeFragmentId,
                block_id = blockId,
                delta
            },
            reloadList: true);

    public void RemoveBlockById(string blockId)
    {
        DispatchAndRefresh(
            new
            {
                cmd = "remove_block",
                chapter_id = _activeChapterId,
                fragment_id = _activeFragmentId,
                block_id = blockId
            },
            reloadList: true);
        if (_selectedBlock?.BlockId == blockId)
        {
            SelectedBlock = null;
        }
    }

    /// <summary>
    /// 切换当前正在编辑的剧本片段（支持从顶部片段标签或叙事地图节点直接跳转）。
    /// </summary>
    public void CreateNewFragment()
    {
        int nextNum = Fragments.Count + 1;
        DispatchAndRefresh(
            new { cmd = "create_fragment", chapter_id = _activeChapterId, name = $"route_{nextNum:D2}" },
            reloadList: true);
        if (Fragments.Count > 0)
        {
            SelectFragment(Fragments[^1].FragmentId);
        }
    }

    public void AddBranchOptionRow()
    {
        string target = Fragments.FirstOrDefault()?.FragmentId ?? _activeFragmentId;
        EditableBranchOptions.Add(new EditableBranchOption("Option", target));
    }

    public void RemoveBranchOptionRow(EditableBranchOption option)
    {
        if (EditableBranchOptions.Count > 1)
        {
            EditableBranchOptions.Remove(option);
        }
    }

    private void LoadBranchOptionsForSelected(string? blockId)
    {
        EditableBranchOptions.Clear();
        if (string.IsNullOrEmpty(blockId) || _selectedBlock?.BlockKind != "branch")
        {
            return;
        }
        try
        {
            string raw = AvgFfiNative.SnapshotJson(_handle);
            using JsonDocument doc = JsonDocument.Parse(raw);
            JsonElement chapters = doc.RootElement.GetProperty("project").GetProperty("chapters");
            if (chapters.GetArrayLength() == 0)
            {
                return;
            }
            foreach (JsonElement frag in chapters[0].GetProperty("fragments").EnumerateArray())
            {
                if (frag.GetProperty("id").GetString() != _activeFragmentId)
                {
                    continue;
                }
                foreach (JsonElement blk in frag.GetProperty("blocks").EnumerateArray())
                {
                    if (blk.GetProperty("id").GetString() == blockId
                        && blk.TryGetProperty("options", out JsonElement opts))
                    {
                        int optIdx = 0;
                        foreach (JsonElement opt in opts.EnumerateArray())
                        {
                            string lbl = opt.GetProperty("label").GetString() ?? "Option";
                            string effLoc = EffectiveScriptLocale;
                            if (effLoc != "zh-CN"
                                && _scriptTranslations.TryGetValue(effLoc, out Dictionary<string, string>? locTable)
                                && locTable.TryGetValue($"{blockId}#opt{optIdx}", out string? translated)
                                && !string.IsNullOrEmpty(translated))
                            {
                                lbl = translated;
                            }
                            string tgt = opt.GetProperty("target_fragment_id").GetString() ?? _activeFragmentId;
                            string? visFlag = TryString(opt, "visible_if_flag");
                            string? reqFlag = TryString(opt, "required_flag");
                            EditableBranchOptions.Add(new EditableBranchOption(lbl, tgt, visFlag, reqFlag));
                            optIdx++;
                        }
                        return;
                    }
                }
            }
        }
        catch
        {
            // 忽略快照解析异常
        }
    }

    public void SelectFragment(string fragmentId)
    {
        if (string.IsNullOrWhiteSpace(fragmentId) || _activeFragmentId == fragmentId)
        {
            return;
        }
        _activeFragmentId = fragmentId;
        _selectedBlock = null;
        ReloadFromCoreSnapshot();
    }

    /// <summary>
    /// 点击素材库缩略图卡片，按资产类型一键插入对应场景/立绘/音频积木。
    /// </summary>
    public void InsertAssetTile(AssetTileItem tile)
    {
        string id = $"blk-asset-{_revision + 1}";
        object payload = tile.Kind switch
        {
            "bg" => new
            {
                type = "scene",
                id,
                scene_id = Path.GetFileNameWithoutExtension(tile.FileName),
                background_uri = tile.RelativeUri,
                transition_ms = 500
            },
            "character" => new
            {
                type = "characterStage",
                id,
                character_id = Path.GetFileNameWithoutExtension(tile.FileName),
                portrait_uri = tile.RelativeUri,
                x_percent = 50.0,
                y_percent = 58.0,
                scale = 1.0
            },
            _ => new
            {
                type = "sound",
                id,
                channel = "bgm",
                audio_uri = tile.RelativeUri,
                loop_playback = true
            },
        };

        DispatchAndRefresh(
            new
            {
                cmd = "insert_block",
                chapter_id = _activeChapterId,
                fragment_id = _activeFragmentId,
                index = Blocks.Count,
                block = payload
            },
            reloadList: true);
    }

    /// <summary>
    /// 直接唤起同仓库编译好的 6 MB 独立桌面播放器试玩当前工程。
    /// </summary>
    public void LaunchStandalonePlayer()
    {
        string? projectDir = !string.IsNullOrEmpty(_currentProjectFilePath)
            ? Path.GetDirectoryName(_currentProjectFilePath)
            : null;
        if (string.IsNullOrEmpty(projectDir))
        {
            return;
        }

        string? dir = AppContext.BaseDirectory;
        for (int depth = 0; depth < 7 && !string.IsNullOrEmpty(dir); depth++)
        {
            string releaseExe = Path.Combine(dir, "target", "release", "avg-player-desktop.exe");
            string debugExe = Path.Combine(dir, "target", "debug", "avg-player-desktop.exe");
            string? exe = File.Exists(releaseExe) ? releaseExe : File.Exists(debugExe) ? debugExe : null;
            if (exe is not null)
            {
                Process.Start(new ProcessStartInfo
                {
                    FileName = exe,
                    Arguments = $"--project \"{projectDir}\"",
                    UseShellExecute = false
                });
                return;
            }
            dir = Directory.GetParent(dir)?.FullName;
        }
    }

    public void ApplyStageMatrix(float xPercent, float yPercent, float scale)
    {
        if (_selectedBlock is null)
        {
            return;
        }

        DispatchAndRefresh(
            new
            {
                cmd = "apply_stage_matrix",
                chapter_id = _activeChapterId,
                fragment_id = _activeFragmentId,
                block_id = _selectedBlock.BlockId,
                x_percent = xPercent,
                y_percent = yPercent,
                scale
            },
            reloadList: true);
    }

    public void PlayFromStart() =>
        DispatchAndRefresh(new { cmd = "start_preview_from_start" }, reloadList: false);

    public void PlayFromSelected()
    {
        if (_selectedBlock is not null)
        {
            DispatchAndRefresh(
                new { cmd = "start_preview_at_block", block_id = _selectedBlock.BlockId },
                reloadList: false);
        }
    }

    public void StepPreview() =>
        DispatchAndRefresh(new { cmd = "step_preview" }, reloadList: false);

    public void RollbackPreview() =>
        DispatchAndRefresh(new { cmd = "rollback_preview", steps = 1 }, reloadList: false);

    public void QuickSavePreview() =>
        DispatchAndRefresh(new { cmd = "save_preview_slot", slot_index = 1 }, reloadList: false);

    public void QuickLoadPreview() =>
        DispatchAndRefresh(new { cmd = "load_preview_slot", slot_index = 1 }, reloadList: false);

    public void Undo() => DispatchAndRefresh(new { cmd = "undo" }, reloadList: true);

    public void Redo() => DispatchAndRefresh(new { cmd = "redo" }, reloadList: true);

    public void Dispose()
    {
        _projectWatcher?.Dispose();
        _projectWatcher = null;
        if (_handle != nint.Zero)
        {
            AvgFfiNative.DetachViewport(_handle);
            AvgFfiNative.Destroy(_handle);
            _handle = nint.Zero;
        }
    }

    private static object BuildDefaultBlockPayload(string blockKind, string id) => blockKind switch
    {
        "dialogue" => new { type = "dialogue", id, speaker = "Makoto", text = "..." },
        "floatingText" => new { type = "floatingText", id, text = "Chapter I", x_percent = 50.0, y_percent = 35.0, duration_ms = 1200 },
        "scene" => new
        {
            type = "scene",
            id,
            scene_id = "snow_station",
            background_uri = "backgrounds/station.webp",
            mouse_parallax_amplitude = 14.0,
            transition = new { mode = "rule_mask", mask_index = 8, softness = 0.08 },
            transition_ms = 600
        },
        "characterStage" => new
        {
            type = "characterStage",
            id,
            character_id = "makoto",
            portrait_uri = "characters/makoto.webp",
            anchor = "center",
            x_percent = 50.0,
            y_percent = 55.0,
            scale = 1.0
        },
        "camera" => new
        {
            type = "camera",
            id,
            offset_x = 0.0,
            offset_y = 0.0,
            zoom = 1.06,
            filters = new
            {
                vignette = 0.35,
                exposure = 0.05,
                brightness = 0.0,
                contrast = 1.05,
                saturation = 1.1,
                temperature = 0.12,
                lut_intensity = 0.4,
                bloom = 0.3,
                godray = 0.2,
                chromatic_aberration = 0.15,
                film_grain = 0.08,
                shockwave = 0.0,
                glitch = 0.0,
                crt_scanlines = 0.0,
                pixelate = 0.0,
                sharpen = 0.0,
                radial_blur = 0.0,
                motion_blur = 0.0,
                zoom_blur = 0.0,
                dof_blur = 0.0,
                sepia = 0.0,
                invert = 0.0
            },
            duration_ms = 600
        },
        "curtain" => new { type = "curtain", id, closed = true, mode = "cinematic_letterbox", color_hex = "#000000", duration_ms = 400 },
        "particle" => new { type = "particle", id, enabled = true, preset = "snow", intensity = 0.75 },
        "branch" => new
        {
            type = "branch",
            id,
            options = new[]
            {
                new { label = "Option A", target_fragment_id = "frag-main" },
                new { label = "Option B", target_fragment_id = "frag-main" }
            }
        },
        "if" => new
        {
            type = "if",
            id,
            variable_key = "affection",
            op = "gte",
            expected = 10,
            then_blocks = Array.Empty<object>(),
            else_blocks = Array.Empty<object>()
        },
        "setVar" => new { type = "setVar", id, variable_key = "affection", value = 10 },
        "sound" => new { type = "sound", id, channel = "bgm", audio_uri = "bgm/theme.ogg", loop_playback = true },
        "callFragment" => new { type = "callFragment", id, target_fragment_id = "frag-main" },
        "performanceSegment" => new
        {
            type = "performanceSegment",
            id,
            name = "Climax",
            duration_ms = 2000,
            keyframes = Array.Empty<object>()
        },
        _ => new { type = "narration", id, text = "..." },
    };

    private void DispatchAndRefresh(object commandPayload, bool reloadList)
    {
        string json = JsonSerializer.Serialize(commandPayload);
        string rawEnvelope = AvgFfiNative.DispatchCommandJson(_handle, json);
        ApplyDeltaEnvelope(rawEnvelope);

        if (reloadList)
        {
            ReloadFromCoreSnapshot();
        }
        RenderViewport();
    }

    private void ApplyDeltaEnvelope(string rawEnvelope)
    {
        using JsonDocument doc = JsonDocument.Parse(rawEnvelope);
        JsonElement root = doc.RootElement;
        if (!root.GetProperty("ok").GetBoolean())
        {
            return;
        }

        JsonElement data = root.GetProperty("data");
        _revision = data.GetProperty("revision").GetUInt64();
        _undoCount = data.GetProperty("undo_count").GetInt32();
        _redoCount = data.GetProperty("redo_count").GetInt32();
        Notify(nameof(StatusText));
    }

    private void ReloadFromCoreSnapshot()
    {
        string? prevSelectedId = _selectedBlock?.BlockId;
        string raw = AvgFfiNative.SnapshotJson(_handle);
        using JsonDocument doc = JsonDocument.Parse(raw);
        JsonElement root = doc.RootElement;

        _revision = root.GetProperty("revision").GetUInt64();
        _undoCount = root.GetProperty("undo_count").GetInt32();
        _redoCount = root.GetProperty("redo_count").GetInt32();

        Blocks.Clear();
        Fragments.Clear();
        _scriptTranslations.Clear();
        JsonElement projEl = root.GetProperty("project");
        if (projEl.TryGetProperty("script_translations", out JsonElement transRoot)
            && transRoot.ValueKind == JsonValueKind.Object)
        {
            foreach (JsonProperty locProp in transRoot.EnumerateObject())
            {
                if (locProp.Value.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }
                Dictionary<string, string> locMap = [];
                foreach (JsonProperty entry in locProp.Value.EnumerateObject())
                {
                    if (entry.Value.ValueKind == JsonValueKind.String)
                    {
                        locMap[entry.Name] = entry.Value.GetString() ?? string.Empty;
                    }
                }
                _scriptTranslations[locProp.Name] = locMap;
                if (!ScriptLocaleOptions.Contains(locProp.Name))
                {
                    ScriptLocaleOptions.Add(locProp.Name);
                }
            }
        }

        JsonElement chapters = projEl.GetProperty("chapters");
        if (chapters.GetArrayLength() > 0)
        {
            JsonElement firstChapter = chapters[0];
            _activeChapterId = firstChapter.GetProperty("id").GetString() ?? "ch-01";
            JsonElement frags = firstChapter.GetProperty("fragments");
            JsonElement? activeFrag = null;
            foreach (JsonElement frag in frags.EnumerateArray())
            {
                string fid = frag.GetProperty("id").GetString() ?? "frag-main";
                if (fid == _activeFragmentId)
                {
                    activeFrag = frag;
                }
            }
            if (activeFrag is null && frags.GetArrayLength() > 0)
            {
                activeFrag = frags[0];
                _activeFragmentId = activeFrag.Value.GetProperty("id").GetString() ?? "frag-main";
            }

            foreach (JsonElement frag in frags.EnumerateArray())
            {
                string fid = frag.GetProperty("id").GetString() ?? "frag-main";
                string fname = frag.GetProperty("name").GetString() ?? fid;
                bool active = fid == _activeFragmentId;
                Fragments.Add(new FragmentTabItem(fid, fname, active, active ? "#D8F25C66" : "#16FFFFFF"));
            }

            _allFragmentBlocks.Clear();
            if (activeFrag is JsonElement selectedFrag)
            {
                int lineNum = 1;
                foreach (JsonElement blk in selectedFrag.GetProperty("blocks").EnumerateArray())
                {
                    _allFragmentBlocks.Add(ParseBlockRow(blk, lineNum));
                    lineNum++;
                }
            }
            ApplyBlockSearchFilter();
        }
        Notify(nameof(BlockCountLabel));
        ScanProjectAssets();

        PopulateFlowAndAssist(root);

        _latestSnapshotId = null;
        if (root.TryGetProperty("snapshots", out JsonElement snaps) && snaps.GetArrayLength() > 0)
        {
            _latestSnapshotId = snaps[0].GetProperty("id").GetInt64();
        }

        if (prevSelectedId is not null)
        {
            SelectedBlock = Blocks.FirstOrDefault(b => b.BlockId == prevSelectedId);
        }
        Notify(nameof(StatusText));
    }

    private void ApplyBlockSearchFilter()
    {
        Blocks.Clear();
        string q = _blockSearchQuery.Trim();
        foreach (BlockListItem item in _allFragmentBlocks)
        {
            if (string.IsNullOrEmpty(q)
                || item.PrimaryText.Contains(q, StringComparison.OrdinalIgnoreCase)
                || item.SecondaryText.Contains(q, StringComparison.OrdinalIgnoreCase)
                || item.DisplayTitle.Contains(q, StringComparison.OrdinalIgnoreCase))
            {
                Blocks.Add(item);
            }
        }
        Notify(nameof(BlockCountLabel));
    }

    public string AssetCatAllLabel => $"{this["assets.cat_all"]} ({_allProjectAssets.Count})";

    public string AssetCatBgLabel =>
        $"{this["assets.cat_bg"]} ({_allProjectAssets.Count(a => a.Kind == "bg")})";

    public string AssetCatCharacterLabel =>
        $"{this["assets.cat_character"]} ({_allProjectAssets.Count(a => a.Kind == "character")})";

    public string AssetCatAudioLabel =>
        $"{this["assets.cat_audio"]} ({_allProjectAssets.Count(a => a.Kind == "audio")})";

    public string AssetCatAllBorderHex => _activeAssetCategory == "all" ? "#F25C66" : "#2D3342";

    public string AssetCatBgBorderHex => _activeAssetCategory == "bg" ? "#F25C66" : "#2D3342";

    public string AssetCatCharacterBorderHex => _activeAssetCategory == "character" ? "#F25C66" : "#2D3342";

    public string AssetCatAudioBorderHex => _activeAssetCategory == "audio" ? "#F25C66" : "#2D3342";

    public void SetAssetCategory(string category)
    {
        if (_activeAssetCategory == category)
        {
            return;
        }
        _activeAssetCategory = category;
        ApplyAssetCategoryFilter();
        NotifyAssetCategoryBindings();
    }

    private void NotifyAssetCategoryBindings()
    {
        Notify(nameof(AssetCatAllLabel));
        Notify(nameof(AssetCatBgLabel));
        Notify(nameof(AssetCatCharacterLabel));
        Notify(nameof(AssetCatAudioLabel));
        Notify(nameof(AssetCatAllBorderHex));
        Notify(nameof(AssetCatBgBorderHex));
        Notify(nameof(AssetCatCharacterBorderHex));
        Notify(nameof(AssetCatAudioBorderHex));
    }

    private void ApplyAssetCategoryFilter()
    {
        ProjectAssets.Clear();
        IEnumerable<AssetTileItem> filtered = _activeAssetCategory == "all"
            ? _allProjectAssets
            : _allProjectAssets.Where(a => a.Kind == _activeAssetCategory);
        foreach (AssetTileItem item in filtered)
        {
            ProjectAssets.Add(item);
        }
    }

    private void ScanProjectAssets()
    {
        _allProjectAssets.Clear();
        ProjectAssets.Clear();
        if (string.IsNullOrEmpty(_currentProjectFilePath))
        {
            NotifyAssetCategoryBindings();
            return;
        }
        string? projectDir = Path.GetDirectoryName(_currentProjectFilePath);
        if (string.IsNullOrEmpty(projectDir))
        {
            NotifyAssetCategoryBindings();
            return;
        }
        string assetsDir = Path.Combine(projectDir, "assets");
        if (!Directory.Exists(assetsDir))
        {
            NotifyAssetCategoryBindings();
            return;
        }

        foreach (string file in Directory.EnumerateFiles(assetsDir, "*", SearchOption.AllDirectories))
        {
            string ext = Path.GetExtension(file).ToLowerInvariant();
            if (ext is not (".png" or ".jpg" or ".jpeg" or ".webp" or ".gif" or ".glb" or ".gltf" or ".wav" or ".ogg"))
            {
                continue;
            }
            string rel = Path.GetRelativePath(projectDir, file).Replace('\\', '/');
            string fileName = Path.GetFileName(file);
            bool isAudio = ext is ".wav" or ".ogg";
            bool is3d = ext is ".glb" or ".gltf";
            string kind = isAudio
                ? "audio"
                : !is3d && rel.Contains("/characters/", StringComparison.OrdinalIgnoreCase)
                    ? "character"
                    : "bg";
            string badge = is3d
                ? "3D"
                : ext == ".gif"
                    ? "ANIM"
                    : kind switch
                    {
                        "bg" => "CG",
                        "character" => "SPRITE",
                        _ => fileName.StartsWith("bgm", StringComparison.OrdinalIgnoreCase)
                            ? "BGM"
                            : fileName.StartsWith("voice", StringComparison.OrdinalIgnoreCase)
                                ? "VOICE"
                                : "SFX",
                    };
            long len = new FileInfo(file).Length;
            string sizeLabel = len >= 1024 ? $"{len / 1024.0:F1} KB" : $"{len} B";

            ImageSource? thumb = null;
            if (!isAudio && !is3d)
            {
                try
                {
                    var bmp = new BitmapImage();
                    bmp.BeginInit();
                    bmp.UriSource = new Uri(file, UriKind.Absolute);
                    bmp.DecodePixelWidth = 160;
                    bmp.CacheOption = BitmapCacheOption.OnLoad;
                    bmp.EndInit();
                    bmp.Freeze();
                    thumb = bmp;
                }
                catch
                {
                    thumb = null;
                }
            }

            _allProjectAssets.Add(new AssetTileItem(
                rel,
                fileName,
                kind,
                badge,
                sizeLabel,
                thumb,
                thumb is null ? System.Windows.Visibility.Visible : System.Windows.Visibility.Collapsed,
                kind == "character" ? Stretch.Uniform : Stretch.UniformToFill));
        }

        // 按「背景 CG -> 角色立绘 -> 音频」稳定排序，方便查找
        _allProjectAssets.Sort((a, b) =>
        {
            int rankA = a.Kind switch { "bg" => 0, "character" => 1, _ => 2 };
            int rankB = b.Kind switch { "bg" => 0, "character" => 1, _ => 2 };
            int cmp = rankA.CompareTo(rankB);
            return cmp != 0 ? cmp : StringComparer.OrdinalIgnoreCase.Compare(a.FileName, b.FileName);
        });
        ApplyAssetCategoryFilter();
        NotifyAssetCategoryBindings();
    }

    private void PopulateFlowAndAssist(JsonElement root)
    {
        FlowGraphItems.Clear();
        FlowNodes.Clear();
        FlowEdges.Clear();
        if (root.TryGetProperty("flow_graph", out JsonElement fg))
        {
            Dictionary<string, (double X, double Y)> positions = [];
            int idx = 0;
            foreach (JsonElement node in fg.GetProperty("nodes").EnumerateArray())
            {
                string id = node.GetProperty("fragment_id").GetString() ?? $"node-{idx}";
                string name = node.GetProperty("name").GetString() ?? string.Empty;
                double rawX = node.GetProperty("x").GetDouble();
                double rawY = node.GetProperty("y").GetDouble();
                int count = node.GetProperty("block_count").GetInt32();
                double cx = 28.0 + rawX * 0.92;
                double cy = 28.0 + rawY * 0.92;
                positions[id] = (cx, cy);
                FlowNodes.Add(new FlowNodeCard(id, name, cx, cy, $"{count}", idx == 0));
                idx++;
            }

            const double nodeW = 164.0;
            const double nodeH = 58.0;
            if (fg.TryGetProperty("edges", out JsonElement edges))
            {
                foreach (JsonElement edge in edges.EnumerateArray())
                {
                    string from = edge.GetProperty("from_fragment").GetString() ?? string.Empty;
                    string to = edge.GetProperty("to_fragment").GetString() ?? string.Empty;
                    if (positions.TryGetValue(from, out (double X, double Y) p1)
                        && positions.TryGetValue(to, out (double X, double Y) p2))
                    {
                        string pathText;
                        if (Math.Abs(p1.X - p2.X) < 1.0)
                        {
                            // 同列纵向连接（例如子片段调用）：从上方节点底端平滑连入下方节点顶端
                            double sx = p1.X + nodeW * 0.5;
                            double sy = p1.Y + (p2.Y >= p1.Y ? nodeH : 0.0);
                            double ex = p2.X + nodeW * 0.5;
                            double ey = p2.Y + (p2.Y >= p1.Y ? 0.0 : nodeH);
                            double midY = (sy + ey) * 0.5;
                            pathText = string.Format(
                                CultureInfo.InvariantCulture,
                                "M {0:F1},{1:F1} C {0:F1},{2:F1} {3:F1},{2:F1} {3:F1},{4:F1}",
                                sx,
                                sy,
                                midY,
                                ex,
                                ey);
                        }
                        else
                        {
                            // 跨列横向连接：右端口平滑三次贝塞尔连入左端口
                            double x1 = p1.X + nodeW;
                            double y1 = p1.Y + nodeH * 0.5;
                            double x2 = p2.X;
                            double y2 = p2.Y + nodeH * 0.5;
                            double dx = Math.Max(48.0, Math.Abs(x2 - x1) * 0.48);
                            pathText = string.Format(
                                CultureInfo.InvariantCulture,
                                "M {0:F1},{1:F1} C {2:F1},{1:F1} {3:F1},{4:F1} {5:F1},{4:F1}",
                                x1,
                                y1,
                                x1 + dx,
                                x2 - dx,
                                y2,
                                x2);
                        }
                        FlowEdges.Add(new FlowEdgeCurve(Geometry.Parse(pathText)));
                    }
                }
            }

            foreach (JsonElement diag in fg.GetProperty("diagnostics").EnumerateArray())
            {
                string sev = diag.GetProperty("severity").GetString() ?? "info";
                string msg = diag.GetProperty("message").GetString() ?? string.Empty;
                FlowGraphItems.Add($"[{sev.ToUpperInvariant()}] {msg}");
            }
        }

        SpeakerSuggestions.Clear();
        if (root.TryGetProperty("inspector_assist", out JsonElement assist))
        {
            foreach (JsonElement s in assist.GetProperty("speaker_suggestions").EnumerateArray())
            {
                if (s.GetString() is { Length: > 0 } val)
                {
                    SpeakerSuggestions.Add(val);
                }
            }

            List<string> onstage = [];
            foreach (JsonElement c in assist.GetProperty("onstage_characters").EnumerateArray())
            {
                if (c.GetString() is { Length: > 0 } name)
                {
                    onstage.Add(name);
                }
            }
            _onStageSummary = onstage.Count > 0 ? string.Join(", ", onstage) : "-";
            Notify(nameof(OnStageCharactersText));
        }
    }

    private BlockListItem ParseBlockRow(JsonElement blk, int lineNumber)
    {
        string id = blk.GetProperty("id").GetString() ?? string.Empty;
        string kind = blk.GetProperty("type").GetString() ?? string.Empty;
        string titleKey = kind switch
        {
            "dialogue" => "block.dialogue.title",
            "floatingText" => "block.floating_text.title",
            "switchDialogueStyle" => "block.switch_dialogue_style.title",
            "comment" => "block.comment.title",
            "scene" => "block.scene.title",
            "destroyScene" => "block.destroy_scene.title",
            "characterStage" => "block.character_stage.title",
            "removeCharacter" => "block.remove_character.title",
            "animateSprite" => "block.animate_sprite.title",
            "portraitStyleRule" => "block.portrait_style_rule.title",
            "camera" => "block.camera.title",
            "resetCamera" => "block.reset_camera.title",
            "curtain" => "block.curtain.title",
            "particle" => "block.particle.title",
            "sound" => "block.sound.title",
            "stopSound" => "block.stop_sound.title",
            "video" => "block.video.title",
            "stopVideo" => "block.stop_video.title",
            "branch" => "block.branch.title",
            "if" => "block.if.title",
            "setVar" => "block.set_var.title",
            "wait" => "block.wait.title",
            "callFragment" => "block.call_fragment.title",
            "returnToEntry" => "block.return_to_entry.title",
            "performanceSegment" => "block.performance_segment.title",
            "showExtensionUi" => "block.show_extension_ui.title",
            "callExtensionFunction" => "block.call_extension_fn.title",
            _ => "block.narration.title",
        };

        string accentHex = kind switch
        {
            "dialogue" or "narration" or "floatingText" => "#F25C66",
            "scene" or "destroyScene" or "curtain" => "#4ECDC4",
            "characterStage" or "removeCharacter" or "animateSprite" or "portraitStyleRule" => "#A78BFA",
            "branch" or "if" or "setVar" or "callFragment" => "#F5B971",
            "sound" or "stopSound" or "video" or "stopVideo" => "#59C98D",
            "camera" or "resetCamera" or "particle" => "#56B6F7",
            _ => "#8C95A6",
        };

        string? rawText = TryString(blk, "text");
        string effLoc = EffectiveScriptLocale;
        if (rawText is not null
            && kind is ("dialogue" or "narration" or "floatingText")
            && effLoc != "zh-CN"
            && _scriptTranslations.TryGetValue(effLoc, out Dictionary<string, string>? locTable)
            && locTable.TryGetValue(id, out string? translated)
            && !string.IsNullOrEmpty(translated))
        {
            rawText = translated;
        }

        string primary = kind switch
        {
            "particle" => TryString(blk, "preset") ?? "snow",
            "switchDialogueStyle" => TryString(blk, "style") ?? "bottom_adv",
            "callFragment" => TryString(blk, "target_fragment_id") ?? _activeFragmentId,
            "setVar" => blk.TryGetProperty("value", out JsonElement valEl)
                ? (valEl.ValueKind == JsonValueKind.String ? valEl.GetString() ?? string.Empty : valEl.GetRawText())
                : "true",
            _ => rawText
                ?? TryString(blk, "background_uri")
                ?? TryString(blk, "portrait_uri")
                ?? TryString(blk, "audio_uri")
                ?? TryString(blk, "variable_key")
                ?? TryString(blk, "name")
                ?? id,
        };

        string secondary = kind switch
        {
            "setVar" => TryString(blk, "variable_key") ?? string.Empty,
            "sound" => TryString(blk, "channel") ?? "bgm",
            _ => TryString(blk, "speaker")
                ?? TryString(blk, "scene_id")
                ?? TryString(blk, "character_id")
                ?? string.Empty,
        };

        string avatarInitial = !string.IsNullOrWhiteSpace(secondary)
            ? secondary.Trim()[..1].ToUpperInvariant()
            : kind[..1].ToUpperInvariant();

        return new BlockListItem(
            lineNumber.ToString("D2"),
            id,
            kind,
            titleKey,
            this[titleKey],
            primary,
            secondary,
            accentHex,
            avatarInitial);
    }

    private static object ParseVariableLiteral(string raw)
    {
        string trimmed = raw.Trim();
        if (bool.TryParse(trimmed, out bool b))
        {
            return b;
        }
        if (long.TryParse(trimmed, out long i))
        {
            return i;
        }
        if (double.TryParse(trimmed, out double d))
        {
            return d;
        }
        return trimmed;
    }

    private static string? TryString(JsonElement elem, string prop) =>
        elem.TryGetProperty(prop, out JsonElement val) && val.ValueKind == JsonValueKind.String
            ? val.GetString()
            : null;

    private void Notify(string propertyName) =>
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(propertyName));
}

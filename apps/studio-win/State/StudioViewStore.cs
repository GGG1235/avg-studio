using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Text.Json;
using AvgStudio.Win.Interop;

namespace AvgStudio.Win.State;

/// <summary>
/// 列表中单条指令积木的轻量只读视图项，专供虚拟化列表与智能属性检查器绑定。
/// </summary>
public sealed record BlockListItem(
    string BlockId,
    string BlockKind,
    string TypeKey,
    string DisplayTitle,
    string PrimaryText,
    string SecondaryText);

/// <summary>
/// Windows 原生壳的薄视图状态仓库：所有编辑、预览、存读档及加密出包操作均通过 `EditorCommand` 单向驱动 Rust 内核。
/// </summary>
public sealed class StudioViewStore : INotifyPropertyChanged, IDisposable
{
    private nint _handle;
    private ulong _revision = 1;
    private int _undoCount;
    private int _redoCount;
    private string? _currentProjectFilePath;
    private BlockListItem? _selectedBlock;
    private string _editPrimaryText = string.Empty;
    private string _editSecondaryText = string.Empty;
    private string _statusBanner = string.Empty;

    public StudioViewStore()
    {
        _handle = AvgFfiNative.Create();
        ReloadFromCoreSnapshot();
    }

    public event PropertyChangedEventHandler? PropertyChanged;

    public ObservableCollection<BlockListItem> Blocks { get; } = [];

    public string this[string i18nKey] => AvgFfiNative.Translate(_handle, i18nKey);

    public string ActiveLocale => AvgFfiNative.CurrentLocale(_handle);

    public string WindowTitle => $"{this["app.title"]} — {this["app.subtitle"]}";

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

    public void SwitchLocale(string localeCode)
    {
        DispatchAndRefresh(new { cmd = "set_locale", locale = localeCode }, reloadList: true);
        Notify("Item[]");
        Notify(nameof(WindowTitle));
        Notify(nameof(ActiveLocale));
    }

    public void CreateNewBlankProject()
    {
        _currentProjectFilePath = null;
        _statusBanner = string.Empty;
        DispatchAndRefresh(
            new { cmd = "create_blank_project", project_id = "proj-new", project_name = "New Project" },
            reloadList: true);
    }

    public void OpenProjectFromDisk(string filePath)
    {
        _currentProjectFilePath = filePath;
        _statusBanner = string.Empty;
        DispatchAndRefresh(new { cmd = "open_project_file", path = filePath }, reloadList: true);
    }

    public void SaveProjectToDisk(string filePath)
    {
        _currentProjectFilePath = filePath;
        DispatchAndRefresh(new { cmd = "save_project_file", path = filePath }, reloadList: false);
    }

    public void ExportStandalonePackage(string outputDir)
    {
        DispatchAndRefresh(new { cmd = "export_standalone_package", output_dir = outputDir }, reloadList: false);
        _statusBanner = outputDir;
        Notify(nameof(StatusText));
    }

    public void InsertStandardBlock(string blockKind)
    {
        string id = $"blk-{blockKind}-{_revision + 1}";
        object blockPayload = blockKind switch
        {
            "dialogue" => new { type = "dialogue", id, speaker = "Makoto", text = "..." },
            "narration" => new { type = "narration", id, text = "..." },
            "scene" => new
            {
                type = "scene",
                id,
                scene_id = "classroom",
                background_uri = "backgrounds/classroom.webp",
                transition_ms = 500
            },
            "characterStage" => new
            {
                type = "characterStage",
                id,
                character_id = "makoto",
                portrait_uri = "characters/makoto.webp",
                x_percent = 50.0,
                y_percent = 55.0
            },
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
            "sound" => new
            {
                type = "sound",
                id,
                channel = "bgm",
                audio_uri = "bgm/theme.ogg",
                loop_playback = true
            },
            _ => new { type = "narration", id, text = "..." },
        };

        DispatchAndRefresh(
            new
            {
                cmd = "insert_block",
                chapter_id = "ch-01",
                fragment_id = "frag-main",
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
                chapter_id = "ch-01",
                fragment_id = "frag-main",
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
        object? replacement = _selectedBlock.BlockKind switch
        {
            "dialogue" => new
            {
                type = "dialogue",
                id,
                speaker = _editSecondaryText,
                text = _editPrimaryText
            },
            "narration" => new { type = "narration", id, text = _editPrimaryText },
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
                y_percent = 55.0
            },
            "sound" => new
            {
                type = "sound",
                id,
                channel = "bgm",
                audio_uri = _editPrimaryText,
                loop_playback = true
            },
            _ => null,
        };

        if (replacement is null)
        {
            return;
        }

        DispatchAndRefresh(
            new
            {
                cmd = "replace_block",
                chapter_id = "ch-01",
                fragment_id = "frag-main",
                block = replacement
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
        if (_handle != nint.Zero)
        {
            AvgFfiNative.DetachViewport(_handle);
            AvgFfiNative.Destroy(_handle);
            _handle = nint.Zero;
        }
    }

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
        JsonElement chapters = root.GetProperty("project").GetProperty("chapters");
        if (chapters.GetArrayLength() > 0)
        {
            JsonElement blocks = chapters[0].GetProperty("fragments")[0].GetProperty("blocks");
            foreach (JsonElement blk in blocks.EnumerateArray())
            {
                Blocks.Add(ParseBlockRow(blk));
            }
        }

        if (prevSelectedId is not null)
        {
            SelectedBlock = Blocks.FirstOrDefault(b => b.BlockId == prevSelectedId);
        }
        Notify(nameof(StatusText));
    }

    private BlockListItem ParseBlockRow(JsonElement blk)
    {
        string id = blk.GetProperty("id").GetString() ?? string.Empty;
        string kind = blk.GetProperty("type").GetString() ?? string.Empty;
        string titleKey = kind switch
        {
            "dialogue" => "block.dialogue.title",
            "narration" => "block.narration.title",
            "scene" => "block.scene.title",
            "characterStage" => "block.character_stage.title",
            "branch" => "block.branch.title",
            "if" => "block.if.title",
            "setVar" => "block.set_var.title",
            "sound" => "block.sound.title",
            _ => "block.narration.title",
        };

        string primary = TryString(blk, "text")
            ?? TryString(blk, "background_uri")
            ?? TryString(blk, "portrait_uri")
            ?? TryString(blk, "audio_uri")
            ?? TryString(blk, "variable_key")
            ?? id;

        string secondary = TryString(blk, "speaker")
            ?? TryString(blk, "scene_id")
            ?? TryString(blk, "character_id")
            ?? string.Empty;

        return new BlockListItem(id, kind, titleKey, this[titleKey], primary, secondary);
    }

    private static string? TryString(JsonElement elem, string prop) =>
        elem.TryGetProperty(prop, out JsonElement val) && val.ValueKind == JsonValueKind.String
            ? val.GetString()
            : null;

    private void Notify(string propertyName) =>
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(propertyName));
}

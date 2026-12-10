using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Text.Json;
using AvgStudio.Win.Interop;

namespace AvgStudio.Win.State;

/// <summary>
/// 列表中单条指令积木的轻量只读视图项，专供虚拟化列表绑定。
/// </summary>
public sealed record BlockListItem(string BlockId, string TypeKey, string DisplayTitle, string Summary);

/// <summary>
/// Windows 原生壳的薄视图状态仓库。
/// 不在托管层保存任何独立业务真相或撤销栈，所有动作均转发为 Rust `EditorCommand` 并消费增量响应。
/// </summary>
public sealed class StudioViewStore : INotifyPropertyChanged, IDisposable
{
    private nint _handle;
    private ulong _revision = 1;
    private int _undoCount;
    private int _redoCount;

    public StudioViewStore()
    {
        _handle = AvgFfiNative.Create();
        ReloadFromCoreSnapshot();
    }

    public event PropertyChangedEventHandler? PropertyChanged;

    /// <summary>
    /// 供 WPF `VirtualizingStackPanel` 消费的当前片段积木流列表。
    /// </summary>
    public ObservableCollection<BlockListItem> Blocks { get; } = [];

    /// <summary>
    /// 通过索引器 `Store[key]` 向 XAML 提供零硬编码的动态多语言绑定；切换语言时广播 `Item[]` 变更即可整窗热刷新。
    /// </summary>
    public string this[string i18nKey] => AvgFfiNative.Translate(_handle, i18nKey);

    public string ActiveLocale => AvgFfiNative.CurrentLocale(_handle);

    public string WindowTitle => $"{this["app.title"]} — {this["app.subtitle"]}";

    public string StatusText => $"{ActiveLocale} | v{_revision} | Undo: {_undoCount} | Redo: {_redoCount}";

    /// <summary>
    /// 运行时热切换界面语言（例如 `"zh-CN"` 与 `"en-US"`），无需重启窗口。
    /// </summary>
    public void SwitchLocale(string localeCode)
    {
        string payload = JsonSerializer.Serialize(new { cmd = "set_locale", locale = localeCode });
        ApplyDeltaEnvelope(AvgFfiNative.DispatchCommandJson(_handle, payload));
        RefreshLocalizedBindings();
    }

    public void Undo()
    {
        ApplyDeltaEnvelope(AvgFfiNative.DispatchCommandJson(_handle, """{"cmd":"undo"}"""));
        ReloadFromCoreSnapshot();
    }

    public void Redo()
    {
        ApplyDeltaEnvelope(AvgFfiNative.DispatchCommandJson(_handle, """{"cmd":"redo"}"""));
        ReloadFromCoreSnapshot();
    }

    public void InsertSampleDialogue()
    {
        string blockId = $"blk-dlg-{_revision + 1}";
        string payload = JsonSerializer.Serialize(new
        {
            cmd = "insert_block",
            chapter_id = "ch-01",
            fragment_id = "frag-main",
            index = Blocks.Count,
            block = new
            {
                type = "dialogue",
                id = blockId,
                speaker = "Makoto",
                text = "..."
            }
        });
        ApplyDeltaEnvelope(AvgFfiNative.DispatchCommandJson(_handle, payload));
        ReloadFromCoreSnapshot();
    }

    public void Dispose()
    {
        if (_handle != nint.Zero)
        {
            AvgFfiNative.Destroy(_handle);
            _handle = nint.Zero;
        }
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
                string summary = blk.TryGetProperty("text", out JsonElement txt)
                    ? txt.GetString() ?? string.Empty
                    : id;
                Blocks.Add(new BlockListItem(id, titleKey, this[titleKey], summary));
            }
        }

        Notify(nameof(StatusText));
    }

    private void RefreshLocalizedBindings()
    {
        // 触发索引器与标题重算，同时刷新列表中的本地化积木类型名称。
        Notify("Item[]");
        Notify(nameof(WindowTitle));
        Notify(nameof(ActiveLocale));
        ReloadFromCoreSnapshot();
    }

    private void Notify(string propertyName) =>
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(propertyName));
}

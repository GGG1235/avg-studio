//! 里程碑 M3 端到端集成测试：SQLite CAS 时光机快照对比恢复 + Excel CSV/Markdown 双向同步 + 离线语音对齐。

use avg_ai::VoiceTranscriptInput;
use avg_database::{DatabaseCellValue, DatabaseRow};
use avg_schema::{BlockId, ChapterId, FragmentId, StoryBlock};
use avg_studio_core::{
    EditorCommand, StudioCore, StudioDeltaKind,
    script_sync::{export_project_to_csv, export_project_to_markdown, import_csv_into_project},
    time_machine::TimeMachineStore,
};
use std::collections::BTreeMap;

#[test]
fn time_machine_cas_snapshot_diff_and_restore_roundtrip() {
    let mut core = StudioCore::new();
    let ch_id = ChapterId("ch-01".to_owned());
    let frag_id = FragmentId("frag-main".to_owned());

    let snap1 = core
        .dispatch(EditorCommand::CreateTimeMachineSnapshot {
            label: "initial".to_owned(),
        })
        .expect("创建首条时光机快照必须成功");
    let StudioDeltaKind::TimeMachineSnapshotCreated { meta: meta1 } = snap1.payload else {
        panic!("预期返回 TimeMachineSnapshotCreated");
    };

    // 新增一条对话与一条游戏数据库道具行。
    let _ = core
        .dispatch(EditorCommand::InsertBlock {
            chapter_id: ch_id.clone(),
            fragment_id: frag_id,
            index: 2,
            block: StoryBlock::Dialogue {
                id: BlockId("blk-m3-dlg".to_owned()),
                speaker: "Makoto".to_owned(),
                portrait_id: None,
                text: "时光机测试台词".to_owned(),
                voice_uri: None,
            },
        })
        .unwrap();

    let mut fields = BTreeMap::new();
    fields.insert(
        "title".to_owned(),
        DatabaseCellValue::Text("Silver Key".to_owned()),
    );
    let _ = core
        .dispatch(EditorCommand::UpsertDatabaseRow {
            collection_id: "items".to_owned(),
            row: DatabaseRow {
                id: "item-silver-key".to_owned(),
                fields,
            },
        })
        .unwrap();

    // 验证离线语音对齐指令命中新增台词。
    let align_delta = core
        .dispatch(EditorCommand::AutoAlignVoices {
            chapter_id: ch_id,
            transcripts: vec![VoiceTranscriptInput {
                voice_uri: "voice/v001.wav".to_owned(),
                recognized_text: "时光机测试台词".to_owned(),
            }],
        })
        .unwrap();
    let StudioDeltaKind::VoiceAlignmentComputed { proposals } = align_delta.payload else {
        panic!("预期返回 VoiceAlignmentComputed");
    };
    assert_eq!(
        proposals[0].matched_block_id,
        Some(BlockId("blk-m3-dlg".to_owned()))
    );

    // 验证 CSV 双向导出/回导与 Markdown 审校稿导出。
    let mut proj = core.snapshot().project;
    let csv = export_project_to_csv(&proj);
    assert!(csv.starts_with('\u{FEFF}'));
    let edited_csv = csv.replace("时光机测试台词", "编剧在Excel中润色后的台词");
    let affected = import_csv_into_project(&mut proj, &edited_csv);
    assert!(affected >= 2);
    let md = export_project_to_markdown(&proj);
    assert!(md.contains("编剧在Excel中润色后的台词"));

    // 独立验证 TimeMachineStore 差异对比统计。
    let tm = TimeMachineStore::open_in_memory().unwrap();
    let base_snap = core.snapshot();
    let s1 = tm
        .record_snapshot("s1", 1000, &base_snap.project, &base_snap.database)
        .unwrap();
    let s2 = tm
        .record_snapshot("s2", 2000, &proj, &base_snap.database)
        .unwrap();
    let diff = tm.diff_snapshots(s1.id, s2.id).unwrap();
    assert_eq!(diff.block_count_delta, 0);

    // 恢复至初始快照后，新增的对话块与数据库道具行必须全部回退。
    let _ = core
        .dispatch(EditorCommand::RestoreTimeMachineSnapshot {
            snapshot_id: meta1.id,
        })
        .unwrap();
    let restored = core.snapshot();
    assert_eq!(restored.project.chapters[0].fragments[0].blocks.len(), 2);
    assert!(
        restored
            .database
            .get_by_id("items", "item-silver-key")
            .is_none()
    );
}

//! 基于 `SQLite (WAL) + Zstd + BLAKE3` 的无感“时光机”内容寻址（CAS）版本快照与差异对比引擎。
//!
//! 设计要点：
//! 1. 面向非程序员创作者彻底取代容易冲突的 Git 工作流：每次保存快照仅把压缩后的唯一 `BLAKE3` 块写入 `cas_blobs`，
//!    重复内容零额外磁盘占用。
//! 2. 支持单表 SQLite 并发 WAL 读写与任意两个历史快照之间的可视化结构差异对比（章节增删、积木数量变动与变量变更）。

use avg_database::GameDatabase;
use avg_schema::Project;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;
use thiserror::Error;

const TIME_MACHINE_ZSTD_LEVEL: i32 = 3;

/// 时光机快照存储错误。
#[derive(Debug, Error)]
pub enum TimeMachineError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("snapshot codec error: {0}")]
    Codec(String),

    #[error("time-machine snapshot id {0} not found")]
    SnapshotNotFound(i64),
}

/// 快照列表展示用的轻量元数据行。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotMeta {
    pub id: i64,
    pub created_utc_ms: u64,
    pub label: String,
    pub blake3_hash: String,
    pub compressed_bytes: usize,
}

/// 两个历史快照之间的可视化结构差异摘要。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotDiff {
    pub from_id: i64,
    pub to_id: i64,
    pub added_chapters: Vec<String>,
    pub removed_chapters: Vec<String>,
    pub block_count_delta: i64,
    pub changed_variables: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct SnapshotPayload {
    project: Project,
    database: GameDatabase,
}

/// 本地 SQLite 内容寻址时光机仓库。
pub struct TimeMachineStore {
    conn: Connection,
}

impl TimeMachineStore {
    /// 打开内存态时光机（适用于尚未首次落盘的新建工程与自动化单元测试）。
    pub fn open_in_memory() -> Result<Self, TimeMachineError> {
        let conn = Connection::open_in_memory()?;
        init_schema(&conn)?;
        Ok(Self { conn })
    }

    /// 打开磁盘持久化时光机数据库并自动开启 `WAL` 高并发模式。
    pub fn open_file(db_path: &Path) -> Result<Self, TimeMachineError> {
        let conn = Connection::open(db_path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        init_schema(&conn)?;
        Ok(Self { conn })
    }

    /// 记录一份内容寻址去重快照并返回元数据。
    pub fn record_snapshot(
        &self,
        label: &str,
        created_utc_ms: u64,
        project: &Project,
        database: &GameDatabase,
    ) -> Result<SnapshotMeta, TimeMachineError> {
        let payload = SnapshotPayload {
            project: project.clone(),
            database: database.clone(),
        };
        let raw_json =
            serde_json::to_vec(&payload).map_err(|e| TimeMachineError::Codec(e.to_string()))?;
        let hash = blake3::hash(&raw_json).to_hex().to_string();
        let compressed = zstd::bulk::compress(&raw_json, TIME_MACHINE_ZSTD_LEVEL)
            .map_err(|e| TimeMachineError::Codec(e.to_string()))?;

        // 相同内容哈希直接复用已有 CAS 块，零重复写入。
        self.conn.execute(
            "INSERT OR IGNORE INTO cas_blobs (hash, raw_len, zstd_bytes) VALUES (?1, ?2, ?3)",
            params![&hash, raw_json.len() as i64, &compressed],
        )?;

        self.conn.execute(
            "INSERT INTO snapshots (created_utc_ms, label, root_hash) VALUES (?1, ?2, ?3)",
            params![created_utc_ms as i64, label, &hash],
        )?;
        let id = self.conn.last_insert_rowid();

        Ok(SnapshotMeta {
            id,
            created_utc_ms,
            label: label.to_owned(),
            blake3_hash: hash,
            compressed_bytes: compressed.len(),
        })
    }

    /// 按时间倒序列出历史快照元信息。
    pub fn list_snapshots(&self) -> Result<Vec<SnapshotMeta>, TimeMachineError> {
        let mut stmt = self.conn.prepare(
            "SELECT s.id, s.created_utc_ms, s.label, s.root_hash, length(b.zstd_bytes)
             FROM snapshots s
             JOIN cas_blobs b ON s.root_hash = b.hash
             ORDER BY s.id DESC",
        )?;

        let rows = stmt.query_map([], |row| {
            Ok(SnapshotMeta {
                id: row.get(0)?,
                created_utc_ms: row.get::<_, i64>(1)? as u64,
                label: row.get(2)?,
                blake3_hash: row.get(3)?,
                compressed_bytes: row.get::<_, i64>(4)? as usize,
            })
        })?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item?);
        }
        Ok(list)
    }

    /// 按快照编号解压并恢复完整工程与游戏数据库。
    pub fn restore_snapshot(
        &self,
        snapshot_id: i64,
    ) -> Result<(Project, GameDatabase), TimeMachineError> {
        let mut stmt = self.conn.prepare(
            "SELECT b.raw_len, b.zstd_bytes
             FROM snapshots s
             JOIN cas_blobs b ON s.root_hash = b.hash
             WHERE s.id = ?1",
        )?;

        let mut rows = stmt.query(params![snapshot_id])?;
        let Some(row) = rows.next()? else {
            return Err(TimeMachineError::SnapshotNotFound(snapshot_id));
        };

        let raw_len = row.get::<_, i64>(0)? as usize;
        let compressed: Vec<u8> = row.get(1)?;
        let plain = zstd::bulk::decompress(&compressed, raw_len)
            .map_err(|e| TimeMachineError::Codec(e.to_string()))?;
        let payload: SnapshotPayload =
            serde_json::from_slice(&plain).map_err(|e| TimeMachineError::Codec(e.to_string()))?;
        Ok((payload.project, payload.database))
    }

    /// 对比两个历史快照之间的章节、积木数量与变量差异。
    pub fn diff_snapshots(
        &self,
        from_id: i64,
        to_id: i64,
    ) -> Result<SnapshotDiff, TimeMachineError> {
        let (old_proj, _) = self.restore_snapshot(from_id)?;
        let (new_proj, _) = self.restore_snapshot(to_id)?;

        let old_ch: BTreeSet<&str> = old_proj.chapters.iter().map(|c| c.name.as_str()).collect();
        let new_ch: BTreeSet<&str> = new_proj.chapters.iter().map(|c| c.name.as_str()).collect();

        let added_chapters = new_ch
            .difference(&old_ch)
            .map(|s| (*s).to_owned())
            .collect();
        let removed_chapters = old_ch
            .difference(&new_ch)
            .map(|s| (*s).to_owned())
            .collect();

        let old_blocks = count_total_blocks(&old_proj) as i64;
        let new_blocks = count_total_blocks(&new_proj) as i64;

        let mut changed_vars = BTreeSet::new();
        for (k, v) in &old_proj.initial_variables {
            if new_proj.initial_variables.get(k) != Some(v) {
                changed_vars.insert(k.clone());
            }
        }
        for (k, v) in &new_proj.initial_variables {
            if old_proj.initial_variables.get(k) != Some(v) {
                changed_vars.insert(k.clone());
            }
        }

        Ok(SnapshotDiff {
            from_id,
            to_id,
            added_chapters,
            removed_chapters,
            block_count_delta: new_blocks - old_blocks,
            changed_variables: changed_vars.into_iter().collect(),
        })
    }
}

fn init_schema(conn: &Connection) -> Result<(), rusqlite::Error> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS cas_blobs (
            hash TEXT PRIMARY KEY,
            raw_len INTEGER NOT NULL,
            zstd_bytes BLOB NOT NULL
        );
        CREATE TABLE IF NOT EXISTS snapshots (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            created_utc_ms INTEGER NOT NULL,
            label TEXT NOT NULL,
            root_hash TEXT NOT NULL REFERENCES cas_blobs(hash)
        );",
    )
}

fn count_total_blocks(project: &Project) -> usize {
    project
        .chapters
        .iter()
        .flat_map(|c| &c.fragments)
        .map(|f| f.blocks.len())
        .sum()
}

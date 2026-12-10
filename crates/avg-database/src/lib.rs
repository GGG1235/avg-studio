//! 内置可视化游戏数据库（10 种创作者友好列类型）与养成/日程随机事件池调度器。
//!
//! 设计要点：
//! 1. 为道具图鉴、人物档案、推理证物与地点列表提供类 Notion 的强类型集合表；区分只读静态表与随档保存的可变表。
//! 2. `schedule` 模块支持按时间段、地点、变量前置条件与优先级权重确定性抽取日程事件，确保 Rollback 与存读档结果一致。

pub mod schedule;

use avg_schema::CompareOp;
pub use schedule::{ScheduleCondition, ScheduleEventRule, select_scheduled_event};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// 面向创作者的 10 种可视化数据表列类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DatabaseColumnType {
    Text,
    LongText,
    Number,
    Boolean,
    Select,
    Image,
    Asset,
    Color,
    Character,
    Fragment,
}

/// 单列结构定义。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatabaseColumnDef {
    pub key: String,
    pub label_i18n_key: String,
    pub column_type: DatabaseColumnType,
    #[serde(default)]
    pub select_options: Vec<String>,
}

/// 单元格强类型值。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DatabaseCellValue {
    Bool(bool),
    Number(f64),
    Text(String),
}

/// 数据表中的单条记录文档。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatabaseRow {
    pub id: String,
    pub fields: BTreeMap<String, DatabaseCellValue>,
}

/// 单个逻辑数据表集合（如 `items`、`clues`、`profiles`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatabaseCollection {
    pub id: String,
    pub name: String,
    /// `true` 表示数据随玩家存档变动（如背包道具、已获证物）；`false` 表示只读静态配置表。
    pub save_bound: bool,
    pub columns: Vec<DatabaseColumnDef>,
    pub rows: Vec<DatabaseRow>,
}

/// 查询过滤条件。
#[derive(Debug, Clone, PartialEq)]
pub struct RowFilter {
    pub field_key: String,
    pub op: CompareOp,
    pub expected: DatabaseCellValue,
}

/// 数据库操作边界错误。
#[derive(Debug, Error, PartialEq, Eq)]
pub enum DatabaseError {
    #[error("collection not found: '{0}'")]
    CollectionNotFound(String),

    #[error("duplicate row id '{row_id}' in collection '{collection_id}'")]
    DuplicateRowId {
        collection_id: String,
        row_id: String,
    },

    #[error("row '{row_id}' not found in collection '{collection_id}'")]
    RowNotFound {
        collection_id: String,
        row_id: String,
    },
}

/// 工程级游戏数据库容器。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GameDatabase {
    pub collections: BTreeMap<String, DatabaseCollection>,
}

impl GameDatabase {
    /// 创建一个包含默认“道具图鉴”示例表的空数据库。
    pub fn with_starter_catalog() -> Self {
        let mut db = Self::default();
        db.collections.insert(
            "items".to_owned(),
            DatabaseCollection {
                id: "items".to_owned(),
                name: "Items".to_owned(),
                save_bound: true,
                columns: vec![
                    DatabaseColumnDef {
                        key: "title".to_owned(),
                        label_i18n_key: "db.col.title".to_owned(),
                        column_type: DatabaseColumnType::Text,
                        select_options: Vec::new(),
                    },
                    DatabaseColumnDef {
                        key: "count".to_owned(),
                        label_i18n_key: "db.col.count".to_owned(),
                        column_type: DatabaseColumnType::Number,
                        select_options: Vec::new(),
                    },
                    DatabaseColumnDef {
                        key: "icon".to_owned(),
                        label_i18n_key: "db.col.icon".to_owned(),
                        column_type: DatabaseColumnType::Image,
                        select_options: Vec::new(),
                    },
                ],
                rows: Vec::new(),
            },
        );
        db
    }

    /// 按主键查询单行记录。
    pub fn get_by_id(&self, collection_id: &str, row_id: &str) -> Option<&DatabaseRow> {
        self.collections
            .get(collection_id)?
            .rows
            .iter()
            .find(|r| r.id == row_id)
    }

    /// 按字段过滤条件查询匹配的全部记录。
    pub fn find(&self, collection_id: &str, filter: &RowFilter) -> Vec<&DatabaseRow> {
        let Some(col) = self.collections.get(collection_id) else {
            return Vec::new();
        };
        col.rows
            .iter()
            .filter(|row| {
                let actual = row.fields.get(&filter.field_key);
                matches_cell(actual, filter.op, &filter.expected)
            })
            .collect()
    }

    /// 插入或覆盖一条记录（用于 Studio 表格编辑与运行时 `insert/upsert`）。
    pub fn upsert_row(
        &mut self,
        collection_id: &str,
        row: DatabaseRow,
    ) -> Result<(), DatabaseError> {
        let col = self
            .collections
            .get_mut(collection_id)
            .ok_or_else(|| DatabaseError::CollectionNotFound(collection_id.to_owned()))?;
        if let Some(existing) = col.rows.iter_mut().find(|r| r.id == row.id) {
            *existing = row;
        } else {
            col.rows.push(row);
        }
        Ok(())
    }

    /// 删除指定记录。
    pub fn delete_row(
        &mut self,
        collection_id: &str,
        row_id: &str,
    ) -> Result<DatabaseRow, DatabaseError> {
        let col = self
            .collections
            .get_mut(collection_id)
            .ok_or_else(|| DatabaseError::CollectionNotFound(collection_id.to_owned()))?;
        let pos = col
            .rows
            .iter()
            .position(|r| r.id == row_id)
            .ok_or_else(|| DatabaseError::RowNotFound {
                collection_id: collection_id.to_owned(),
                row_id: row_id.to_owned(),
            })?;
        Ok(col.rows.remove(pos))
    }
}

fn matches_cell(
    actual: Option<&DatabaseCellValue>,
    op: CompareOp,
    expected: &DatabaseCellValue,
) -> bool {
    match (actual, expected) {
        (Some(DatabaseCellValue::Number(a)), DatabaseCellValue::Number(b)) => match op {
            CompareOp::Eq => (a - b).abs() < f64::EPSILON,
            CompareOp::Ne => (a - b).abs() >= f64::EPSILON,
            CompareOp::Gt => a > b,
            CompareOp::Gte => a >= b,
            CompareOp::Lt => a < b,
            CompareOp::Lte => a <= b,
        },
        (Some(a), b) => match op {
            CompareOp::Eq => a == b,
            CompareOp::Ne => a != b,
            CompareOp::Gt | CompareOp::Gte | CompareOp::Lt | CompareOp::Lte => false,
        },
        (None, _) => matches!(op, CompareOp::Ne),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use avg_schema::{FragmentId, VariableValue};
    use std::collections::BTreeSet;

    #[test]
    fn database_upsert_query_and_schedule_pool_selection_work() {
        let mut db = GameDatabase::with_starter_catalog();
        let mut fields = BTreeMap::new();
        fields.insert(
            "title".to_owned(),
            DatabaseCellValue::Text("Key".to_owned()),
        );
        fields.insert("count".to_owned(), DatabaseCellValue::Number(3.0));
        db.upsert_row(
            "items",
            DatabaseRow {
                id: "item-key".to_owned(),
                fields,
            },
        )
        .unwrap();

        let matched = db.find(
            "items",
            &RowFilter {
                field_key: "count".to_owned(),
                op: CompareOp::Gte,
                expected: DatabaseCellValue::Number(2.0),
            },
        );
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].id, "item-key");

        let rules = vec![
            ScheduleEventRule {
                event_id: "ev-rooftop-low".to_owned(),
                fragment_id: FragmentId("frag-rooftop-1".to_owned()),
                time_slot: "weekend.evening".to_owned(),
                location_id: "rooftop".to_owned(),
                priority_weight: 10,
                repeatable: false,
                conditions: vec![ScheduleCondition {
                    variable_key: "affection".to_owned(),
                    op: CompareOp::Gte,
                    expected: VariableValue::Int(5),
                }],
            },
            ScheduleEventRule {
                event_id: "ev-rooftop-high".to_owned(),
                fragment_id: FragmentId("frag-rooftop-2".to_owned()),
                time_slot: "weekend.evening".to_owned(),
                location_id: "rooftop".to_owned(),
                priority_weight: 90,
                repeatable: true,
                conditions: vec![ScheduleCondition {
                    variable_key: "affection".to_owned(),
                    op: CompareOp::Gte,
                    expected: VariableValue::Int(20),
                }],
            },
        ];

        let mut vars = BTreeMap::new();
        vars.insert("affection".to_owned(), VariableValue::Int(25));
        let completed = BTreeSet::new();

        // 确定性种子 50 落在权重 [10..100) 区间内，必定命中高权重事件。
        let picked =
            select_scheduled_event(&rules, "weekend.evening", "rooftop", &vars, &completed, 50);
        assert_eq!(picked, Some(FragmentId("frag-rooftop-2".to_owned())));
    }
}

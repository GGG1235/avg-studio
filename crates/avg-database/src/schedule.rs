//! 养成与校园日程随机事件池（Schedule Event Pool）确定性匹配器。

use avg_schema::{CompareOp, FragmentId, VariableValue};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// 单条日程事件前置变量条件。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleCondition {
    pub variable_key: String,
    pub op: CompareOp,
    pub expected: VariableValue,
}

/// 挂载在剧本片段上的日程调度规则。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleEventRule {
    pub event_id: String,
    pub fragment_id: FragmentId,
    pub time_slot: String,
    pub location_id: String,
    pub priority_weight: u32,
    pub repeatable: bool,
    pub conditions: Vec<ScheduleCondition>,
}

/// 在满足时间段、地点、变量条件与可重复性约束的候选中，按权重与确定性种子抽取目标片段。
pub fn select_scheduled_event(
    rules: &[ScheduleEventRule],
    time_slot: &str,
    location_id: &str,
    variables: &BTreeMap<String, VariableValue>,
    completed_event_ids: &BTreeSet<String>,
    deterministic_seed: u64,
) -> Option<FragmentId> {
    let eligible: Vec<&ScheduleEventRule> = rules
        .iter()
        .filter(|rule| {
            rule.time_slot == time_slot
                && rule.location_id == location_id
                && (rule.repeatable || !completed_event_ids.contains(&rule.event_id))
                && rule.conditions.iter().all(|cond| {
                    eval_var(variables.get(&cond.variable_key), cond.op, &cond.expected)
                })
        })
        .collect();

    let total_weight: u64 = eligible
        .iter()
        .map(|r| u64::from(r.priority_weight.max(1)))
        .sum();
    if total_weight == 0 {
        return None;
    }

    let mut ticket = deterministic_seed % total_weight;
    for rule in eligible {
        let w = u64::from(rule.priority_weight.max(1));
        if ticket < w {
            return Some(rule.fragment_id.clone());
        }
        ticket -= w;
    }
    None
}

fn eval_var(actual: Option<&VariableValue>, op: CompareOp, expected: &VariableValue) -> bool {
    match (actual, expected) {
        (Some(VariableValue::Int(a)), VariableValue::Int(b)) => match op {
            CompareOp::Eq => a == b,
            CompareOp::Ne => a != b,
            CompareOp::Gt => a > b,
            CompareOp::Gte => a >= b,
            CompareOp::Lt => a < b,
            CompareOp::Lte => a <= b,
        },
        (Some(VariableValue::Float(a)), VariableValue::Float(b)) => match op {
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

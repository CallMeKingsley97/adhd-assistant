use crate::error::{state_conflict, AppError, ErrorCode};
use crate::ids::{StepId, TaskId};
use crate::{Date, Timestamp};
use serde::{Deserialize, Serialize};

/// 任务六态。与技术方案 3.4 DDL 的 tasks.status 一一对应。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    /// 已捕获、尚未解析确认
    Captured,
    /// 已确认步骤，可开始
    Ready,
    /// 已排入某日计划
    Scheduled,
    /// 有进行中的会话
    Active,
    /// 已完成
    Done,
    /// 已归档（用户主动收起）
    Archived,
}

impl TaskStatus {
    pub const ALL: [TaskStatus; 6] = [
        TaskStatus::Captured,
        TaskStatus::Ready,
        TaskStatus::Scheduled,
        TaskStatus::Active,
        TaskStatus::Done,
        TaskStatus::Archived,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Captured => "captured",
            TaskStatus::Ready => "ready",
            TaskStatus::Scheduled => "scheduled",
            TaskStatus::Active => "active",
            TaskStatus::Done => "done",
            TaskStatus::Archived => "archived",
        }
    }

    /// 合法迁移判定。**只在这里**实现，上层不得散落 if-else。
    pub fn can_transition_to(self, next: TaskStatus) -> bool {
        use TaskStatus::*;
        if self == next {
            return true;
        }
        matches!(
            (self, next),
            (Captured, Ready)
                | (Captured, Archived)
                | (Ready, Scheduled)
                | (Ready, Active)
                | (Ready, Archived)
                | (Ready, Done)
                | (Scheduled, Ready)
                | (Scheduled, Active)
                | (Scheduled, Archived)
                | (Active, Ready)
                | (Active, Done)
                | (Active, Archived)
                | (Done, Ready)
                | (Done, Archived)
                | (Archived, Ready)
        )
    }

    /// 带校验的迁移。非法迁移返回 E003。
    pub fn transition_to(self, next: TaskStatus) -> Result<TaskStatus, AppError> {
        if self.can_transition_to(next) {
            Ok(next)
        } else {
            Err(state_conflict(format!(
                "任务状态不能从 {} 迁移到 {}",
                self.as_str(),
                next.as_str()
            )))
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, TaskStatus::Done | TaskStatus::Archived)
    }
}

/// 拆解粒度三档。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Granularity {
    /// 1–3 步，急救
    L1,
    /// 4–6 步，常规
    L2,
    /// 8–12 步，项目
    L3,
}

impl Granularity {
    pub fn max_steps(self) -> usize {
        match self {
            Granularity::L1 => 3,
            Granularity::L2 => 6,
            Granularity::L3 => 12,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Granularity::L1 => "L1",
            Granularity::L2 => "L2",
            Granularity::L3 => "L3",
        }
    }
}

/// 智能来源。前端据此渲染 AiBadge / 简化模式徽标。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InferenceMode {
    /// 云端 AI 生成
    Ai,
    /// 本地规则生成
    Rule,
    /// 命中缓存
    Cached,
}

/// 捕获来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureSource {
    Hotkey,
    Voice,
    Manual,
    Import,
}

/// 步骤类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    /// 可观察的物理动作（打开、写下、复制）
    Physical,
    /// 思考类（受限使用，不可成为唯一步骤）
    Think,
    /// 沟通类（发送、回复、问询）
    Communicate,
    /// 切换类（关掉某物、切换到某应用）
    Switch,
}

/// 单个可执行步骤。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub id: StepId,
    pub task_id: TaskId,
    /// 序号，0..=63
    pub seq: u16,
    /// 动作描述，2..=120 字
    pub action: String,
    /// 完成判据，最长 160 字
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done_when: Option<String>,
    /// 预估分钟，限定档位
    pub est_min: u16,
    pub kind: StepKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<Timestamp>,
}

impl Step {
    /// 允许的时长档位。
    pub const EST_MIN_TIERS: [u16; 8] = [1, 2, 5, 10, 15, 25, 45, 60];

    /// 归一化到最接近的合法档位。
    pub fn normalize_est_min(raw: u16) -> u16 {
        Self::EST_MIN_TIERS
            .into_iter()
            .min_by_key(|tier| (*tier as i32 - raw as i32).abs())
            .unwrap_or(10)
    }

    pub fn is_completed(&self) -> bool {
        self.completed_at.is_some()
    }
}

/// 任务。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: TaskId,
    /// 1..=200 字
    pub title: String,
    pub status: TaskStatus,
    pub source: CaptureSource,
    pub locale: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub granularity: Option<Granularity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub est_min: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inference: Option<InferenceMode>,
    /// 明文标题可存；原文（raw_input）由 store 层加密，不进 domain
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<Timestamp>,
}

/// 标题长度约束（供各层校验复用）。
pub const TITLE_MAX: usize = 200;
pub const ACTION_MAX: usize = 120;
pub const DONE_WHEN_MAX: usize = 160;

pub fn validate_title(title: &str) -> Result<(), AppError> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return Err(AppError::new(ErrorCode::E001).with_detail("标题不能为空"));
    }
    if trimmed.chars().count() > TITLE_MAX {
        return Err(AppError::new(ErrorCode::E001)
            .with_detail(format!("标题不能超过 {TITLE_MAX} 字")));
    }
    Ok(())
}

/// 任务过滤条件。limit 上限 200（分页规范）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskFilter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<TaskStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<Date>,
    #[serde(default)]
    pub limit: Option<u32>,
    /// 游标：上一页最后一个任务的 created_at + id
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

impl TaskFilter {
    pub const MAX_LIMIT: u32 = 200;

    pub fn effective_limit(&self) -> u32 {
        self.limit.unwrap_or(50).clamp(1, Self::MAX_LIMIT)
    }
}

/// 部分更新。None 表示不改。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub est_min: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<TaskStatus>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 穷举所有 (from, to) 组合，验证合法集合与非法集合互补且无遗漏。
    #[test]
    fn legal_transitions_are_exhaustive_and_reversible_checked() {
        use TaskStatus::*;
        let legal: Vec<(TaskStatus, TaskStatus)> = vec![
            (Captured, Ready),
            (Captured, Archived),
            (Ready, Scheduled),
            (Ready, Active),
            (Ready, Archived),
            (Ready, Done),
            (Scheduled, Ready),
            (Scheduled, Active),
            (Scheduled, Archived),
            (Active, Ready),
            (Active, Done),
            (Active, Archived),
            (Done, Ready),
            (Done, Archived),
            (Archived, Ready),
        ];
        for from in TaskStatus::ALL {
            for to in TaskStatus::ALL {
                let expect = from == to || legal.contains(&(from, to));
                assert_eq!(
                    from.can_transition_to(to),
                    expect,
                    "{} -> {} 的迁移判定与规格不符",
                    from.as_str(),
                    to.as_str()
                );
            }
        }
    }

    #[test]
    fn illegal_transition_returns_e003() {
        let err = TaskStatus::Captured
            .transition_to(TaskStatus::Done)
            .expect_err("Captured 不能直接到 Done");
        assert_eq!(err.code, ErrorCode::E003);
    }

    #[test]
    fn legal_transition_returns_next() {
        assert_eq!(
            TaskStatus::Ready.transition_to(TaskStatus::Active).unwrap(),
            TaskStatus::Active
        );
    }

    #[test]
    fn est_min_normalizes_to_tier() {
        assert_eq!(Step::normalize_est_min(0), 1);
        assert_eq!(Step::normalize_est_min(3), 2);
        assert_eq!(Step::normalize_est_min(4), 5);
        assert_eq!(Step::normalize_est_min(12), 10);
        assert_eq!(Step::normalize_est_min(100), 60);
        for tier in Step::EST_MIN_TIERS {
            assert_eq!(Step::normalize_est_min(tier), tier);
        }
    }

    #[test]
    fn task_serde_uses_camel_case() {
        let task = Task {
            id: TaskId::new(),
            title: "写周报".into(),
            status: TaskStatus::Ready,
            source: CaptureSource::Hotkey,
            locale: "zh-CN".into(),
            granularity: Some(Granularity::L1),
            est_min: Some(10),
            inference: Some(InferenceMode::Rule),
            created_at: crate::now(),
            updated_at: crate::now(),
            archived_at: None,
        };
        let json = serde_json::to_value(&task).unwrap();
        assert!(json.get("createdAt").is_some(), "serde 应输出 camelCase");
        assert!(json.get("created_at").is_none());
        assert_eq!(json["status"], "ready");
        assert_eq!(json["granularity"], "L1");
    }

    #[test]
    fn title_validation_bounds() {
        assert!(validate_title("写周报").is_ok());
        assert!(validate_title("   ").is_err());
        assert!(validate_title(&"好".repeat(TITLE_MAX)).is_ok());
        assert!(validate_title(&"好".repeat(TITLE_MAX + 1)).is_err());
    }

    #[test]
    fn filter_limit_is_clamped() {
        let f = TaskFilter {
            limit: Some(9999),
            ..Default::default()
        };
        assert_eq!(f.effective_limit(), 200);
        assert_eq!(TaskFilter::default().effective_limit(), 50);
    }
}

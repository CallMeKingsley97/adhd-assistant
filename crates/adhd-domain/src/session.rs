use crate::error::{state_conflict, AppError};
use crate::ids::{SessionId, StepId, TaskId};
use crate::Timestamp;
use serde::{Deserialize, Serialize};

/// 会话五态。与技术方案 3.4 DDL 的 sessions.state 一一对应。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    /// 3 秒启动缓冲期，可取消
    Starting,
    Running,
    Paused,
    /// 计划时长已到但用户未结束
    Overtime,
    Finished,
}

impl SessionState {
    pub const ALL: [SessionState; 5] = [
        SessionState::Starting,
        SessionState::Running,
        SessionState::Paused,
        SessionState::Overtime,
        SessionState::Finished,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SessionState::Starting => "starting",
            SessionState::Running => "running",
            SessionState::Paused => "paused",
            SessionState::Overtime => "overtime",
            SessionState::Finished => "finished",
        }
    }

    pub fn can_transition_to(self, next: SessionState) -> bool {
        use SessionState::*;
        if self == next {
            return true;
        }
        matches!(
            (self, next),
            (Starting, Running)
                | (Starting, Finished)
                | (Running, Paused)
                | (Running, Overtime)
                | (Running, Finished)
                | (Paused, Running)
                | (Paused, Finished)
                | (Overtime, Running)
                | (Overtime, Paused)
                | (Overtime, Finished)
        )
    }

    pub fn transition_to(self, next: SessionState) -> Result<SessionState, AppError> {
        if self.can_transition_to(next) {
            Ok(next)
        } else {
            Err(state_conflict(format!(
                "会话状态不能从 {} 迁移到 {}",
                self.as_str(),
                next.as_str()
            )))
        }
    }

    pub fn is_terminal(self) -> bool {
        self == SessionState::Finished
    }
}

/// 会话驱动事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionEvent {
    Start,
    Pause,
    Resume,
    /// 计划时长耗尽
    TimeUp,
    Finish,
}

/// 结束原因。**没有 Failed 语义**——这是产品结构的硬约束。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    /// 做完了
    Completed,
    /// 用户主动停下
    UserStop,
    /// 切换到别的事
    Switch,
    /// 时间到了
    TimeUp,
}

impl EndReason {
    pub const ALL: [EndReason; 4] = [
        EndReason::Completed,
        EndReason::UserStop,
        EndReason::Switch,
        EndReason::TimeUp,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            EndReason::Completed => "completed",
            EndReason::UserStop => "user_stop",
            EndReason::Switch => "switch",
            EndReason::TimeUp => "time_up",
        }
    }

    /// 所有结束原因都计入证据账本的正向事件。
    pub fn counts_as_evidence(self) -> bool {
        true
    }
}

/// 一次聚焦会话。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: SessionId,
    pub task_id: TaskId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_id: Option<StepId>,
    /// 60..=21600 秒
    pub planned_sec: u32,
    pub started_at: Timestamp,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<Timestamp>,
    pub actual_sec: u32,
    pub state: SessionState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_reason: Option<EndReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continue_of: Option<SessionId>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Session {
    pub const MIN_PLANNED_SEC: u32 = 60;
    pub const MAX_PLANNED_SEC: u32 = 21_600;

    /// 用事件驱动状态机。非法事件返回 E003。
    pub fn apply(&mut self, event: SessionEvent) -> Result<SessionState, AppError> {
        use SessionEvent::*;
        use SessionState::*;

        let next = match (self.state, event) {
            (Starting, Start) => Running,
            (Starting, Finish) => Finished,
            (Running, Pause) => Paused,
            (Running, Resume) => Running,
            (Running, TimeUp) => Overtime,
            (Running, Finish) => Finished,
            (Paused, Start | Resume) => Running,
            (Paused, Finish) => Finished,
            (Overtime, Pause) => Paused,
            (Overtime, Resume) => Running,
            (Overtime, Finish) => Finished,
            // 同态事件视为幂等成功；已结束的会话只接受重复 Finish
            (Running, Start) => Running,
            (Finished, Finish) => Finished,
            _ => {
                return Err(state_conflict(format!(
                    "会话状态 {} 不接受事件 {:?}",
                    self.state.as_str(),
                    event
                )));
            }
        };
        self.state = next;
        self.updated_at = crate::now();
        if next == Finished {
            self.ended_at.get_or_insert_with(crate::now);
        }
        Ok(next)
    }

    pub fn remaining_sec(&self, elapsed_sec: u32) -> u32 {
        self.planned_sec.saturating_sub(elapsed_sec)
    }

    pub fn overtime_sec(&self, elapsed_sec: u32) -> u32 {
        elapsed_sec.saturating_sub(self.planned_sec)
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self.state,
            SessionState::Starting | SessionState::Running | SessionState::Paused
        )
    }
}

/// 1Hz 派发给前端的 tick 载荷。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTick {
    pub remaining_sec: u32,
    pub overtime_sec: u32,
    pub state: SessionState,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_session() -> Session {
        let t = crate::now();
        Session {
            id: SessionId::new(),
            task_id: TaskId::new(),
            step_id: None,
            planned_sec: 600,
            started_at: t,
            ended_at: None,
            actual_sec: 0,
            state: SessionState::Starting,
            ended_reason: None,
            continue_of: None,
            created_at: t,
            updated_at: t,
        }
    }

    #[test]
    fn full_lifecycle_is_legal() {
        let mut s = new_session();
        assert_eq!(s.apply(SessionEvent::Start).unwrap(), SessionState::Running);
        assert_eq!(s.apply(SessionEvent::Pause).unwrap(), SessionState::Paused);
        assert_eq!(s.apply(SessionEvent::Resume).unwrap(), SessionState::Running);
        assert_eq!(
            s.apply(SessionEvent::TimeUp).unwrap(),
            SessionState::Overtime
        );
        assert_eq!(
            s.apply(SessionEvent::Finish).unwrap(),
            SessionState::Finished
        );
        assert!(s.ended_at.is_some(), "结束时必须写入 ended_at");
    }

    #[test]
    fn can_finish_from_every_non_terminal_state() {
        for state in [
            SessionState::Starting,
            SessionState::Running,
            SessionState::Paused,
            SessionState::Overtime,
        ] {
            assert!(
                state.can_transition_to(SessionState::Finished),
                "{:?} 应允许结束（不需要强制完成）",
                state
            );
        }
    }

    #[test]
    fn finished_is_terminal() {
        for next in SessionState::ALL {
            assert!(!SessionState::Finished.can_transition_to(next) || next == SessionState::Finished);
        }
    }

    #[test]
    fn illegal_event_returns_e003() {
        let mut s = new_session();
        s.state = SessionState::Finished;
        let err = s.apply(SessionEvent::Start).expect_err("已结束不能重开");
        assert_eq!(err.code, crate::error::ErrorCode::E003);
    }

    #[test]
    fn no_failed_end_reason_exists() {
        for reason in EndReason::ALL {
            assert!(reason.counts_as_evidence(), "所有结束原因都计入账本");
            assert_ne!(reason.as_str(), "failed");
        }
    }

    #[test]
    fn remaining_and_overtime_clamp() {
        let s = new_session();
        assert_eq!(s.remaining_sec(100), 500);
        assert_eq!(s.overtime_sec(100), 0);
        assert_eq!(s.remaining_sec(700), 0);
        assert_eq!(s.overtime_sec(700), 100);
    }
}

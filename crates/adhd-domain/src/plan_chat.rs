//! 规划对话的请求/响应契约（技术方案 §3.3.1）。
//!
//! 客户端提交的 `candidates` 只用于 UI 对齐；服务端会用自己算出的候选集
//! 重新填充并据此放行草稿（见 `routes::plan_chat`）。因此这里的校验只保证
//! 形状与长度合法，不承担信任判断。

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::error::{AppError, ErrorCode};
use crate::ids::TaskId;
use crate::plan::{EnergyLevel, PlanItemInput};

/// 一次请求最多携带的消息条数（服务端截断后再校验首条为 user）。
pub const MAX_CHAT_MESSAGES: usize = 12;
/// 单条消息最大字符数。
pub const MAX_MESSAGE_CHARS: usize = 1000;
/// 模型回复最大字符数。
pub const MAX_REPLY_CHARS: usize = 1200;
/// 草稿最多条目数。
pub const MAX_DRAFT_ITEMS: usize = 30;
/// 草稿备注最大字符数。
pub const MAX_DRAFT_NOTE_CHARS: usize = 200;

/// 对话角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatRole {
    User,
    Assistant,
}

/// 一条对话消息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTurn {
    pub role: ChatRole,
    pub text: String,
}

/// 候选任务（发送给模型时只含标题与预计时长）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanChatCandidate {
    pub task_id: TaskId,
    pub title: String,
    pub est_min: Option<u16>,
}

/// 今日上下文。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanChatContext {
    pub energy: EnergyLevel,
    /// 服务端会按 energy 重算，并忽略客户端值。
    pub capacity_min: u16,
    /// 服务端重建：今日既有项、经 DB 校验的已选项、统一排序的新候选。
    pub candidates: Vec<PlanChatCandidate>,
    /// 请求为本次选择；服务端上下文为今日既有项与本次选择的并集（至多 30 项）。
    pub selected: Vec<PlanItemInput>,
}

/// 规划对话请求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanChatRequest {
    /// 前端持有的全量会话；首条与末条必须是 user。
    pub messages: Vec<ChatTurn>,
    pub context: PlanChatContext,
}

impl PlanChatRequest {
    /// 校验请求形状。错误统一 `E001`，detail 只描述位置与长度。
    pub fn validate(&self) -> Result<(), AppError> {
        if self.messages.is_empty() {
            return Err(invalid("messages 不能为空"));
        }
        let first = &self.messages[0];
        if first.role != ChatRole::User {
            return Err(invalid("首条消息必须是 user"));
        }
        let last = self.messages.last().expect("已确认非空");
        if last.role != ChatRole::User {
            return Err(invalid("末条消息必须是 user"));
        }
        for (index, turn) in self.messages.iter().enumerate() {
            let len = turn.text.trim().chars().count();
            if len == 0 || len > MAX_MESSAGE_CHARS {
                return Err(invalid("消息长度必须为 1..=1000 字符").with_detail(format!(
                    "messages[{index}] 长度必须为 1..={MAX_MESSAGE_CHARS} 字符"
                )));
            }
        }
        if self.context.selected.len() > MAX_DRAFT_ITEMS {
            return Err(invalid("已选项最多 30 项"));
        }
        let mut selected_ids = HashSet::with_capacity(self.context.selected.len());
        for (index, item) in self.context.selected.iter().enumerate() {
            if !selected_ids.insert(item.task_id) {
                return Err(invalid("已选项任务不能重复")
                    .with_detail(format!("selected[{index}].task_id 重复")));
            }
            // 既有计划可以保存非模型档位（例如 17 分钟），不能在请求边界改档。
            if item.planned_min == 0 || item.planned_min > 480 {
                return Err(invalid("已选项时长非法")
                    .with_detail(format!("selected[{index}].planned_min 必须为 1..=480")));
            }
        }
        Ok(())
    }

    /// 截断后的历史（从旧到新），首条保证为 user，最多 `MAX_CHAT_MESSAGES` 条。
    ///
    /// 只取尾部 12 条；若截断后首条是 assistant，丢弃它——一个以助手发言开头的
    /// 历史没有意义，模型会把它当成「用户还没说话」。
    pub fn trimmed_history(&self) -> Vec<ChatTurn> {
        let mut out: Vec<ChatTurn> = self
            .messages
            .iter()
            .rev()
            .take(MAX_CHAT_MESSAGES)
            .rev()
            .cloned()
            .collect();
        if out.first().map(|m| m.role) == Some(ChatRole::Assistant) {
            out.remove(0);
        }
        out
    }
}

/// 模型给出的计划草稿。只能引用候选任务，不落库直至用户点击应用。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanDraft {
    pub items: Vec<PlanItemInput>,
    /// ≤200 字符。
    pub note: Option<String>,
}

/// 规划对话回复。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanChatReply {
    pub reply: String,
    pub draft: Option<PlanDraft>,
    /// 草稿被拒时的 i18n key（`error.plan_draft_invalid`），`None` 表示没有草稿或草稿合法。
    pub draft_error_key: Option<String>,
    pub rounds_today: u32,
}

/// 规划对话的可用状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanChatStatus {
    pub rounds_today: u32,
    /// `YYYY-MM-DD`（本地日历日）。
    pub day: String,
    /// 当前是否有可用的聊天运行时（配置或环境变量），以服务端判定为准。
    pub available: bool,
    /// 是否有用户显式启用（或环境变量兜底）的模型配置。
    ///
    /// 与 `available` 的区别：启用项的 Provider 构建失败时 `configured = true`
    /// 而 `available = false`；仅有环境变量兜底时两者都为 `true`。前端用
    /// 「两者皆假」才跳设置页，避免把「仅环境变量部署」误判成未配置。
    pub configured: bool,
}

fn invalid(detail: &'static str) -> AppError {
    AppError::new(ErrorCode::E001).with_detail(detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::Bucket;

    fn user(text: &str) -> ChatTurn {
        ChatTurn {
            role: ChatRole::User,
            text: text.into(),
        }
    }

    fn assistant(text: &str) -> ChatTurn {
        ChatTurn {
            role: ChatRole::Assistant,
            text: text.into(),
        }
    }

    fn ctx() -> PlanChatContext {
        PlanChatContext {
            energy: EnergyLevel::E3,
            capacity_min: 150,
            candidates: vec![],
            selected: vec![],
        }
    }

    fn request(messages: Vec<ChatTurn>) -> PlanChatRequest {
        PlanChatRequest {
            messages,
            context: ctx(),
        }
    }

    #[test]
    fn wire_names_are_camel_case_and_lowercase_roles() {
        let json = serde_json::to_string(&request(vec![user("hi")])).unwrap();
        assert!(json.contains("\"messages\""));
        assert!(json.contains("\"capacityMin\""));
        assert!(json.contains("\"role\":\"user\""));
        let status = PlanChatStatus {
            rounds_today: 2,
            day: "2026-11-30".into(),
            available: true,
            configured: true,
        };
        let json = serde_json::to_string(&status).unwrap();
        assert!(json.contains("\"roundsToday\":2"));
        assert!(json.contains("\"available\":true"));
        assert!(json.contains("\"configured\":true"));
        assert!(json.contains("\"draftErrorKey\"") || !json.contains("draft"));
    }

    #[test]
    fn accepts_minimal_valid_request() {
        assert!(request(vec![user("帮我安排今天")]).validate().is_ok());
        assert!(request(vec![user("开始"), assistant("好"), user("继续")])
            .validate()
            .is_ok());
    }

    #[test]
    fn rejects_empty_and_bad_boundaries() {
        let empty = request(vec![]);
        assert_eq!(empty.validate().unwrap_err().code, ErrorCode::E001);

        let first_assistant = request(vec![assistant("你好"), user("安排一下")]);
        assert_eq!(
            first_assistant.validate().unwrap_err().code,
            ErrorCode::E001
        );

        let last_assistant = request(vec![user("安排一下"), assistant("好的")]);
        assert_eq!(last_assistant.validate().unwrap_err().code, ErrorCode::E001);
    }

    #[test]
    fn rejects_blank_and_overlong_messages() {
        assert!(request(vec![user("   ")]).validate().is_err());
        let long = "字".repeat(MAX_MESSAGE_CHARS + 1);
        assert!(request(vec![user(&long)]).validate().is_err());
        let exact = "字".repeat(MAX_MESSAGE_CHARS);
        assert!(request(vec![user(&exact)]).validate().is_ok());
    }

    #[test]
    fn accepts_original_minutes_and_rejects_illegal_planned_min() {
        let mut req = request(vec![user("安排")]);
        req.context.selected = vec![PlanItemInput {
            task_id: TaskId::new(),
            bucket: Bucket::Must,
            planned_min: 17,
        }];
        assert!(req.validate().is_ok(), "既有 17 分钟不应强制改档");

        for bad in [0u16, 481] {
            let mut req = request(vec![user("安排")]);
            req.context.selected = vec![PlanItemInput {
                task_id: TaskId::new(),
                bucket: Bucket::Must,
                planned_min: bad,
            }];
            assert_eq!(
                req.validate().unwrap_err().code,
                ErrorCode::E001,
                "planned_min={bad} 必须拒绝"
            );
        }
    }

    #[test]
    fn rejects_duplicate_or_more_than_thirty_selected_items() {
        let mut req = request(vec![user("安排")]);
        req.context.selected = (0..MAX_DRAFT_ITEMS)
            .map(|_| PlanItemInput {
                task_id: TaskId::new(),
                bucket: Bucket::Must,
                planned_min: 17,
            })
            .collect();
        assert!(req.validate().is_ok(), "30 项是合法边界");

        req.context.selected.push(req.context.selected[0].clone());
        assert_eq!(req.validate().unwrap_err().code, ErrorCode::E001);

        req.context.selected.pop();
        req.context.selected[1].task_id = req.context.selected[0].task_id;
        let err = req.validate().unwrap_err();
        assert_eq!(err.code, ErrorCode::E001);
        assert!(err.detail.unwrap().contains("selected[1]"));
    }

    #[test]
    fn trimmed_history_boundaries_are_exact() {
        // 正好 12 条：原样保留（交替 user/assistant，首条是 user）。
        let twelve: Vec<ChatTurn> = (0..12)
            .map(|i| {
                if i % 2 == 0 {
                    user(&format!("u{i}"))
                } else {
                    assistant(&format!("a{i}"))
                }
            })
            .collect();
        let out = request(twelve.clone()).trimmed_history();
        assert_eq!(out, twelve, "12 条以内不得截断");

        // 13 条：只保留最后 12 条；若截断后首条是 assistant 必须丢弃。
        let mut thirteen = Vec::new();
        thirteen.push(user("最早"));
        for i in 0..12 {
            thirteen.push(if i % 2 == 0 {
                assistant(&format!("a{i}"))
            } else {
                user(&format!("u{i}"))
            });
        }
        let out = request(thirteen).trimmed_history();
        assert_eq!(out.len(), 11, "12 条里首条是 assistant，必须再丢弃一条");
        assert_eq!(out.first().map(|m| m.role), Some(ChatRole::User));

        // 首条 assistant（未超 12 条）也要丢弃。
        let out = request(vec![assistant("开场白"), user("一"), user("二")]).trimmed_history();
        assert_eq!(out.len(), 2);
        assert_eq!(out.first().map(|m| m.text.as_str()), Some("一"));

        // 只有一条 assistant：截断后为空（调用方需要兜底当前 user）。
        assert!(request(vec![assistant("只有我")])
            .trimmed_history()
            .is_empty());
    }

    #[test]
    fn rejects_invalid_selected_at_any_index() {
        // 校验必须逐条检查，而不是只看第一条。
        let mut req = request(vec![user("安排")]);
        req.context.selected = vec![
            PlanItemInput {
                task_id: TaskId::new(),
                bucket: Bucket::Must,
                planned_min: 25,
            },
            PlanItemInput {
                task_id: TaskId::new(),
                bucket: Bucket::Want,
                planned_min: 481,
            },
        ];
        let err = req.validate().unwrap_err();
        assert_eq!(err.code, ErrorCode::E001);
        assert!(
            err.detail.unwrap_or_default().contains("selected[1]"),
            "错误必须指出具体下标"
        );
    }

    #[test]
    fn trims_history_to_twelve_with_user_first() {
        let mut messages = vec![user("m0")];
        for i in 1..20 {
            messages.push(if i % 2 == 0 {
                user("x")
            } else {
                assistant("y")
            });
        }
        // 20 条，最后一条 i=19 是 assistant，追加 user 作为末条
        messages.push(user("最后"));
        let req = request(messages);
        let history = req.trimmed_history();
        assert!(history.len() <= MAX_CHAT_MESSAGES);
        assert_eq!(history.first().map(|m| m.role), Some(ChatRole::User));
        assert_eq!(history.last().map(|m| m.text.as_str()), Some("最后"));
    }
}

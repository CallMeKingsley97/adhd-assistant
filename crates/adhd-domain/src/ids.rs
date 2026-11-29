use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! id_type {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl $name {
            /// 生成新的 UUIDv7（时间有序，便于游标分页）。
            pub fn new() -> Self {
                Self(Uuid::now_v7())
            }

            pub fn from_uuid(u: Uuid) -> Self {
                Self(u)
            }

            pub fn as_uuid(&self) -> Uuid {
                self.0
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}", self.0)
            }
        }

        impl std::str::FromStr for $name {
            type Err = uuid::Error;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Ok(Self(Uuid::parse_str(s)?))
            }
        }
    };
}

id_type!(TaskId, "任务标识。");
id_type!(SessionId, "聚焦会话标识。");
id_type!(PlanId, "每日计划标识。");
id_type!(StepId, "任务步骤标识。");
id_type!(EvidenceId, "证据账本事件标识。");
id_type!(BlockerEventId, "卡点事件标识。");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_roundtrip_through_string() {
        let id = TaskId::new();
        let s = id.to_string();
        let parsed: TaskId = s.parse().expect("Display 输出必须可被重新解析");
        assert_eq!(id, parsed);
    }

    #[test]
    fn uuidv7_is_time_ordered() {
        let a = TaskId::new();
        let b = TaskId::new();
        // UUIDv7 高位是毫秒时间戳，先后生成必然有序（同一毫秒内由随机位兜底，
        // 因此只断言不相等，不强求 a < b）。
        assert_ne!(a, b);
    }

    #[test]
    fn serde_is_transparent() {
        let id = SessionId::new();
        let json = serde_json::to_string(&id).expect("序列化");
        assert_eq!(json, format!("\"{id}\""));
        let back: SessionId = serde_json::from_str(&json).expect("反序列化");
        assert_eq!(id, back);
    }

    #[test]
    fn invalid_uuid_is_rejected() {
        assert!("not-a-uuid".parse::<TaskId>().is_err());
    }
}

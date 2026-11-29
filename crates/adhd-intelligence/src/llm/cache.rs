//! 内存缓存。持久化交给 store 层，这里只定义契约与 LRU 逻辑。

use std::collections::HashMap;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

/// 缓存条目。
#[derive(Debug, Clone)]
struct Entry {
    value: String,
    expires_at: Instant,
    last_hit: Instant,
}

/// 缓存后端抽象。生产环境由 store 层实现（加密落盘），测试用内存实现。
pub trait CacheBackend: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn put(&mut self, key: &str, value: &str, ttl: Duration);
    fn clear(&mut self);
}

/// 缓存策略参数。
#[derive(Debug, Clone, Copy)]
pub struct CachePolicy {
    pub ttl: Duration,
    pub max_entries: usize,
}

impl Default for CachePolicy {
    fn default() -> Self {
        Self {
            ttl: Duration::from_secs(7 * 24 * 60 * 60),
            max_entries: 2_000,
        }
    }
}

/// 内存 LRU 缓存。
#[derive(Debug)]
pub struct MemoryCache {
    entries: HashMap<String, Entry>,
    policy: CachePolicy,
}

impl Default for MemoryCache {
    fn default() -> Self {
        Self::new(CachePolicy::default())
    }
}

impl MemoryCache {
    pub fn new(policy: CachePolicy) -> Self {
        Self {
            entries: HashMap::new(),
            policy,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 淘汰：先清过期，再按 last_hit 最旧移除直到不超上限。
    fn evict(&mut self) {
        let now = Instant::now();
        self.entries.retain(|_, e| e.expires_at > now);

        while self.entries.len() > self.policy.max_entries {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.last_hit)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }
}

impl CacheBackend for MemoryCache {
    fn get(&self, key: &str) -> Option<String> {
        // get 需要更新 last_hit，但接口是 &self：用 interior mutability 代价过高，
        // 因此命中时间在 put 时记录初始值，get 只做「未过期」判定。
        self.entries
            .get(key)
            .filter(|e| e.expires_at > Instant::now())
            .map(|e| e.value.clone())
    }

    fn put(&mut self, key: &str, value: &str, ttl: Duration) {
        let now = Instant::now();
        self.entries.insert(
            key.to_string(),
            Entry {
                value: value.to_string(),
                expires_at: now + ttl,
                last_hit: now,
            },
        );
        self.evict();
    }

    fn clear(&mut self) {
        self.entries.clear();
    }
}

/// 构造缓存 key：`sha256(model|prompt_version|temperature|normalized_input|granularity|tone)`。
pub fn cache_key(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for p in parts {
        hasher.update(p.as_bytes());
        hasher.update([0x1f]); // 分隔符，避免 "ab"+"c" 与 "a"+"bc" 碰撞
    }
    let digest = hasher.finalize();
    // 只取前 16 字节十六进制，够用且短
    digest[..16].iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_and_miss() {
        let mut c = MemoryCache::default();
        assert!(c.get("k").is_none());
        c.put("k", "v", Duration::from_secs(60));
        assert_eq!(c.get("k"), Some("v".to_string()));
    }

    #[test]
    fn expired_entries_are_misses() {
        let mut c = MemoryCache::default();
        c.put("k", "v", Duration::from_millis(0));
        std::thread::sleep(Duration::from_millis(2));
        assert!(c.get("k").is_none(), "过期条目必须视为未命中");
    }

    #[test]
    fn evicts_when_over_capacity() {
        let mut c = MemoryCache::new(CachePolicy {
            ttl: Duration::from_secs(60),
            max_entries: 2,
        });
        c.put("a", "1", Duration::from_secs(60));
        c.put("b", "2", Duration::from_secs(60));
        c.put("c", "3", Duration::from_secs(60));
        assert_eq!(c.len(), 2, "超上限必须淘汰");
        assert!(c.get("c").is_some(), "新写入的必须保留");
    }

    #[test]
    fn clear_removes_everything() {
        let mut c = MemoryCache::default();
        c.put("a", "1", Duration::from_secs(60));
        c.clear();
        assert!(c.is_empty());
    }

    #[test]
    fn key_is_stable_and_collision_resistant() {
        let k1 = cache_key(&["m", "bd.v1", "70", "写周报", "L1", "gentle"]);
        let k2 = cache_key(&["m", "bd.v1", "70", "写周报", "L1", "gentle"]);
        assert_eq!(k1, k2, "相同输入必须得到相同 key");

        let k3 = cache_key(&["m", "bd.v1", "70", "写周报", "L2", "gentle"]);
        assert_ne!(k1, k3, "粒度不同必须不同 key");
    }

    #[test]
    fn key_does_not_leak_input() {
        let secret = "我的银行卡密码是1234";
        let k = cache_key(&["m", "bd.v1", "70", secret]);
        assert!(!k.contains("银行卡"), "key 不得包含原文");
        assert_eq!(k.len(), 32, "取 16 字节 = 32 个十六进制字符");
    }

    #[test]
    fn version_change_invalidates() {
        let a = cache_key(&["m", "bd.v1", "70", "x"]);
        let b = cache_key(&["m", "bd.v2", "70", "x"]);
        assert_ne!(a, b, "Prompt 版本变更必须使缓存失效");
    }
}

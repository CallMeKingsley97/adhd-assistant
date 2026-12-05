-- 独立暂停锚；旧数据保留 NULL，无法可靠还原历史暂停时刻。
ALTER TABLE sessions ADD COLUMN paused_at TEXT;

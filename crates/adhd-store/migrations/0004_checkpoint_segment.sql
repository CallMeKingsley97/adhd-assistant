-- 检查点明确归属当前运行段；NULL 保留旧配对的保守墙钟校验，不猜测回填。
ALTER TABLE sessions ADD COLUMN checkpoint_started_at TEXT;

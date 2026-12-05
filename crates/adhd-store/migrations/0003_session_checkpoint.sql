-- 运行累计快照与采样时刻；NULL 表示旧记录没有可信运行检查点。
-- actual_sec 仍是当前段开始前的累计基数，不能由心跳直接覆写。
ALTER TABLE sessions ADD COLUMN checkpoint_sec INTEGER CHECK(checkpoint_sec BETWEEN 0 AND 4294967295);
ALTER TABLE sessions ADD COLUMN checkpoint_at TEXT;

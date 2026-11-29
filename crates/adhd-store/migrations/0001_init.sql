-- 迁移 0001_init
-- 严格照抄技术方案 3.4 的 DDL（13 张业务/元数据表 + 索引 + CHECK 约束）。
-- 注意：PRAGMA 由 actor 在连接建立时设置（WAL 不能在事务内切换），本文件只含 DDL。
-- 本文件在单个事务内由 migrate.rs 执行，禁止出现 BEGIN/COMMIT/VACUUM。

CREATE TABLE schema_migrations (
  version    INTEGER PRIMARY KEY,
  applied_at TEXT    NOT NULL
);

CREATE TABLE tasks (
  id            TEXT    PRIMARY KEY,                 -- UUIDv7（时间有序，利于游标分页）
  title         TEXT    NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
  raw_input_enc BLOB,                                -- AES-256-GCM 密文；原始乱念属敏感个人信息
  status        TEXT    NOT NULL DEFAULT 'captured'
                        CHECK (status IN ('captured','ready','scheduled','active','done','archived')),
  source        TEXT    NOT NULL DEFAULT 'manual'
                        CHECK (source IN ('hotkey','voice','manual','import')),
  locale        TEXT    NOT NULL DEFAULT 'zh-CN' CHECK (length(locale) <= 16),
  granularity   TEXT    CHECK (granularity IS NULL OR granularity IN ('L1','L2','L3')),
  est_min       INTEGER CHECK (est_min IS NULL OR est_min BETWEEN 1 AND 480),
  inference     TEXT    CHECK (inference IS NULL OR inference IN ('ai','rule','cached')),
  created_at    TEXT    NOT NULL,                    -- RFC3339 UTC
  updated_at    TEXT    NOT NULL,
  archived_at   TEXT
);
CREATE INDEX idx_tasks_status_created ON tasks (status, created_at DESC);
CREATE INDEX idx_tasks_archived       ON tasks (archived_at) WHERE archived_at IS NOT NULL;

CREATE TABLE steps (
  id           TEXT    PRIMARY KEY,
  task_id      TEXT    NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  seq          INTEGER NOT NULL CHECK (seq BETWEEN 0 AND 63),
  action       TEXT    NOT NULL CHECK (length(action) BETWEEN 1 AND 120),
  done_when    TEXT    CHECK (done_when IS NULL OR length(done_when) <= 160),
  est_min      INTEGER NOT NULL CHECK (est_min IN (1,2,5,10,15,25,45,60)),
  kind         TEXT    NOT NULL DEFAULT 'physical'
                       CHECK (kind IN ('physical','think','communicate','switch')),
  hint         TEXT    CHECK (hint IS NULL OR length(hint) <= 240),
  completed_at TEXT,
  created_at   TEXT    NOT NULL,
  updated_at   TEXT    NOT NULL,
  UNIQUE (task_id, seq)
);
CREATE INDEX idx_steps_task_open ON steps (task_id, completed_at);

CREATE TABLE sessions (
  id           TEXT    PRIMARY KEY,
  task_id      TEXT    NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  step_id      TEXT    REFERENCES steps(id) ON DELETE SET NULL,
  planned_sec  INTEGER NOT NULL CHECK (planned_sec BETWEEN 60 AND 21600),
  started_at   TEXT    NOT NULL,
  ended_at     TEXT,
  actual_sec   INTEGER NOT NULL DEFAULT 0 CHECK (actual_sec >= 0),
  state        TEXT    NOT NULL DEFAULT 'starting'
                       CHECK (state IN ('starting','running','paused','overtime','finished')),
  ended_reason TEXT    CHECK (ended_reason IS NULL OR ended_reason IN ('completed','user_stop','switch','time_up')),
  continue_of  TEXT    REFERENCES sessions(id) ON DELETE SET NULL,
  created_at   TEXT    NOT NULL,
  updated_at   TEXT    NOT NULL
);
CREATE INDEX idx_sessions_task_started ON sessions (task_id, started_at DESC);
CREATE INDEX idx_sessions_state        ON sessions (state) WHERE state <> 'finished';
CREATE INDEX idx_sessions_started      ON sessions (started_at DESC);

CREATE TABLE blocker_events (
  id               TEXT    PRIMARY KEY,
  task_id          TEXT    NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  blocker          TEXT    NOT NULL CHECK (blocker IN ('too_big','too_vague','too_afraid','no_energy')),
  detected_by      TEXT    NOT NULL CHECK (detected_by IN ('user_selected','rule_inferred')),
  intervention_key TEXT    CHECK (intervention_key IS NULL OR length(intervention_key) <= 64),
  resolved         INTEGER NOT NULL DEFAULT 0 CHECK (resolved IN (0,1)),
  created_at       TEXT    NOT NULL,
  updated_at       TEXT    NOT NULL
);
CREATE INDEX idx_blocker_task_created ON blocker_events (task_id, created_at DESC);

CREATE TABLE evidence (
  id         TEXT    PRIMARY KEY,
  kind       TEXT    NOT NULL CHECK (kind IN ('session_completed','partial_progress','stopped_here','captured_thought','self_care_action')),
  task_id    TEXT    REFERENCES tasks(id) ON DELETE SET NULL,
  session_id TEXT    REFERENCES sessions(id) ON DELETE SET NULL,
  minutes    INTEGER CHECK (minutes IS NULL OR minutes BETWEEN 0 AND 1440),
  note_enc   BLOB,                                   -- 加密
  occurred_at TEXT   NOT NULL,                       -- 事件归属日以本地时区计算
  created_at TEXT    NOT NULL,
  updated_at TEXT    NOT NULL
);
CREATE INDEX idx_evidence_occurred ON evidence (occurred_at DESC);
CREATE INDEX idx_evidence_kind     ON evidence (kind, occurred_at DESC);

CREATE TABLE day_plans (
  id             TEXT    PRIMARY KEY,
  plan_date      TEXT    NOT NULL UNIQUE,            -- 'YYYY-MM-DD'（本地日期）
  energy         INTEGER NOT NULL CHECK (energy BETWEEN 1 AND 5),
  capacity_min   INTEGER NOT NULL CHECK (capacity_min BETWEEN 0 AND 600),
  replanned_cnt  INTEGER NOT NULL DEFAULT 0 CHECK (replanned_cnt >= 0),
  created_at     TEXT    NOT NULL,
  updated_at     TEXT    NOT NULL
);

CREATE TABLE plan_items (
  id          TEXT    PRIMARY KEY,
  plan_id     TEXT    NOT NULL REFERENCES day_plans(id) ON DELETE CASCADE,
  task_id     TEXT    NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  bucket      TEXT    NOT NULL CHECK (bucket IN ('must','want','tiny')),
  planned_min INTEGER NOT NULL CHECK (planned_min BETWEEN 1 AND 480),
  moved_from  TEXT,
  created_at  TEXT    NOT NULL,
  updated_at  TEXT    NOT NULL,
  UNIQUE (plan_id, task_id)
);
CREATE INDEX idx_plan_items_plan ON plan_items (plan_id, bucket);

CREATE TABLE consents (
  consent_id   TEXT    PRIMARY KEY,                  -- 'sensitive_health','cloud_llm','cloud_asr','telemetry'
  version      TEXT    NOT NULL,
  granted      INTEGER NOT NULL CHECK (granted IN (0,1)),
  granted_at   TEXT,
  revoked_at   TEXT,
  copy_version TEXT    NOT NULL,                     -- 用户同意时的文案版本（合规证据）
  updated_at   TEXT    NOT NULL
);

CREATE TABLE settings (
  key          TEXT    PRIMARY KEY CHECK (length(key) <= 64),
  value_plain  TEXT,                                 -- 非敏感
  value_enc    BLOB,                                 -- 敏感（如云端 ASR 授权令牌）
  updated_at   TEXT    NOT NULL,
  CHECK (value_plain IS NOT NULL OR value_enc IS NOT NULL)
);

CREATE TABLE ai_cache (
  cache_key   TEXT    PRIMARY KEY,                   -- sha256(model|prompt_ver|temp|normalized_input|granularity)
  response_enc BLOB   NOT NULL,                      -- 含用户文本，必须加密
  mode        TEXT    NOT NULL CHECK (mode IN ('ai','rule')),
  created_at  TEXT    NOT NULL,
  last_hit_at TEXT    NOT NULL,
  hit_count   INTEGER NOT NULL DEFAULT 0,
  ttl_sec     INTEGER NOT NULL DEFAULT 604800       -- 7 天
);
CREATE INDEX idx_ai_cache_hit ON ai_cache (last_hit_at);

CREATE TABLE ai_usage (
  day        TEXT    NOT NULL,
  provider   TEXT    NOT NULL CHECK (length(provider) <= 32),
  requests   INTEGER NOT NULL DEFAULT 0,
  tokens_in  INTEGER NOT NULL DEFAULT 0,
  tokens_out INTEGER NOT NULL DEFAULT 0,
  updated_at TEXT    NOT NULL,
  PRIMARY KEY (day, provider)
);

CREATE TABLE crisis_events (
  id        TEXT    PRIMARY KEY,
  layer     TEXT    NOT NULL CHECK (layer IN ('keyword','semantic','user_report')),
  action    TEXT    NOT NULL CHECK (action IN ('referral_shown','session_blocked')),
  created_at TEXT   NOT NULL
);                                                   -- 仅存判定元数据，不存原文
CREATE INDEX idx_crisis_created ON crisis_events (created_at DESC);

CREATE TABLE telemetry_queue (
  id         TEXT    PRIMARY KEY,
  name       TEXT    NOT NULL CHECK (length(name) <= 48),
  props_json TEXT    NOT NULL CHECK (length(props_json) <= 512),  -- 仅枚举/数值，禁自由文本
  created_at TEXT    NOT NULL
);
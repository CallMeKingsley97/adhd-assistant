/**
 * 产品层常量（与研究/设计文档对齐）。
 * 颜色不在这里定义；所有可见颜色来自 tokens.css。
 */
import type {
  BlockerType,
  Bucket,
  ConsentId,
  EndReason,
  EnergyLevel,
  EvidenceKind,
  FinishOutcome,
  LlmProtocol,
  SessionState,
  ToneStyle,
} from "./ipc";

export interface EnergyMeta {
  level: EnergyLevel;
  label: string;
  capacityMin: number;
  maxFocus: number;
}

export const ENERGY_META: Record<EnergyLevel, EnergyMeta> = {
  e1: { level: "e1", label: "今天很低", capacityMin: 45, maxFocus: 1 },
  e2: { level: "e2", label: "勉强能动", capacityMin: 90, maxFocus: 2 },
  e3: { level: "e3", label: "一般", capacityMin: 150, maxFocus: 3 },
  e4: { level: "e4", label: "不错", capacityMin: 210, maxFocus: 4 },
  e5: { level: "e5", label: "很能打", capacityMin: 270, maxFocus: 5 },
};

export const ENERGY_ORDER: EnergyLevel[] = ["e1", "e2", "e3", "e4", "e5"];

export const EST_MIN_TIERS = [1, 2, 5, 10, 15, 25, 45, 60] as const;

export const DEFAULT_EST_MIN = 10;

export const BLOCKER_META: Record<BlockerType, { label: string; hint: string }> = {
  too_big: { label: "它太大了", hint: "它看着像个无底洞" },
  too_vague: { label: "不知道自己该做什么", hint: "说不清下一步" },
  too_afraid: { label: "我怕做不好", hint: "担心被看见、被评价" },
  no_energy: { label: "我一点力气都没有", hint: "今天身体不配合" },
};

export const BLOCKER_ORDER: BlockerType[] = ["too_big", "too_vague", "too_afraid", "no_energy"];

export const BUCKET_META: Record<Bucket, { label: string; hint: string }> = {
  must: { label: "必须", hint: "今天最要紧的一件" },
  want: { label: "想做", hint: "有余力就推进" },
  tiny: { label: "很小", hint: "两分钟能起头" },
};

export const BUCKET_ORDER: Bucket[] = ["must", "want", "tiny"];

export const EVIDENCE_META: Record<EvidenceKind, { label: string }> = {
  session_completed: { label: "完成了一次" },
  partial_progress: { label: "往前推了一点" },
  stopped_here: { label: "停在这里，也算数" },
  captured_thought: { label: "记下了一个念头" },
  self_care_action: { label: "照顾了一下自己" },
};

export const SESSION_STATE_META: Record<SessionState, { label: string }> = {
  starting: { label: "准备开始" },
  running: { label: "进行中" },
  paused: { label: "已暂停" },
  overtime: { label: "超时" },
  finished: { label: "已结束" },
};

export const END_REASON_META: Record<EndReason, { label: string }> = {
  completed: { label: "完成" },
  user_stop: { label: "主动停下" },
  switch: { label: "切换" },
  time_up: { label: "时间到" },
};

export const TONE_META: Record<ToneStyle, { label: string }> = {
  gentle: { label: "温和" },
  neutral: { label: "中性" },
  direct: { label: "直接" },
};

export const FINISH_OPTIONS: Array<{
  kind: FinishOutcome["kind"];
  label: string;
  hint: string;
}> = [
  { kind: "completed", label: "都完成", hint: "这一小步已经够了" },
  { kind: "partial", label: "有进展但没做完", hint: "往前推了一点，也算数" },
  { kind: "stopped_here", label: "只是停在这里", hint: "不需要解释，先停一下" },
];

export const EMPTY_DAY_COPY = "今天没有记录。休息也是可以的一天。";
export const LOW_ENERGY_ENOUGH_COPY = "今天已经够了。";
export const LOW_ENERGY_HINT_COPY = "今天能记一条就够。";

export const DISCLAIMER_COPY =
  "这不是医疗工具，也不替代专业帮助。如果此刻很难受，请联系你信任的人，或拨打心理援助热线 12356。";

export const CRISIS_COPY =
  "你刚才写的内容让我担心你的安全。我不是医疗专业人员，不能替代帮助。请立即联系：全国心理援助热线 12356（24 小时）/ 北京心理危机研究与干预中心 010-82951332 / 紧急情况拨打 120。如果你愿意，也可以联系你信任的人。";

export interface ConsentCopy {
  id: ConsentId;
  title: string;
  what: string;
  why: string;
  protect: string;
  refuse: string;
  rejectLabel: string;
  agreeLabel: string;
}

export const CONSENT_COPY: Record<ConsentId, ConsentCopy> = {
  sensitive_health: {
    id: "sensitive_health",
    title: "需要你的同意",
    what: "你输入的内容可能涉及情绪或健康状态，属于敏感个人信息。",
    why: "它只用来帮你整理任务，并保存在本机。",
    protect: "本机加密保存，只有你能读到。",
    refuse: "拒绝后只保存整理后的步骤，不保存原文；记录与拆解仍可使用。",
    rejectLabel: "不同意（只存整理后）",
    agreeLabel: "同意",
  },
  cloud_llm: {
    id: "cloud_llm",
    title: "需要你的同意",
    what: "为了生成更细的步骤和今日安排，需要把你今天计划里的任务标题、时长和对话内容（已隐藏链接与号码）发送给你配置的 AI 服务。",
    why: "AI 只负责把步骤写得更细、帮你安排今天，规则拆解始终可用。",
    protect: "内容按次使用，不进入训练；只发给设置里启用的那一个 AI 服务。",
    refuse: "不发送也能用简化模式与手动安排，功能不打折。",
    rejectLabel: "不同意（用简化模式）",
    agreeLabel: "同意",
  },
  cloud_asr: {
    id: "cloud_asr",
    title: "需要你的同意",
    what: "云端转写会把录音发送给境内服务商。",
    why: "为了在不下载本地模型时也能语音输入。",
    protect: "录音按次转写，不长期保存；默认本地转写不联网。",
    refuse: "保持本地转写，语音输入仍可用。",
    rejectLabel: "不同意（保持本地）",
    agreeLabel: "同意",
  },
  telemetry: {
    id: "telemetry",
    title: "需要你的同意",
    what: "发送匿名使用统计（不含你写的内容）。",
    why: "用来判断哪些流程让人卡住。",
    protect: "只含事件名与数值，不含你写的内容。",
    refuse: "不发送统计，不影响任何功能。",
    rejectLabel: "不同意",
    agreeLabel: "同意",
  },
};

export const CONSENT_ORDER: ConsentId[] = [
  "sensitive_health",
  "cloud_llm",
  "cloud_asr",
  "telemetry",
];

export const CONSENT_NAME: Record<ConsentId, string> = {
  sensitive_health: "敏感健康信息",
  cloud_llm: "云端 AI",
  cloud_asr: "云端语音转写",
  telemetry: "匿名使用统计",
};

/**
 * 模型协议元数据（设置表单的分段选项与列表徽标共用）。
 *
 * `baseUrlHint` 直接给出带 API 前缀的示例：两种协议都要求 baseUrl 含前缀
 * （OpenAI 兼容含 `/v1`，Anthropic 含 `/v1`），写错只会在「测试连接」时
 * 得到 404，用户很难自己看出原因。
 */
export const LLM_PROTOCOL_META: Record<
  LlmProtocol,
  { label: string; hint: string; baseUrlHint: string }
> = {
  openai_compat: {
    label: "OpenAI 兼容",
    hint: "通义、豆包、DeepSeek、Ollama 等",
    baseUrlHint: "https://api.example.com/v1",
  },
  anthropic_messages: {
    label: "Anthropic",
    hint: "Claude Messages 原生协议",
    baseUrlHint: "https://api.anthropic.com/v1",
  },
};

export const LLM_PROTOCOL_ORDER: LlmProtocol[] = ["openai_compat", "anthropic_messages"];

/** 最多保存的模型配置数量（与后端 `MAX_LLM_PROFILES` 一致）。 */
export const MAX_LLM_PROFILES = 8;

export const COMPASSION_TAG_LABEL: Record<string, string> = {
  fact: "事实",
  common_humanity: "共同人性",
  not_worse: "不更糟",
  optional_next_step: "可选下一步",
  third_person: "第三人称",
};

export function energyMeta(level: EnergyLevel): EnergyMeta {
  return ENERGY_META[level] ?? ENERGY_META.e3;
}

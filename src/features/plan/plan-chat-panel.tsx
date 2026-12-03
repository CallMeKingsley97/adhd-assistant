import { MessageCircle, Send, Sparkles, X } from "lucide-react";
import { useRef, useState } from "react";

import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";
import { cn } from "../../components/ui/cn";
import { Textarea } from "../../components/ui/input";
import { BUCKET_META } from "../../lib/domain";
import {
  consentIdFromError,
  errorMessage,
  isConsentRequired,
  isCrisisIntercepted,
  toAppError,
} from "../../lib/errors";
import type {
  ChatTurn,
  EnergyLevel,
  PlanChatCandidate,
  PlanChatReply,
  PlanDraft,
  PlanItemInput,
  Task,
} from "../../lib/ipc";
import { t } from "../../lib/i18n";
import { ipc } from "../../lib/ipc";
import { localDateString } from "../../lib/time";
import { openWindow } from "../../lib/windows";
import { usePlanStore } from "../../store/plan.store";
import { useSettingsStore } from "../../store/settings.store";
import { useUiStore } from "../../store/ui.store";

/** 一次发送最多携带的消息条数（与后端 `MAX_CHAT_MESSAGES` 一致）。 */
const MAX_CHAT_MESSAGES = 12;
/** 单条消息最大字符数。 */
const MAX_MESSAGE_CHARS = 1000;
/** 超出容量 20% 才需要二次确认（与计划页既有阈值一致）。 */
const CAPACITY_CONFIRM_RATIO = 1.2;
/**
 * 后端「同意已授予、但云端开关关闭」的专属文案 key（`consent_gate.rs`）。
 *
 * 它与「未同意」同为 E010，但处理方式完全不同：未同意要弹同意卡，
 * 开关关闭弹同意卡只会原地循环（同意不会打开开关）。
 */
const SWITCH_OFF_KEY = "consent.cloud_llm_disabled";

interface PickedItem {
  bucket: PlanItemInput["bucket"];
  plannedMin: number;
}

interface ChatMessage {
  role: ChatTurn["role"];
  text: string;
}

export interface PlanChatPanelProps {
  candidates: Task[];
  picked: Record<string, PickedItem>;
  energy: EnergyLevel | null;
  capacity: number;
}

/**
 * 计划页「和 AI 聊聊」：多轮对话 + 草稿预览。
 *
 * 边界（技术方案 §3.4.2）：
 * - 入口判定：先读 `plan_chat_status`（只读状态，不发起网络请求），以服务端
 *   `available` 为准决定是否放行（仅环境变量部署时快照为空但运行时可用）；
 *   仅当 `available === false` 才跳设置；未同意 → 同意弹层；已同意但开关关闭
 *   → 直接引导到设置打开开关（不能弹同意层，否则无法自愈）；
 *   无能量档 → 提示先选；
 * - 任何失败都不调用 `setItems`；
 * - 草稿应用必须先经用户确认（超容量 20% 再确认一次），应用后不自动开始会话。
 */
export function PlanChatPanel({ candidates, picked, energy, capacity }: PlanChatPanelProps) {
  const cloudLlmEnabled = useSettingsStore((state) => state.settings?.cloudLlmEnabled ?? false);
  const consentGranted = useSettingsStore(
    (state) => state.consents.cloud_llm?.granted === true,
  );
  const showToast = useUiStore((state) => state.showToast);

  const [open, setOpen] = useState(false);
  const [checking, setChecking] = useState(false);
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [input, setInput] = useState("");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [draft, setDraft] = useState<PlanDraft | null>(null);
  const [draftErrorKey, setDraftErrorKey] = useState<string | null>(null);
  const [roundsToday, setRoundsToday] = useState<number | null>(null);
  const [override, setOverride] = useState(false);
  // 最后一次成功发起的用户文本：失败后输入框已清空，重试必须能取回这句话。
  const lastSent = useRef<string | null>(null);

  const canSend = energy !== null && !sending;

  /** 同意后的统一收尾：开关关闭时不能再弹同意层，只能引导去设置打开。 */
  function afterConsentGranted(): void {
    if (!(useSettingsStore.getState().settings?.cloudLlmEnabled ?? false)) {
      showToast("云端 AI 已同意，但开关还关着。去设置里打开「云端 AI」再回来。");
      void openWindow("settings");
      return;
    }
    setOpen(true);
    void refreshStatus();
  }

  async function openPanel(): Promise<void> {
    if (checking) return;
    setChecking(true);
    let status: Awaited<ReturnType<typeof ipc.planChatStatus>> | null = null;
    try {
      status = await ipc.planChatStatus();
    } catch {
      // 状态读取失败不阻断入口：发送时后端会给出准确原因。
    } finally {
      setChecking(false);
    }
    // 是否可发送以服务端 `available` 为准：仅环境变量部署时快照为空，
    // 但后端运行时可用，必须放行（这正是 R2-002 的修复点）。
    if (status && !status.available) {
      showToast(
        status.configured
          ? "模型配置暂时不可用，去设置里检查一下。"
          : "还没有设置可用的大模型，先去设置里添加并启用一个模型。",
      );
      void openWindow("settings");
      return;
    }
    if (!consentGranted) {
      useUiStore.getState().openConsent("cloud_llm", (granted) => {
        if (granted) afterConsentGranted();
      });
      return;
    }
    // 「已同意 + 开关关闭」是正常状态，不是缺同意：再弹同意层只会原地循环。
    if (!cloudLlmEnabled) {
      showToast("云端 AI 开关还关着，去设置里打开后再回来。");
      void openWindow("settings");
      return;
    }
    setOpen(true);
    void refreshStatus();
  }

  async function refreshStatus(): Promise<void> {
    try {
      const status = await ipc.planChatStatus();
      setRoundsToday(status.roundsToday);
    } catch {
      // 状态读取失败不影响发送：轮数展示缺失比拦住对话更糟。
    }
  }

  function contextOf() {
    const chatCandidates: PlanChatCandidate[] = candidates.map((task) => ({
      taskId: task.id,
      title: task.title,
      estMin: task.estMin ?? null,
    }));
    const selected: PlanItemInput[] = candidates
      .filter((task) => Boolean(picked[task.id]))
      .map((task) => ({
        taskId: task.id,
        bucket: picked[task.id]?.bucket ?? "want",
        plannedMin: picked[task.id]?.plannedMin ?? 10,
      }));
    return {
      energy: energy ?? ("e3" as EnergyLevel),
      // 服务端会按 energy 重算；这里填只是保持本地展示一致。
      capacityMin: capacity,
      candidates: chatCandidates,
      selected,
    };
  }

  async function submit(text: string, appendUser: boolean): Promise<void> {
    const trimmed = text.trim();
    if (!trimmed || sending) return;
    if (energy === null) {
      showToast("先选一个能量档。");
      return;
    }
    lastSent.current = trimmed;
    // 首次发送追加 user 气泡；重试时上一条 user 消息已在列表里，不能重复追加
    //（否则用户会看到同一句话出现两次，模型也会收到重复上下文）。
    const last = messages[messages.length - 1];
    const next: ChatMessage[] =
      !appendUser && last?.role === "user" && last.text === trimmed
        ? [...messages]
        : [...messages, { role: "user" as const, text: trimmed }].slice(-MAX_CHAT_MESSAGES);
    setMessages(next);
    setInput("");
    setSending(true);
    setError(null);
    setDraft(null);
    setDraftErrorKey(null);

    try {
      // 后端要求末条为 user、首条为 user；截断后若首条是 assistant，丢掉它。
      const turns: ChatTurn[] = next.map((message) => ({
        role: message.role,
        text: message.text,
      }));
      while (turns.length > 0 && turns[0]?.role === "assistant") turns.shift();
      const trimmedTurns: ChatTurn[] = turns.slice(-MAX_CHAT_MESSAGES).map((turn) => ({
        role: turn.role,
        text: turn.text.slice(0, MAX_MESSAGE_CHARS),
      }));
      const reply: PlanChatReply = await ipc.planChatSend({
        messages: trimmedTurns,
        context: contextOf(),
      });
      setMessages((current) => [...current, { role: "assistant", text: reply.reply }]);
      setDraft(reply.draft ?? null);
      setDraftErrorKey(reply.draftErrorKey ?? null);
      setRoundsToday(reply.roundsToday);
    } catch (caught) {
      if (isCrisisIntercepted(caught)) {
        useUiStore.getState().openCrisis();
        return;
      }
      const appError = toAppError(caught);
      // 先区分「开关关闭」：此时同意已授予，再弹同意层只会原地循环
      //（同意不会打开开关），必须给出可操作的去处。
      if (appError.code === "E010" && appError.messageKey === SWITCH_OFF_KEY) {
        setError(t(SWITCH_OFF_KEY));
        showToast("云端 AI 开关关着，去设置里打开后再试。");
        void openWindow("settings");
        return;
      }
      if (isConsentRequired(caught)) {
        const consentId = consentIdFromError(caught);
        useUiStore.getState().openConsent(consentId ?? "cloud_llm", (granted) => {
          if (granted) afterConsentGranted();
        });
        return;
      }
      setError(
        appError.code === "E008"
          ? "这次没整理好，换个说法再试。"
          : errorMessage(caught),
      );
    } finally {
      setSending(false);
    }
  }

  function send(): void {
    void submit(input, true);
  }

  /** 失败重试：重新提交最后一次文本，不重复追加 user 气泡。 */
  function retry(): void {
    const text = lastSent.current;
    if (!text) return;
    void submit(text, false);
  }

  async function applyDraft(items: PlanItemInput[]): Promise<void> {
    const total = items.reduce((sum, item) => sum + item.plannedMin, 0);
    if (!override && total > capacity * CAPACITY_CONFIRM_RATIO) {
      setOverride(true);
      return;
    }
    try {
      await usePlanStore.getState().setItems(localDateString(), items);
      setDraft(null);
      setOverride(false);
      setOpen(false);
      showToast("已按 AI 的安排更新今日计划。");
    } catch (caught) {
      setError(errorMessage(caught));
    }
  }

  if (!open) {
    return (
      <Card className="flex flex-wrap items-center justify-between gap-2 px-4 py-3">
        <div className="flex items-center gap-2">
          <Sparkles size={16} aria-hidden className="text-action" />
          <p className="t-caption text-ink-2">
            不知道今天怎么排？和 AI 聊聊，它会给出一个可以改的草稿。
          </p>
        </div>
        <Button variant="secondary" size="sm" onClick={openPanel}>
          <MessageCircle size={15} aria-hidden />
          和 AI 聊聊
        </Button>
      </Card>
    );
  }

  const draftTasks = draft
    ? draft.items.map((item) => ({
        item,
        title: candidates.find((task) => task.id === item.taskId)?.title ?? "这件事",
      }))
    : [];
  const draftTotal = draft?.items.reduce((sum, item) => sum + item.plannedMin, 0) ?? 0;

  return (
    <Card className="p-0">
      <div className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
        <div>
          <h2 className="t-h3 text-ink">和 AI 聊聊今天</h2>
          <p className="num t-micro text-ink-3">
            {roundsToday === null ? "不设每日上限" : `今日对话 ${roundsToday} 轮 · 不设上限`}
          </p>
        </div>
        <Button
          variant="ghost"
          size="icon"
          aria-label="收起对话"
          onClick={() => {
            setOpen(false);
            setError(null);
          }}
        >
          <X size={16} aria-hidden />
        </Button>
      </div>

      <div className="max-h-[20rem] space-y-2 overflow-y-auto px-4 py-3">
        {messages.length === 0 ? (
          <p className="t-caption text-ink-3">
            例如：「今天只有两小时，怎么排？」或者「把最难的放在上午」。
          </p>
        ) : (
          messages.map((message, index) => (
            <div
              key={`${message.role}-${index}`}
              className={cn(
                "max-w-[85%] rounded-card px-3 py-2 t-body",
                message.role === "user"
                  ? "ml-auto bg-action-soft text-ink"
                  : "bg-sunken text-ink",
              )}
            >
              {message.text}
            </div>
          ))
        )}
        {sending ? <p className="t-caption text-ink-3">正在整理…</p> : null}
      </div>

      {draftErrorKey ? (
        <p className="border-t border-line px-4 py-2 t-caption text-ink-2">
          {t(draftErrorKey)}
        </p>
      ) : null}

      {draft ? (
        <div className="border-t border-line px-4 py-3">
          <p className="t-caption text-ink-2">AI 的建议（还不会保存，确认后才会应用）</p>
          <ul className="mt-2 space-y-1">
            {draftTasks.map(({ item, title }) => (
              <li key={item.taskId} className="flex items-center gap-2">
                <span className="shrink-0 rounded-chip border border-line px-2 py-0.5 t-micro text-ink-2">
                  {BUCKET_META[item.bucket].label}
                </span>
                <span className="min-w-0 flex-1 truncate t-body text-ink">{title}</span>
                <span className="num shrink-0 t-caption text-ink-3">{item.plannedMin} 分钟</span>
              </li>
            ))}
          </ul>
          <div className="mt-2 flex items-center justify-between gap-2">
            <p className="num t-micro text-ink-3">共 {draftTotal} 分钟 · 今天容量约 {capacity} 分钟</p>
            <Button variant="ink" size="sm" onClick={() => void applyDraft(draft.items)}>
              {override ? "仍然应用" : "整体应用"}
            </Button>
          </div>
          {override ? (
            <p className="t-micro mt-1 text-ink-2">超过容量约 20%，仍然可以这样安排。</p>
          ) : null}
        </div>
      ) : null}

      {error ? (
        <div className="border-t border-line px-4 py-2">
          <p role="alert" className="t-caption text-ink">
            {error}
          </p>
          <div className="mt-1 flex justify-end">
            <Button variant="ghost" size="sm" disabled={sending} onClick={retry}>
              再试一次
            </Button>
          </div>
        </div>
      ) : null}

      <div className="border-t border-line px-4 py-3">
        <Textarea
          aria-label="对 AI 说"
          rows={2}
          value={input}
          maxLength={MAX_MESSAGE_CHARS}
          placeholder={energy === null ? "先选一个能量档，再开始对话" : "说说今天想怎么安排"}
          disabled={sending}
          onChange={(event) => setInput(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !event.shiftKey) {
              event.preventDefault();
              void send();
            }
          }}
        />
        <div className="mt-2 flex items-center justify-between gap-2">
          <p className="t-micro text-ink-3">Enter 发送 · Shift+Enter 换行</p>
          <Button variant="primary" size="sm" disabled={!canSend || !input.trim()} onClick={() => void send()}>
            <Send size={14} aria-hidden />
            发送
          </Button>
        </div>
      </div>
    </Card>
  );
}

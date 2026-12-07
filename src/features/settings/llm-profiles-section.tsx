import { useState } from "react";

import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";
import { Field } from "../../components/ui/field";
import { TextInput } from "../../components/ui/input";
import { Segmented } from "../../components/ui/segmented";
import { LLM_PROTOCOL_META, LLM_PROTOCOL_ORDER, MAX_LLM_PROFILES } from "../../lib/domain";
import { errorMessage } from "../../lib/errors";
import type { LlmProfileInput, LlmProfileSummary, LlmProtocol } from "../../lib/ipc";
import { ipc } from "../../lib/ipc";
import { useSettingsStore } from "../../store/settings.store";
import { useUiStore } from "../../store/ui.store";

interface FormState {
  /** 空串 = 新建。 */
  id: string;
  name: string;
  protocol: LlmProtocol;
  baseUrl: string;
  model: string;
  apiKey: string;
}

const EMPTY_FORM: FormState = {
  id: "",
  name: "",
  protocol: "openai_compat",
  baseUrl: "",
  model: "",
  apiKey: "",
};

function formOf(profile: LlmProfileSummary): FormState {
  return {
    id: profile.id,
    name: profile.name,
    protocol: profile.protocol,
    baseUrl: profile.baseUrl,
    model: profile.model,
    // 已保存的 Key 永不回显；留空表示不修改。
    apiKey: "",
  };
}

/**
 * 设置页「模型连接」：多套配置的增删改、启用、测试连接。
 *
 * 约束（技术方案 §3.4.1）：
 * - Key 输入 `type="password"`，已保存时 placeholder 提示「留空则不修改」；
 * - 删除启用项需要内联二次确认（不复用隐私删除令牌）；
 * - 费用与轮次提示必须可见：应用不设每日对话次数上限。
 */
export function LlmProfilesSection() {
  const profiles = useSettingsStore((state) => state.llmProfiles);
  const llmActiveId = useSettingsStore((state) => state.llmActiveId);
  const reload = useSettingsStore((state) => state.load);
  const showToast = useUiStore((state) => state.showToast);
  const [form, setForm] = useState<FormState | null>(null);
  const [saving, setSaving] = useState(false);
  const [testingId, setTestingId] = useState<string | null>(null);
  const [testResult, setTestResult] = useState<Record<string, string>>({});
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  // 启用项必须在列表里才有「使用中」按钮；指向不存在配置的悬空 id 也走这里。
  const activeInList = profiles.some((profile) => profile.id === llmActiveId);

  /** 清空启用项（`activate(null)`）。列表为空时这是唯一的恢复入口。 */
  async function deactivate(): Promise<void> {
    try {
      await ipc.llmProfileActivate(null);
      await reload();
      showToast("已停用当前模型，回到本地规则模式。");
    } catch (caught) {
      showToast(errorMessage(caught));
    }
  }

  function update(patch: Partial<FormState>): void {
    setForm((current) => (current ? { ...current, ...patch } : current));
  }

  async function save(): Promise<void> {
    if (!form || saving) return;
    if (!form.name.trim() || !form.model.trim() || !form.baseUrl.trim()) {
      showToast("名称、地址与模型名都要填。");
      return;
    }
    if (!form.id && !form.apiKey.trim()) {
      showToast("新建配置需要填 API Key。");
      return;
    }
    const input: LlmProfileInput = {
      id: form.id || null,
      name: form.name,
      protocol: form.protocol,
      baseUrl: form.baseUrl,
      model: form.model,
      apiKey: form.apiKey.trim() ? form.apiKey : null,
    };
    setSaving(true);
    try {
      await ipc.llmProfileSave(input);
      await reload();
      setForm(null);
      showToast("模型配置已保存。");
    } catch (caught) {
      showToast(errorMessage(caught));
    } finally {
      setSaving(false);
    }
  }

  async function activate(profile: LlmProfileSummary): Promise<void> {
    try {
      await ipc.llmProfileActivate(profile.active ? null : profile.id);
      await reload();
    } catch (caught) {
      showToast(errorMessage(caught));
    }
  }

  async function test(profile: LlmProfileSummary): Promise<void> {
    setTestingId(profile.id);
    setTestResult((current) => ({ ...current, [profile.id]: "正在连接…" }));
    try {
      const result = await ipc.llmTestConnection(profile.id);
      setTestResult((current) => ({
        ...current,
        [profile.id]: result.ok ? `连接成功 · ${result.latencyMs}ms` : "连接失败",
      }));
    } catch (caught) {
      setTestResult((current) => ({ ...current, [profile.id]: errorMessage(caught) }));
    } finally {
      setTestingId(null);
    }
  }

  async function remove(id: string): Promise<void> {
    try {
      await ipc.llmProfileDelete(id);
      await reload();
      setConfirmDeleteId(null);
      if (form?.id === id) setForm(null);
      showToast("模型配置已删除。");
    } catch (caught) {
      showToast(errorMessage(caught));
    }
  }

  return (
    <Card className="overflow-hidden p-0">
      <div className="flex flex-wrap items-baseline justify-between gap-2 border-b border-line bg-sunken/60 px-5 py-3.5">
        <div className="flex items-baseline gap-2.5">
          <span className="font-mono text-[11px] font-semibold text-action">04</span>
          <h2 className="t-h2 text-ink">模型连接</h2>
        </div>
        <span className="font-mono text-[10px] tracking-[0.14em] text-ink-3 uppercase">
          LLM PROFILES
        </span>
      </div>
      <div className="p-5">
      <p className="t-caption text-ink-2">
        费用由你配置的服务商计算；应用不设每日对话次数上限。API Key
        加密保存在本机，保存后不再显示。
      </p>

      <div className="mt-4 space-y-3">
        {profiles.length === 0 ? (
          <div className="rounded-control bg-sunken p-3">
            <p className="t-caption text-ink-3">
              还没有模型。添加一个之后，计划页就可以和 AI 一起安排今天。
            </p>
            {llmActiveId !== null ? (
              <div className="mt-2 flex flex-wrap items-center justify-between gap-2">
                <p className="t-caption text-ink-2">
                  配置列表读不出来了，但还留着一个启用项。先把启用项清掉，再重新添加即可恢复。
                </p>
                <Button variant="secondary" size="sm" onClick={() => void deactivate()}>
                  停用当前模型
                </Button>
              </div>
            ) : null}
          </div>
        ) : null}

        {/* 列表非空但启用项悬空（理论上后端读取侧已归一化，这里再留一层 UI 兜底）：
            没有「使用中」按钮可点，也要给用户一个显式恢复入口。 */}
        {profiles.length > 0 && llmActiveId !== null && !activeInList ? (
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-control bg-sunken p-3">
            <p className="t-caption text-ink-2">启用项指向的模型已不在列表里。</p>
            <Button variant="secondary" size="sm" onClick={() => void deactivate()}>
              停用当前模型
            </Button>
          </div>
        ) : null}

        {profiles.map((profile) => (
          <div key={profile.id} className="rounded-control border border-line p-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="min-w-0">
                <p className="t-body-strong truncate text-ink">
                  {profile.name}
                  <span className="t-micro ml-2 rounded-chip border border-line px-1.5 py-0.5 text-ink-2">
                    {LLM_PROTOCOL_META[profile.protocol].label}
                  </span>
                </p>
                <p className="t-micro truncate text-ink-3">
                  {profile.model} · {profile.baseUrl}
                </p>
              </div>
              <div className="flex items-center gap-1.5">
                <Button
                  variant={profile.active ? "primary" : "secondary"}
                  size="sm"
                  aria-pressed={profile.active}
                  onClick={() => void activate(profile)}
                >
                  {profile.active ? "使用中" : "启用"}
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={testingId === profile.id}
                  onClick={() => void test(profile)}
                >
                  测试
                </Button>
                <Button variant="ghost" size="sm" onClick={() => setForm(formOf(profile))}>
                  编辑
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() =>
                    setConfirmDeleteId((current) => (current === profile.id ? null : profile.id))
                  }
                >
                  删除
                </Button>
              </div>
            </div>
            {testResult[profile.id] ? (
              <p className="t-micro mt-1.5 text-ink-2">{testResult[profile.id]}</p>
            ) : null}
            {confirmDeleteId === profile.id ? (
              <div className="mt-2 flex items-center justify-between gap-2 rounded-control bg-sunken p-2">
                <p className="t-caption text-ink-2">
                  删除后这套配置与 Key 都会移除，无法恢复。
                </p>
                <div className="flex gap-1.5">
                  <Button variant="ghost" size="sm" onClick={() => setConfirmDeleteId(null)}>
                    取消
                  </Button>
                  <Button variant="ink" size="sm" onClick={() => void remove(profile.id)}>
                    确认删除
                  </Button>
                </div>
              </div>
            ) : null}
          </div>
        ))}

        {form === null ? (
          <Button
            variant="secondary"
            size="sm"
            disabled={profiles.length >= MAX_LLM_PROFILES}
            onClick={() => setForm({ ...EMPTY_FORM })}
          >
            {profiles.length >= MAX_LLM_PROFILES
              ? `最多 ${MAX_LLM_PROFILES} 套配置`
              : "添加模型"}
          </Button>
        ) : (
          <div className="space-y-3 rounded-control border border-line p-3">
            <div>
              <p className="t-caption mb-1.5 text-ink-2">协议</p>
              <Segmented<LlmProtocol>
                label="协议"
                options={LLM_PROTOCOL_ORDER.map((value) => ({
                  value,
                  label: LLM_PROTOCOL_META[value].label,
                  hint: LLM_PROTOCOL_META[value].hint,
                }))}
                value={form.protocol}
                onChange={(next) => update({ protocol: next })}
              />
              <p className="t-micro mt-1 text-ink-3">{LLM_PROTOCOL_META[form.protocol].hint}</p>
            </div>
            <Field label="名称" htmlFor="llm-name">
              <TextInput
                id="llm-name"
                value={form.name}
                maxLength={40}
                placeholder="例如：工作用模型"
                onChange={(event) => update({ name: event.target.value })}
              />
            </Field>
            <Field
              label="Base URL"
              htmlFor="llm-base-url"
              hint={`需要包含 API 前缀，例如 ${LLM_PROTOCOL_META[form.protocol].baseUrlHint}`}
            >
              <TextInput
                id="llm-base-url"
                value={form.baseUrl}
                spellCheck={false}
                placeholder={LLM_PROTOCOL_META[form.protocol].baseUrlHint}
                onChange={(event) => update({ baseUrl: event.target.value })}
              />
            </Field>
            <Field label="模型名" htmlFor="llm-model">
              <TextInput
                id="llm-model"
                value={form.model}
                spellCheck={false}
                maxLength={80}
                placeholder="例如：qwen2.5-72b-instruct"
                onChange={(event) => update({ model: event.target.value })}
              />
            </Field>
            <Field
              label="API Key"
              htmlFor="llm-api-key"
              hint={
                form.id
                  ? "已保存，留空则不修改。"
                  : "只保存在本机加密存储里，不会显示回来。"
              }
            >
              <TextInput
                id="llm-api-key"
                type="password"
                autoComplete="off"
                value={form.apiKey}
                placeholder={form.id ? "已保存，留空则不修改" : "粘贴 API Key"}
                onChange={(event) => update({ apiKey: event.target.value })}
              />
            </Field>
            <div className="flex justify-end gap-2">
              <Button variant="ghost" size="sm" onClick={() => setForm(null)}>
                取消
              </Button>
              <Button variant="ink" size="sm" disabled={saving} onClick={() => void save()}>
                {saving ? "保存中…" : "保存"}
              </Button>
            </div>
          </div>
        )}
      </div>
      </div>
    </Card>
  );
}

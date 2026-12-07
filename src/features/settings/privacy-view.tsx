import { useDataGuard } from "../../store/data.store";
import { Trash2 } from "lucide-react";
import { useState } from "react";

import { PrivacyNotice } from "../../components/privacy-notice";
import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";
import { Dialog, DialogContent } from "../../components/ui/dialog";
import { Field } from "../../components/ui/field";
import { TextInput } from "../../components/ui/input";
import { Segmented } from "../../components/ui/segmented";
import { Toggle } from "../../components/ui/switch";
import {
  CONSENT_NAME,
  CONSENT_ORDER,
  DISCLAIMER_COPY,
} from "../../lib/domain";
import { errorMessage } from "../../lib/errors";
import type { ExportResult } from "../../lib/ipc";
import { ipc } from "../../lib/ipc";
import { bytesLabel } from "../../lib/format";
import { useSettingsStore } from "../../store/settings.store";
import { useUiStore } from "../../store/ui.store";

/** 隐私：导出、删除、授权状态与固定声明。 */
export function PrivacyView() {
  const isCurrent = useDataGuard();
  const consents = useSettingsStore((state) => state.consents);
  const openConsent = useUiStore((state) => state.openConsent);
  const [format, setFormat] = useState<"json" | "markdown">("json");
  const [includeSensitive, setIncludeSensitive] = useState(false);
  const [result, setResult] = useState<ExportResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [deleteOpen, setDeleteOpen] = useState(false);
  const [token, setToken] = useState("");

  async function exportData(): Promise<void> {
    if (!isCurrent()) return;
    setBusy(true);
    setError(null);
    try {
      const exported = await ipc.privacyExport({ format }, includeSensitive);
      if (!isCurrent()) return;
      setResult(exported);
    } catch (caught) {
      if (!isCurrent()) return;
      setError(errorMessage(caught));
    } finally {
      if (isCurrent()) setBusy(false);
    }
  }

  // 令牌只认后端下发的：前端再写一份常量，两边迟早漂移，
  // 而删除全部数据是隐私承诺的唯一入口，漂移就意味着永远删不掉。
  const deleteConfirmToken = useSettingsStore((state) => state.deleteConfirmToken);

  async function deleteAll(): Promise<void> {
    if (!isCurrent() || !deleteConfirmToken || token !== deleteConfirmToken || busy) return;
    setBusy(true);
    setError(null);
    try {
      await ipc.privacyDeleteAll({ token, scope: "all" });
      // 删除事件先于成功回包，Providers 已按新世代重建并刷新设置。
      // 这里只允许不含旧业务内容的成功提示，不由旧组件继续写新世代状态。
      useUiStore.getState().showToast("已删除本机保存的全部数据。");
    } catch (caught) {
      if (!isCurrent()) return;
      setError(errorMessage(caught));
    } finally {
      if (isCurrent()) setBusy(false);
    }
  }

  function statusOf(id: (typeof CONSENT_ORDER)[number]): string {
    const state = consents[id];
    if (!state) return id === "sensitive_health" ? "首次记录时会请求" : "尚未请求";
    return state.granted ? "已同意" : "未同意";
  }

  return (
    <div className="space-y-4">
      <Card className="overflow-hidden p-0">
        <div className="flex items-baseline justify-between border-b border-line bg-sunken/60 px-5 py-3.5">
          <div className="flex items-baseline gap-2.5">
            <span className="font-mono text-[11px] font-semibold text-action">01</span>
            <h2 className="t-h2 text-ink">导出本机数据</h2>
          </div>
          <span className="font-mono text-[10px] tracking-[0.14em] text-ink-3 uppercase">LOCAL EXPORT</span>
        </div>
        <div className="p-5">
        <p className="t-caption text-ink-2">
          文件只写到本机；内容包含任务、步骤与记录。
        </p>
        <div className="mt-3 flex flex-wrap items-center gap-3">
          <Segmented
            label="导出格式"
            options={[
              { value: "json", label: "JSON" },
              { value: "markdown", label: "Markdown" },
            ]}
            value={format}
            disabled={busy}
            onChange={setFormat}
          />
          <Button variant="primary" disabled={busy} onClick={() => void exportData()}>
            导出到本机
          </Button>
        </div>
        <div className="mt-3">
          <Toggle
            label="包含原始文字"
            description="默认只导出整理后的步骤；打开后会包含你写下的原文。"
            checked={includeSensitive}
            onCheckedChange={setIncludeSensitive}
          />
        </div>
        {result ? (
          <div className="mt-3 rounded-control border border-line bg-sunken p-3">
            <p className="t-caption break-all text-ink">{result.path}</p>
            <p className="num t-micro mt-1 text-ink-3">
              {bytesLabel(result.bytes)} · {result.includesSensitive ? "含原文" : "不含原文"}
            </p>
          </div>
        ) : null}
        </div>
      </Card>

      <Card className="overflow-hidden p-0">
        <div className="flex items-baseline justify-between border-b border-line bg-sunken/60 px-5 py-3.5">
          <div className="flex items-baseline gap-2.5">
            <span className="font-mono text-[11px] font-semibold text-action">02</span>
            <h2 className="t-h2 text-ink">授权矩阵</h2>
          </div>
          <span className="font-mono text-[10px] tracking-[0.14em] text-ink-3 uppercase">CONSENT MATRIX</span>
        </div>
        <div className="p-5">
        <p className="t-caption text-ink-2">每一项都可以单独撤回；撤回不影响基础功能。</p>
        <ul className="mt-2 divide-y divide-line">
          {CONSENT_ORDER.map((id) => (
            <li key={id} className="flex items-center justify-between gap-3 py-3">
              <div className="min-w-0">
                <p className="t-body-strong truncate text-ink">{CONSENT_NAME[id]}</p>
                <p className="t-micro text-ink-3">{statusOf(id)}</p>
              </div>
              <Button variant="secondary" size="sm" onClick={() => openConsent(id)}>
                查看
              </Button>
            </li>
          ))}
        </ul>
        </div>
      </Card>

      <Card className="overflow-hidden p-0">
        <div className="flex items-baseline justify-between border-b border-line bg-sunken/60 px-5 py-3.5">
          <div className="flex items-baseline gap-2.5">
            <span className="font-mono text-[11px] font-semibold text-action">03</span>
            <h2 className="t-h2 text-ink">清除全部数据</h2>
          </div>
          <span className="font-mono text-[10px] tracking-[0.14em] text-ink-3 uppercase">WIPE LOCAL</span>
        </div>
        <div className="p-5">
        <p className="t-caption text-ink-2">
          删除本机全部任务、步骤、记录与设置。删除后无法恢复。
        </p>
        <div className="mt-3">
          <Button variant="secondary" onClick={() => setDeleteOpen(true)}>
            <Trash2 size={15} aria-hidden />
            删除全部数据
          </Button>
        </div>
        </div>
      </Card>

      <div className="space-y-2 px-1">
        <PrivacyNotice />
        <p className="t-caption text-ink-3">{DISCLAIMER_COPY}</p>
      </div>

      {error ? (
        <p role="alert" className="t-caption text-ink">
          {error}
        </p>
      ) : null}

      <Dialog open={deleteOpen} onOpenChange={setDeleteOpen}>
        <DialogContent
          label="删除本机全部数据？"
          description="任务、步骤、记录、计划与设置都会删除，无法撤销。"
        >
          <Field
            label={`输入 ${deleteConfirmToken ?? "—"} 确认`}
            htmlFor="delete-token"
            hint="区分大小写。"
          >
            <TextInput
              id="delete-token"
              value={token}
              autoComplete="off"
              aria-label={`输入 ${deleteConfirmToken ?? "—"} 确认`}
              placeholder={deleteConfirmToken ?? ""}
              onChange={(event) => setToken(event.target.value)}
            />
          </Field>
          <div className="mt-4 flex items-center justify-end gap-2">
            <Button variant="secondary" onClick={() => setDeleteOpen(false)} disabled={busy}>
              取消
            </Button>
            <Button
              variant="ink"
              disabled={busy || !deleteConfirmToken || token !== deleteConfirmToken}
              onClick={() => void deleteAll()}
            >
              永久删除
            </Button>
          </div>
        </DialogContent>
      </Dialog>

      <p className="sr-only" aria-live="polite">
        {result ? "导出完成。" : ""}
      </p>
    </div>
  );
}

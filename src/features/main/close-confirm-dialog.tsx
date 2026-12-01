import { useState } from "react";

import { Button } from "../../components/ui/button";
import { Dialog, DialogContent } from "../../components/ui/dialog";
import { errorMessage } from "../../lib/errors";
import { EVENTS, useAppEvent } from "../../lib/events";
import { ipc } from "../../lib/ipc";
import { trayCopy } from "../../lib/tray-copy";
import { useUiStore } from "../../store/ui.store";

/**
 * 关闭主窗时的应用内确认框。
 *
 * 事件由 Rust 在 `CloseRequested` 且 `closeBehavior = ask` 时窗口定向发送，
 * 不经 EventBus；取消（X / Esc）只关闭弹窗，不调用任何命令，主窗保持打开。
 */
export function CloseConfirmDialog() {
  const [open, setOpen] = useState(false);
  const [remember, setRemember] = useState(true);
  const copy = trayCopy();

  useAppEvent(EVENTS.closeRequested, () => {
    // 每次打开都重置为勾选：上一次取消不应该改写下一次的默认值。
    setRemember(true);
    setOpen(true);
  });

  async function act(action: "minimize_to_tray" | "quit"): Promise<void> {
    setOpen(false);
    try {
      await ipc.windowCloseAction(action, remember);
    } catch (caught) {
      useUiStore.getState().showToast(errorMessage(caught));
    }
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) setOpen(false);
      }}
    >
      <DialogContent
        label="关闭主窗口后要做什么？"
        description={copy.dialogDescription}
        className="max-w-[36rem]"
      >
        <div className="space-y-5">
          <label className="flex cursor-pointer items-start gap-3 t-caption text-ink-2">
            <input
              type="checkbox"
              className="mt-0.5 h-4 w-4 accent-[var(--action)]"
              checked={remember}
              onChange={(event) => setRemember(event.target.checked)}
            />
            <span>
              记住我的选择
              <span className="mt-0.5 block t-micro text-ink-3">
                之后可以随时在设置里修改。
              </span>
            </span>
          </label>
          <div className="flex justify-end gap-2">
            <Button variant="secondary" onClick={() => void act("quit")}>
              退出程序
            </Button>
            <Button variant="primary" onClick={() => void act("minimize_to_tray")}>
              {copy.minimizeAction}
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}

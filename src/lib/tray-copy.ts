/**
 * 平台差异化托盘 / 菜单栏文案（单一来源）。
 *
 * 文案与 `02-design/tech-design.md` §7.1/§7.2 逐字一致。
 * 不新增 locales 键：设置页现有文案本就是硬编码，只加字典不接线会制造
 * 「看似 i18n、实际不生效」的假象。
 */
export type TrayPlatform = "macos" | "windows" | "other";

export interface TrayCopy {
  /** 图标所在位置（设置页补充说明用）。 */
  location: string;
  /** 设置页选项文案。 */
  minimizeOption: string;
  /** 关闭确认框主按钮文案。 */
  minimizeAction: string;
  /** 设置分区说明。 */
  settingsDescription: string;
  /** 关闭确认框说明。 */
  dialogDescription: string;
}

export const TRAY_COPY: Record<TrayPlatform, TrayCopy> = {
  macos: {
    location: "菜单栏（屏幕顶部右侧）",
    minimizeOption: "收进菜单栏",
    minimizeAction: "收进菜单栏",
    settingsDescription: "收进菜单栏后，可在屏幕顶部右侧找到图标并重新打开。",
    dialogDescription:
      "选择「收进菜单栏」后，可在屏幕顶部右侧找到图标并重新打开；选择「退出程序」会结束本次使用。",
  },
  windows: {
    location: "系统托盘（任务栏右下角）",
    minimizeOption: "收进托盘",
    minimizeAction: "收进系统托盘",
    settingsDescription: "收进系统托盘后，可在任务栏右下角找到图标并重新打开。",
    dialogDescription:
      "选择「收进系统托盘」后，可在任务栏右下角找到图标并重新打开；选择「退出程序」会结束本次使用。",
  },
  other: {
    location: "系统托盘",
    minimizeOption: "收进托盘",
    minimizeAction: "收进托盘",
    settingsDescription: "收进托盘后，可在系统托盘区域找到图标并重新打开。",
    dialogDescription:
      "选择「收进托盘」后，可在系统托盘区域找到图标并重新打开；选择「退出程序」会结束本次使用。",
  },
};

/** 用 userAgent 判定平台；不认识的一律走通用兜底文案。 */
export function platformFromUserAgent(ua: string): TrayPlatform {
  if (/Macintosh|Mac OS X/.test(ua)) return "macos";
  if (/Windows/.test(ua)) return "windows";
  return "other";
}

export function trayCopy(): TrayCopy {
  const ua = typeof navigator === "undefined" ? "" : navigator.userAgent;
  return TRAY_COPY[platformFromUserAgent(ua)];
}

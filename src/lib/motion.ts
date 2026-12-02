import type { Transition } from "motion/react";

/**
 * Apple HIG 弹簧物理预设：
 * - SPRING_UI：临界阻尼（无回弹），用于导航切换、分段控件、弹窗与视图过渡。
 * - SPRING_SNAPPY：更紧凑的临界阻尼，用于开关、微交互与快速状态切换。
 * - SPRING_BOUNCY：轻微欠阻尼（0.2 bounce），仅用于有动量感或喜悦反馈的元素（如 Toast、完成徽章）。
 */
export const SPRING_UI: Transition = {
  type: "spring",
  bounce: 0,
  duration: 0.34,
};

export const SPRING_SNAPPY: Transition = {
  type: "spring",
  bounce: 0,
  duration: 0.24,
};

export const SPRING_BOUNCY: Transition = {
  type: "spring",
  bounce: 0.2,
  duration: 0.38,
};

export const EASE_APPLE = [0.2, 0.8, 0.2, 1] as const;

export const TAP_SCALE = { scale: 0.975 };

export const TAP_TRANSITION: Transition = {
  duration: 0.08,
  ease: "easeOut",
};

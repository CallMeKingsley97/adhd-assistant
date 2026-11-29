//! 全屏应用检测：别的应用占满屏幕时，悬浮条让位。
//!
//! 只做一件事，且**任何失败都按「没有全屏」处理**——技术方案 3.7 的要求是
//! 「检测失败 → 不隐藏（宁可见不误藏）」：误藏会让用户以为应用坏了，比多露
//! 一次悬浮条严重得多。
//!
//! 隐私注意：本模块只读窗口的 layer / 边界 / 所属进程，**不读窗口标题或应用
//! 名称**。macOS 10.15 起这些字段才需要「屏幕录制」权限，因此本功能不需要
//! 任何系统授权，也不会触发授权弹窗。

/// 当前是否有应用占满整块显示器。
///
/// `Err` 只表示「枚举窗口失败」，调用方应把它当成 `false` 处理。
pub fn is_fullscreen_app_active() -> Result<bool, String> {
    imp::detect()
}

/// 一个矩形（全局屏幕坐标，单位是逻辑点而不是像素）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScreenRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// 判定「这个窗口盖满了这块屏幕」的容差（点）。
///
/// 取 2 点：容得下窗口阴影与亚像素取整；而「最大化」窗口至少比全屏矮一条
/// 菜单栏（20+ 点），不会被误判成全屏。
pub(crate) const COVER_TOLERANCE: f64 = 2.0;

impl ScreenRect {
    /// 是否盖满 `screen`：原点对齐，且宽高都不小于屏幕（减去容差）。
    pub(crate) fn covers(&self, screen: &ScreenRect) -> bool {
        (self.x - screen.x).abs() <= COVER_TOLERANCE
            && (self.y - screen.y).abs() <= COVER_TOLERANCE
            && self.width >= screen.width - COVER_TOLERANCE
            && self.height >= screen.height - COVER_TOLERANCE
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::number::CFNumber;
    use core_foundation::string::{CFString, CFStringRef};
    use core_graphics::display::CGDisplay;
    use core_graphics::window::{
        copy_window_info, kCGWindowBounds, kCGWindowLayer, kCGWindowListExcludeDesktopElements,
        kCGWindowListOptionOnScreenOnly, kCGWindowOwnerPID, kCGNullWindowID,
    };

    use super::ScreenRect;

    /// 取出 CoreGraphics 的键常量（`extern static`，读取本身是 unsafe）。
    ///
    /// 这些 `CFStringRef` 由框架在进程生命周期内持有，取一次即可长期复用。
    fn window_key(key: CFStringRef) -> *const std::ffi::c_void {
        debug_assert!(!key.is_null());
        key as *const std::ffi::c_void
    }

    pub fn detect() -> Result<bool, String> {
        let windows = copy_window_info(
            kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements,
            kCGNullWindowID,
        )
        .ok_or_else(|| "coregraphics.window_list_unavailable".to_string())?;

        let screens = active_screens()?;
        if screens.is_empty() {
            return Ok(false);
        }

        // 自己家的窗口不参与：捕获条与悬浮条本来就该一直存在。
        let own_pid = f64::from(std::process::id());

        for item in windows.iter() {
            let ptr = *item;
            // 单项解析失败只跳过这一项，不中断整体判断。
            let Some(dict) = as_dict(ptr) else {
                continue;
            };
            // 只认普通应用窗口：菜单栏、Dock、桌面挂在更高的 layer 上。
            if number_for(&dict, window_key(unsafe { kCGWindowLayer })) != Some(0.0) {
                continue;
            }
            if number_for(&dict, window_key(unsafe { kCGWindowOwnerPID })) == Some(own_pid) {
                continue;
            }
            let Some(rect) = window_rect(&dict) else {
                continue;
            };
            if screens.iter().any(|screen| rect.covers(screen)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 所有活动显示器的完整矩形。
    fn active_screens() -> Result<Vec<ScreenRect>, String> {
        let ids =
            CGDisplay::active_displays().map_err(|e| format!("coregraphics.displays: {e}"))?;
        Ok(ids
            .into_iter()
            .map(|id| CGDisplay::new(id).bounds())
            .map(|b| ScreenRect {
                x: b.origin.x,
                y: b.origin.y,
                width: b.size.width,
                height: b.size.height,
            })
            .collect())
    }

    /// 把一个裸 CF 指针当作 `CFDictionary` 借用（不接管所有权）。
    fn as_dict(ptr: *const std::ffi::c_void) -> Option<CFDictionary> {
        if ptr.is_null() {
            return None;
        }
        unsafe { CFType::wrap_under_get_rule(ptr) }
            .downcast::<CFDictionary>()
    }

    /// 读某个 CFString 键的数值；缺键或类型不符返回 `None`。
    fn number_for(dict: &CFDictionary, key: *const std::ffi::c_void) -> Option<f64> {
        let ptr = *dict.find(key)?;
        if ptr.is_null() {
            return None;
        }
        unsafe { CFType::wrap_under_get_rule(ptr) }
            .downcast::<CFNumber>()?
            .to_f64()
    }

    /// `kCGWindowBounds` 的值本身是 `{X, Y, Width, Height}` 字典，键为 CFString。
    fn window_rect(dict: &CFDictionary) -> Option<ScreenRect> {
        let bounds = as_dict(*dict.find(window_key(unsafe { kCGWindowBounds }))?)?;
        let read = |name: &'static str| {
            let key = CFString::from_static_string(name);
            number_for(&bounds, key.as_CFTypeRef() as *const std::ffi::c_void)
        };
        Some(ScreenRect {
            x: read("X")?,
            y: read("Y")?,
            width: read("Width")?,
            height: read("Height")?,
        })
    }

    #[cfg(test)]
    mod probe {
        use super::*;

        /// 桌面窗口必须能真的解析出矩形。
        ///
        /// 键名或类型一旦读错，`window_rect` 会恒返回 `None`，`detect()` 就永远
        /// 返回 `false`——这种「静默失效」普通单测发现不了，只能真去枚举桌面。
        #[test]
        #[ignore = "needs a graphical session"]
        fn window_bounds_parse_to_real_rects() {
            let windows = copy_window_info(
                kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements,
                kCGNullWindowID,
            )
            .expect("应当能枚举窗口");
            let rects: Vec<ScreenRect> = windows
                .iter()
                .filter_map(|item| as_dict(*item))
                .filter_map(|d| window_rect(&d))
                .collect();
            assert!(
                !rects.is_empty(),
                "一个窗口矩形都解析不出来，检测必然静默失效"
            );
            println!(
                "parsed {} rects; screens: {:?}; first window: {:?}",
                rects.len(),
                active_screens(),
                rects.first()
            );
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    /// Windows 的全屏独占检测留到 M1 前完成。
    ///
    /// 技术方案风险表第 7 条明确要求「先用 10 款常见游戏/播放器做真机兼容
    /// 矩阵」再接入，未验证前不写未经真机验证的 FFI。返回 `false` 即「不隐藏」，
    /// 与失败策略一致：宁可多露一次悬浮条，也不要在普通窗口上误藏。
    pub fn detect() -> Result<bool, String> {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::ScreenRect;

    fn screen() -> ScreenRect {
        ScreenRect {
            x: 0.0,
            y: 0.0,
            width: 1512.0,
            height: 982.0,
        }
    }

    #[test]
    fn exact_fit_covers_full_screen() {
        assert!(screen().covers(&screen()));
    }

    #[test]
    fn slightly_oversized_or_offset_within_tolerance_covers() {
        let win = ScreenRect {
            x: 1.0,
            y: -1.5,
            width: 1514.0,
            height: 984.0,
        };
        assert!(win.covers(&screen()), "阴影与取整误差不该影响判定");
    }

    #[test]
    fn maximized_window_below_menu_bar_is_not_fullscreen() {
        // 最大化窗口让出菜单栏，是 macOS 上最常见的情形
        let win = ScreenRect {
            x: 0.0,
            y: 25.0,
            width: 1512.0,
            height: 957.0,
        };
        assert!(!win.covers(&screen()));
    }

    #[test]
    fn offset_window_on_second_display_is_compared_against_its_own_screen() {
        let second = ScreenRect {
            x: 1512.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let win = ScreenRect {
            x: 1512.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        assert!(win.covers(&second), "副屏全屏必须按副屏自己的矩形比对");
        assert!(!win.covers(&screen()), "副屏全屏不该被当成主屏全屏");
    }

    #[test]
    fn smaller_window_does_not_cover() {
        let win = ScreenRect {
            x: 100.0,
            y: 100.0,
            width: 640.0,
            height: 480.0,
        };
        assert!(!win.covers(&screen()));
    }

    /// 真实环境验证（需要图形会话，CI 里没有，故忽略）：
    /// `cargo test -p adhd-ai-assistant -- --ignored --nocapture`
    ///
    /// 手动确认方法：先在普通窗口下跑一次（应为 `false`），再把任意应用切到
    /// 全屏跑一次（应为 `true`）。
    #[test]
    #[ignore = "needs a graphical session with real windows"]
    fn detect_reports_actual_environment() {
        let active = super::is_fullscreen_app_active().expect("窗口枚举不该失败");
        println!("fullscreen_app_active = {active}");
    }
}


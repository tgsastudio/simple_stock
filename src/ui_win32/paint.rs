use super::*;
use crate::win32_util::LIGHT_SURFACE;

#[derive(Clone, Copy)]
pub(super) struct ListBounds {
    top: i32,
    bottom: i32,
}

pub(super) struct StockCardSlot<'a> {
    item: &'a StockItem,
    quote: Option<&'a QuoteData>,
    idx: usize,
    nth: usize,
    card_r: RECT,
    allow_drag: bool,
}

struct StockCardLayout {
    card_r: RECT,
    lx: i32,
    right_pad: i32,
    row1_top: i32,
    row1_h: i32,
    row2_top: i32,
    row2_bot: i32,
    bounds: ListBounds,
}

struct PnlTextInput {
    market: Market,
    profit: f64,
    pct: f64,
    pnl_text_avail: i32,
    is_loss_alert: bool,
}

#[derive(Clone, Copy)]
pub(super) struct WellPalette {
    pub(super) bg: u32,
    pub(super) hover: u32,
    pub(super) border: u32,
    pub(super) line: u32,
}

struct IndicesBarCtx<'a> {
    market: Market,
    specs: &'a [crate::config::MarketIndexSpec],
    palette: WellPalette,
}

fn market_filter_dot_color(
    dark: bool,
    f: MarketFilter,
    tw_is_open: bool,
    us_phase: MarketPhase,
) -> Option<u32> {
    let open_dot_col = if dark {
        rgb(52, 211, 130)
    } else {
        rgb(22, 163, 74)
    };
    let ext_dot_col = if dark {
        rgb(250, 204, 21)
    } else {
        rgb(202, 138, 4)
    };
    match f {
        MarketFilter::TwOnly if tw_is_open => Some(open_dot_col),
        MarketFilter::UsOnly if us_phase == MarketPhase::Open => Some(open_dot_col),
        MarketFilter::UsOnly if us_phase == MarketPhase::Extended => Some(ext_dot_col),
        _ => None,
    }
}

pub(super) fn pin_button_colors(dark: bool, pinned: bool) -> (u32, u32, u32, u32) {
    match (dark, pinned) {
        (true, true) => (
            rgb(132, 88, 18),
            rgb(156, 106, 24),
            rgb(235, 178, 52),
            rgb(255, 240, 180),
        ),
        (true, false) => (
            rgb(28, 34, 46),
            rgb(46, 44, 36),
            rgb(78, 66, 40),
            rgb(172, 148, 96),
        ),
        (false, true) => (
            rgb(254, 226, 146),
            rgb(252, 214, 118),
            rgb(217, 152, 24),
            rgb(138, 78, 8),
        ),
        (false, false) => (
            rgb(254, 245, 220),
            rgb(252, 236, 194),
            rgb(224, 190, 110),
            rgb(162, 104, 18),
        ),
    }
}

fn indices_toggle_colors(dark: bool, is_on: bool) -> (u32, u32, u32, u32) {
    match (dark, is_on) {
        (true, true) => (
            rgb(166, 176, 194),
            rgb(64, 96, 138),
            rgb(86, 122, 168),
            rgb(222, 232, 246),
        ),
        (true, false) => (
            rgb(115, 124, 140),
            rgb(40, 48, 62),
            rgb(62, 72, 90),
            rgb(136, 146, 164),
        ),
        (false, true) => (
            rgb(71, 85, 105),
            rgb(148, 176, 214),
            rgb(116, 148, 192),
            rgb(255, 255, 255),
        ),
        (false, false) => (
            LIGHT_SURFACE.text_muted,
            rgb(186, 198, 214),
            rgb(158, 172, 192),
            rgb(255, 255, 255),
        ),
    }
}

pub(super) fn main_light_bg() -> u32 {
    LIGHT_SURFACE.bg
}

pub(super) fn well_palette(dark: bool) -> WellPalette {
    if dark {
        WellPalette {
            bg: rgb(13, 17, 24),
            hover: rgb(22, 28, 39),
            border: rgb(38, 48, 64),
            line: rgb(32, 40, 54),
        }
    } else {
        WellPalette {
            bg: LIGHT_SURFACE.well_bg,
            hover: LIGHT_SURFACE.well_hover,
            border: LIGHT_SURFACE.well_border,
            line: LIGHT_SURFACE.well_line,
        }
    }
}

fn format_index_standard_change(
    q: &QuoteData,
    text_muted: u32,
    price_col: u32,
) -> (String, String, u32) {
    if q.change.abs() < 1e-6 {
        return ("0.00 (0.00%)".to_string(), "0.00%".to_string(), text_muted);
    }
    let pct = norm_zero_pct(q.change_percent);
    let pct_sign = crate::win32_util::price_change_sign(pct);
    let chg_sign = crate::win32_util::price_change_sign(q.change);
    let arrow = if chg_sign == "+" { "▲ " } else { "▼ " };
    (
        format!(
            "{arrow}{chg_sign}{} ({pct_sign}{pct:.2}%)",
            format_number(q.change, 2)
        ),
        format!("{arrow}{pct_sign}{pct:.2}%"),
        price_col,
    )
}

fn format_index_compact_value(
    q: &QuoteData,
    text_muted: u32,
    price_col: u32,
) -> (String, String, u32) {
    let col = if q.change.abs() < 1e-6 {
        text_muted
    } else {
        price_col
    };
    let pct = norm_zero_pct(q.change_percent);
    let pct_sign = crate::win32_util::price_change_sign(pct);
    let pct_only = format!("{pct_sign}{pct:.2}%");
    let full_val = if q.price.is_finite() {
        format!("{} {pct_only}", format_number(q.price, 0))
    } else {
        pct_only.clone()
    };
    (full_val, pct_only, col)
}

unsafe fn draw_well_lines(mem_dc: HDC, line_col: u32, segments: &[(i32, i32, i32, i32)]) {
    if segments.is_empty() {
        return;
    }
    unsafe {
        let line_pen = CreatePen(PS_SOLID, 1, line_col);
        let old_p = SelectObject(mem_dc, line_pen as _);
        for &(x1, y1, x2, y2) in segments {
            MoveToEx(mem_dc, x1, y1, ptr::null_mut());
            LineTo(mem_dc, x2, y2);
        }
        SelectObject(mem_dc, old_p);
        DeleteObject(line_pen as _);
    }
}

fn loss_alert_pill_colors(dark: bool, loss_is_green: bool) -> (u32, u32, u32) {
    match (dark, loss_is_green) {
        (true, true) => (rgb(18, 86, 54), rgb(52, 211, 130), rgb(220, 255, 236)),
        (true, false) => (rgb(132, 34, 34), rgb(240, 82, 82), rgb(255, 234, 226)),
        (false, true) => (rgb(220, 252, 231), rgb(22, 163, 74), rgb(15, 110, 50)),
        (false, false) => (rgb(254, 226, 222), rgb(220, 68, 55), rgb(185, 28, 28)),
    }
}

fn format_pnl_variant(
    lang: Lang,
    amt: &str,
    p_sign: &str,
    disp_pct: f64,
    is_loss_alert: bool,
    with_label: bool,
) -> String {
    let alert_prefix = if is_loss_alert { "⚠ " } else { "" };
    let label_prefix = if with_label {
        format!("{} ", lang.label_pnl())
    } else {
        String::new()
    };
    format!("{alert_prefix}{label_prefix}{p_sign}{amt} ({p_sign}{disp_pct:.2}%)")
}

/// 選擇總收益摘要列的三階顯示文字：
/// 1. 完整千分位數字 + 標籤
/// 2. 精簡金額（萬/億/K/M）+ 標籤
/// 3. 極窄寬度下省略左側標籤，保留幣別、精簡金額與報酬率不被截斷
pub(super) fn select_summary_bar_text(
    dc: HDC,
    fonts: &FontSet,
    lang: Lang,
    market: Market,
    profit: f64,
    pct: f64,
    avail_w: i32,
) -> String {
    let (cur_code, dec) = match market {
        Market::Tw => ("TWD", 0),
        Market::Us => ("USD", 2),
    };
    let pct = norm_zero_pct(pct);
    let sign = crate::win32_util::price_change_sign(profit);
    let fits = |s: &str| {
        measure_text_width_gdi(dc, s, fonts.small) <= avail_w
            || measure_text_width_gdi(dc, s, fonts.xs) <= avail_w
    };

    let full_txt = format!(
        "{}  |  {cur_code} {sign}{} ({sign}{pct:.2}%)",
        lang.label_total_pnl(),
        format_number(profit, dec)
    );
    if fits(&full_txt) {
        return full_txt;
    }

    let compact_amt = format_compact_amount(profit, lang);
    let compact_labeled = format!(
        "{}  |  {cur_code} {sign}{compact_amt} ({sign}{pct:.2}%)",
        lang.label_total_pnl()
    );
    if fits(&compact_labeled) {
        return compact_labeled;
    }

    format!("{cur_code} {sign}{compact_amt} ({sign}{pct:.2}%)")
}

impl AppState {
    /// 雙緩衝 GDI 畫面主繪製函式（配色與間距精準對齊原 egui 介面）
    pub(super) fn paint(&mut self) {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(self.hwnd, &mut ps);
            if hdc.is_null() {
                return;
            }

            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut rc);
            let width = (rc.right - rc.left).max(1);
            let height = (rc.bottom - rc.top).max(1);

            self.backbuf.ensure(hdc, width, height);
            let mem_dc = self.backbuf.dc();
            if mem_dc.is_null() {
                EndPaint(self.hwnd, &ps);
                return;
            }
            SetBkMode(mem_dc, TRANSPARENT as i32);

            // 沿用既有命中清單容量，於繪製結束後一次寫回
            let mut hits = std::mem::take(&mut self.hits);
            hits.clear();

            // 視覺調色盤（精準對齊原 egui 深/淺色風格）
            let dark = self.config.dark_mode;
            let bg_col = if dark {
                rgb(18, 22, 30)
            } else {
                main_light_bg()
            };
            let card_col = if dark {
                rgb(28, 33, 44)
            } else {
                LIGHT_SURFACE.card_bg
            };
            let card_hover = if dark {
                rgb(34, 41, 55)
            } else {
                LIGHT_SURFACE.card_hover
            };
            let card_border = if dark {
                rgb(42, 50, 66)
            } else {
                LIGHT_SURFACE.card_border
            };
            let divider_col = if dark {
                rgb(36, 43, 56)
            } else {
                LIGHT_SURFACE.divider
            };
            let text_primary = if dark {
                rgb(236, 241, 249)
            } else {
                rgb(24, 28, 36)
            };
            let text_muted = if dark {
                rgb(140, 150, 168)
            } else {
                LIGHT_SURFACE.text_muted
            };
            let pill_active = if dark {
                rgb(43, 76, 126)
            } else {
                LIGHT_SURFACE.pill_active
            };
            let pill_hover = if dark {
                rgb(42, 51, 68)
            } else {
                LIGHT_SURFACE.pill_hover
            };
            let pill_idle = if dark {
                rgb(28, 34, 46)
            } else {
                LIGHT_SURFACE.pill_idle
            };
            let tw_badge_bg = if dark {
                rgb(26, 49, 82)
            } else {
                rgb(219, 234, 254)
            };
            let tw_badge_fg = if dark {
                rgb(96, 165, 250)
            } else {
                rgb(37, 99, 235)
            };
            let us_badge_bg = if dark {
                rgb(49, 36, 86)
            } else {
                rgb(237, 233, 254)
            };
            let us_badge_fg = if dark {
                rgb(192, 132, 252)
            } else {
                rgb(124, 58, 237)
            };
            let accent_blue = rgb(90, 160, 255);

            let ctx = PaintCtx {
                mem_dc,
                width,
                height,
                dark,
                bg_col,
                card_col,
                card_hover,
                card_border,
                divider_col,
                text_primary,
                text_muted,
                pill_active,
                pill_hover,
                pill_idle,
                tw_badge_bg,
                tw_badge_fg,
                us_badge_bg,
                us_badge_fg,
                accent_blue,
                pad: self.sc(10),
                mode: self.config.view_mode,
                is_compact: self.config.view_mode != ViewMode::Standard,
                lang: self.lang(),
                hover_target: self.hover_target,
            };

            let bg_brush = CreateSolidBrush(bg_col);
            FillRect(mem_dc, &rc, bg_brush);
            DeleteObject(bg_brush as _);

            let mut y = self.sc(8);

            let now_utc = Utc::now();
            let tw_is_open = self
                .market_periods
                .phase_for(Market::Tw, false, now_utc)
                .is_open();
            let us_phase =
                self.market_periods
                    .phase_for(Market::Us, self.config.include_us_extended, now_utc);

            // 1. 頂部工具列
            y = self.paint_toolbar(&ctx, y, tw_is_open, us_phase, &mut hits);

            // 2. 分頁篩選（含匯率換算入口列／總收益摘要列）
            y = self.paint_filter_tabs(&ctx, y, tw_is_open, us_phase, &mut hits);

            // 3. 自選股／匯率捲動清單卡片（帶裁切區域與細緻捲軸）
            let bottom_bar_h = if should_show_bottom_bar(
                ctx.mode,
                self.last_error.is_some(),
                self.config.skip_save_on_unbacked,
            ) {
                self.sc(24)
            } else {
                0
            };
            self.paint_list_area(&ctx, y, bottom_bar_h, &mut hits);

            // 5. 底部狀態列
            self.paint_status_bar(&ctx, bottom_bar_h, &mut hits);

            self.hits = hits;

            BitBlt(hdc, 0, 0, width, height, mem_dc, 0, 0, SRCCOPY);
            EndPaint(self.hwnd, &ps);
        }
    }

    // ----------------------------------------------------------------
    // 1. 頂部工具列（響應式防重疊排版 + 懸停高亮）
    // ----------------------------------------------------------------
    /// 繪製頂部工具列、標題與 TW / US 盤中指示燈，回傳更新後的 y 游標
    pub(super) fn paint_toolbar(
        &self,
        ctx: &PaintCtx,
        y: i32,
        tw_is_open: bool,
        us_phase: MarketPhase,
        hits: &mut Vec<HitRect>,
    ) -> i32 {
        unsafe {
            let top_h = self.sc(24);
            // 先加入標題區（浮動模式拖曳區）於底層，確保右側按鈕永遠優先命中不被遮擋
            let title_r = RECT {
                left: ctx.pad,
                top: y,
                right: ctx.width - ctx.pad,
                bottom: y + top_h,
            };
            hits.push(HitRect {
                rect: title_r,
                target: HitTarget::DragTitle,
            });

            let rx = self.paint_toolbar_buttons(ctx, y, top_h, hits);
            let title_right = (rx - self.sc(4)).max(ctx.pad);
            self.paint_toolbar_title_and_status(ctx, y, top_h, title_right, tw_is_open, us_phase);

            let mut y = y + top_h + self.sc(6);
            draw_hline(ctx.mem_dc, ctx.pad, ctx.width - ctx.pad, y, ctx.divider_col);
            y += self.sc(6);
            y
        }
    }

    /// 繪製工具列右側按鈕與模式切換膠囊，並依由右至左順序加入命中區，回傳剩餘右界 `rx`
    fn paint_toolbar_buttons(
        &self,
        ctx: &PaintCtx,
        y: i32,
        top_h: i32,
        hits: &mut Vec<HitRect>,
    ) -> i32 {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let width = ctx.width;
            let pad = ctx.pad;
            let dark = ctx.dark;
            let mode = ctx.mode;
            let is_compact = ctx.is_compact;
            let lang = ctx.lang;
            let hover_target = ctx.hover_target;
            let card_border = ctx.card_border;
            let text_primary = ctx.text_primary;
            let text_muted = ctx.text_muted;
            let pill_active = ctx.pill_active;
            let pill_hover = ctx.pill_hover;
            let pill_idle = ctx.pill_idle;

            let mut rx = width - pad;
            let rad5 = self.sc(5);
            let gap4 = self.sc(4);
            let small_font = self.fonts.small;

            let push_btn = |rx: &mut i32,
                            text: &str,
                            btn_w: i32,
                            active: bool,
                            fg: u32,
                            target: HitTarget,
                            hits: &mut Vec<HitRect>| {
                let bx = *rx - btn_w;
                let r = RECT {
                    left: bx,
                    top: y,
                    right: *rx,
                    bottom: y + top_h,
                };
                let is_hov = hover_target == Some(target);
                let fill = if active {
                    pill_active
                } else if is_hov {
                    pill_hover
                } else {
                    pill_idle
                };
                draw_round_box(
                    mem_dc,
                    &r,
                    fill,
                    if active || is_hov { card_border } else { fill },
                    rad5,
                );
                draw_text(
                    mem_dc,
                    text,
                    &r,
                    small_font,
                    if active || is_hov { text_primary } else { fg },
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                );
                hits.push(HitRect { rect: r, target });
                *rx = bx - gap4;
            };

            let push_btn_styled = |rx: &mut i32,
                                   text: &str,
                                   btn_w: i32,
                                   fill_idle: u32,
                                   fill_hov: u32,
                                   border: u32,
                                   fg: u32,
                                   target: HitTarget,
                                   hits: &mut Vec<HitRect>| {
                let bx = *rx - btn_w;
                let r = RECT {
                    left: bx,
                    top: y,
                    right: *rx,
                    bottom: y + top_h,
                };
                let is_hov = hover_target == Some(target);
                let fill = if is_hov { fill_hov } else { fill_idle };
                draw_round_box(mem_dc, &r, fill, border, rad5);
                draw_text(
                    mem_dc,
                    text,
                    &r,
                    small_font,
                    fg,
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                );
                hits.push(HitRect { rect: r, target });
                *rx = bx - gap4;
            };

            let w22 = self.sc(22);
            let w28 = self.sc(28);
            let w34 = self.sc(34);
            let w36 = self.sc(36);

            if mode == ViewMode::FloatingWidget {
                push_btn(
                    &mut rx,
                    "✕",
                    w22,
                    false,
                    text_muted,
                    HitTarget::CloseApp,
                    hits,
                );
            }
            push_btn(
                &mut rx,
                lang.btn_top_settings(),
                self.sc(32),
                false,
                text_muted,
                HitTarget::Settings,
                hits,
            );
            push_btn(
                &mut rx,
                "＋",
                w22,
                false,
                text_primary,
                HitTarget::AddStock,
                hits,
            );
            // 「刷」按鈕：獨立青藍色系（Teal/Cyan）方便辨識（標準與浮動模式皆顯示）
            let (ref_bg, ref_hov, ref_bd, ref_fg) = if dark {
                (
                    rgb(20, 62, 74),
                    rgb(28, 84, 98),
                    rgb(44, 124, 144),
                    rgb(104, 226, 242),
                )
            } else {
                (
                    rgb(212, 244, 248),
                    rgb(186, 236, 244),
                    rgb(110, 198, 212),
                    rgb(12, 112, 138),
                )
            };
            push_btn_styled(
                &mut rx,
                lang.btn_top_refresh(),
                w22,
                ref_bg,
                ref_hov,
                ref_bd,
                ref_fg,
                HitTarget::Refresh,
                hits,
            );
            if !is_compact {
                // 「頂」按鈕：獨立琥珀金黃色系（Amber/Gold），未選中時採低調底色，開啟置頂時更加醒目
                let (pin_bg, pin_hov, pin_bd, pin_fg) =
                    pin_button_colors(dark, self.config.always_on_top);
                push_btn_styled(
                    &mut rx,
                    lang.btn_top_pin(),
                    w28,
                    pin_bg,
                    pin_hov,
                    pin_bd,
                    pin_fg,
                    HitTarget::TogglePin,
                    hits,
                );
            }

            // 模式切換膠囊（標準 / 浮動）
            for m in [ViewMode::FloatingWidget, ViewMode::Standard] {
                let (lbl, btn_w) = match m {
                    ViewMode::Standard => (lang.mode_standard(), w34),
                    ViewMode::FloatingWidget => (lang.mode_floating(), w36),
                };
                push_btn(
                    &mut rx,
                    lbl,
                    btn_w,
                    mode == m,
                    if mode == m { text_primary } else { text_muted },
                    HitTarget::Mode(m),
                    hits,
                );
            }

            rx
        }
    }

    /// 繪製左側標題與 TW / US 盤中指示燈（依 `title_right` 限制寬度避免與右側按鈕重疊）
    fn paint_toolbar_title_and_status(
        &self,
        ctx: &PaintCtx,
        y: i32,
        top_h: i32,
        title_right: i32,
        tw_is_open: bool,
        us_phase: MarketPhase,
    ) {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let pad = ctx.pad;
            let dark = ctx.dark;
            let mode = ctx.mode;
            let text_primary = ctx.text_primary;
            let text_muted = ctx.text_muted;

            // 繪製左側標題文字（所有模式皆完整顯示 Stock TW，自動限制寬度不與右側按鈕重疊）
            let title_draw_r = RECT {
                left: pad,
                top: y,
                right: title_right,
                bottom: y + top_h,
            };
            draw_text(
                mem_dc,
                "Stock TW",
                &title_draw_r,
                self.fonts.title,
                text_primary,
                DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
            );

            let ext_dot_col = if dark {
                rgb(250, 204, 21)
            } else {
                rgb(202, 138, 4)
            };

            // 空間足夠時顯示 TW / US 盤中指示燈
            if mode == ViewMode::Standard && title_right > pad + self.sc(142) {
                let dot_y = y + top_h / 2;
                let mut dx = pad + self.sc(78);
                let dot_r = self.sc(3).max(3);
                let tw_c = if tw_is_open {
                    rgb(52, 211, 130)
                } else {
                    rgb(115, 122, 135)
                };
                draw_dot(mem_dc, dx, dot_y, dot_r, tw_c);
                let tr = RECT {
                    left: dx + self.sc(6),
                    top: y,
                    right: dx + self.sc(30),
                    bottom: y + top_h,
                };
                draw_text(
                    mem_dc,
                    "TW",
                    &tr,
                    self.fonts.small,
                    text_muted,
                    DT_SINGLELINE | DT_VCENTER | DT_LEFT,
                );

                dx += self.sc(32);
                let us_c = match us_phase {
                    MarketPhase::Open => rgb(52, 211, 130),
                    MarketPhase::Extended => ext_dot_col,
                    MarketPhase::Closed => rgb(115, 122, 135),
                };
                draw_dot(mem_dc, dx, dot_y, dot_r, us_c);
                let ur = RECT {
                    left: dx + self.sc(6),
                    top: y,
                    right: dx + self.sc(30),
                    bottom: y + top_h,
                };
                draw_text(
                    mem_dc,
                    "US",
                    &ur,
                    self.fonts.small,
                    text_muted,
                    DT_SINGLELINE | DT_VCENTER | DT_LEFT,
                );
            }
        }
    }

    // ----------------------------------------------------------------
    // 2. 分頁篩選（所有模式皆可切換台股/美股/匯率，樣式照舊）
    // ----------------------------------------------------------------
    /// 繪製台股／美股／匯率篩選分頁，並依目前分頁繪製匯率換算入口列或總收益摘要列，回傳更新後的 y 游標
    pub(super) fn paint_filter_tabs(
        &self,
        ctx: &PaintCtx,
        y: i32,
        tw_is_open: bool,
        us_phase: MarketPhase,
        hits: &mut Vec<HitRect>,
    ) -> i32 {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let bar_h = self.sc(22);
            let mut fx = ctx.pad;
            let base_tab_w = self.sc(if ctx.is_compact { 42 } else { 48 });

            for (f, lbl) in [
                (MarketFilter::TwOnly, ctx.lang.filter_tw()),
                (MarketFilter::UsOnly, ctx.lang.filter_us()),
                (MarketFilter::FxOnly, ctx.lang.filter_fx()),
            ] {
                let dot_col = market_filter_dot_color(ctx.dark, f, tw_is_open, us_phase);
                let tab_w = if dot_col.is_some() {
                    base_tab_w + self.sc(8)
                } else {
                    base_tab_w
                };
                let fr = RECT {
                    left: fx,
                    top: y,
                    right: fx + tab_w,
                    bottom: y + bar_h,
                };
                let active = self.config.market_filter == f;
                let hov = ctx.hover_target == Some(HitTarget::Filter(f));
                let fill = if active {
                    ctx.pill_active
                } else if hov {
                    ctx.pill_hover
                } else {
                    ctx.bg_col
                };
                draw_round_box(
                    mem_dc,
                    &fr,
                    fill,
                    if active { ctx.card_border } else { fill },
                    self.sc(5),
                );
                let txt_r = if let Some(c) = dot_col {
                    let dot_r = self.sc(3).max(2);
                    draw_dot(mem_dc, fr.left + self.sc(9), fr.top + bar_h / 2, dot_r, c);
                    RECT {
                        left: fr.left + self.sc(10),
                        top: fr.top,
                        right: fr.right,
                        bottom: fr.bottom,
                    }
                } else {
                    fr
                };
                draw_text(
                    mem_dc,
                    lbl,
                    &txt_r,
                    self.fonts.small,
                    if active || hov {
                        ctx.text_primary
                    } else {
                        ctx.text_muted
                    },
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                );
                hits.push(HitRect {
                    rect: fr,
                    target: HitTarget::Filter(f),
                });
                fx += tab_w + self.sc(4);
            }

            if self.config.market_filter != MarketFilter::FxOnly {
                self.paint_market_indices_toggle(ctx, y, bar_h, fx + self.sc(4), hits);
            }

            let mut y = y + bar_h + self.sc(6);
            if self.config.market_filter == MarketFilter::FxOnly {
                // 快速換匯計算機入口列（標準模式顯示）
                if !ctx.is_compact {
                    y = self.paint_fx_converter_bar(ctx, y, hits);
                }
                return y;
            }
            if self.config.show_market_indices {
                y = self.paint_market_indices_bar(ctx, y, hits);
            }
            // 總收益摘要列（依目前分頁獨立顯示 TWD 或 USD）
            self.paint_summary_bar(ctx, y)
        }
    }

    fn paint_market_indices_toggle(
        &self,
        ctx: &PaintCtx,
        y: i32,
        bar_h: i32,
        min_left: i32,
        hits: &mut Vec<HitRect>,
    ) {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let sw_w = self.sc(24);
            let sw_h = self.sc(12);
            let lbl = ctx.lang.toggle_market_indices();
            let lbl_w = measure_text_width_gdi(mem_dc, lbl, self.fonts.xs);
            let gap = self.sc(4);
            let right_edge = ctx.width - ctx.pad;
            let sw_right = right_edge - self.sc(3);
            let sw_left = sw_right - sw_w;
            let lbl_right = sw_left - gap;
            let lbl_left = lbl_right - lbl_w;
            let toggle_left = lbl_left - self.sc(3);

            if toggle_left <= min_left {
                return;
            }

            let toggle_r = RECT {
                left: toggle_left,
                top: y,
                right: right_edge,
                bottom: y + bar_h,
            };
            if ctx.hover_target == Some(HitTarget::ToggleMarketIndices) {
                draw_round_box(
                    mem_dc,
                    &toggle_r,
                    ctx.pill_hover,
                    ctx.pill_hover,
                    self.sc(5),
                );
            }

            let is_on = self.config.show_market_indices;
            let (lbl_col, track_bg, track_bd, knob_col) = indices_toggle_colors(ctx.dark, is_on);

            let lbl_r = RECT {
                left: lbl_left,
                top: y,
                right: lbl_right,
                bottom: y + bar_h,
            };
            draw_text(
                mem_dc,
                lbl,
                &lbl_r,
                self.fonts.xs,
                lbl_col,
                DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
            );

            let sw_top = y + (bar_h - sw_h) / 2;
            let sw_r = RECT {
                left: sw_left,
                top: sw_top,
                right: sw_right,
                bottom: sw_top + sw_h,
            };
            draw_round_box(mem_dc, &sw_r, track_bg, track_bd, sw_h);

            let knob_d = (sw_h - self.sc(4)).max(4);
            let inset = ((sw_h - knob_d) / 2).max(1);
            let knob_t = sw_r.top + (sw_h - knob_d) / 2;
            let knob_l = if is_on {
                sw_r.right - inset - knob_d
            } else {
                sw_r.left + inset
            };
            let knob_br = CreateSolidBrush(knob_col);
            let knob_pen = CreatePen(PS_SOLID, 1, knob_col);
            let old_b = SelectObject(mem_dc, knob_br as _);
            let old_p = SelectObject(mem_dc, knob_pen as _);
            Ellipse(mem_dc, knob_l, knob_t, knob_l + knob_d, knob_t + knob_d);
            SelectObject(mem_dc, old_b);
            SelectObject(mem_dc, old_p);
            DeleteObject(knob_br as _);
            DeleteObject(knob_pen as _);

            hits.push(HitRect {
                rect: toggle_r,
                target: HitTarget::ToggleMarketIndices,
            });
        }
    }

    /// 繪製台股／美股大盤指數列（標準模式為網格卡片，浮動模式為單行精簡圓角條），回傳更新後的 y 游標
    pub(super) fn paint_market_indices_bar(
        &self,
        ctx: &PaintCtx,
        y: i32,
        hits: &mut Vec<HitRect>,
    ) -> i32 {
        let market = match self.config.market_filter {
            MarketFilter::TwOnly => Market::Tw,
            MarketFilter::UsOnly => Market::Us,
            MarketFilter::FxOnly => return y,
        };
        let specs = market_indices(market);
        if specs.is_empty() {
            return y;
        }
        // 方案 B「內嵌單一儀表板底盤」專用深／淺色票（與下方獨立自選股卡片明確區隔）
        let bar = IndicesBarCtx {
            market,
            specs,
            palette: well_palette(ctx.dark),
        };
        if !ctx.is_compact {
            self.paint_market_indices_standard(ctx, y, &bar, hits)
        } else {
            self.paint_market_indices_compact(ctx, y, &bar, hits)
        }
    }

    fn paint_market_indices_standard(
        &self,
        ctx: &PaintCtx,
        y: i32,
        bar: &IndicesBarCtx<'_>,
        hits: &mut Vec<HitRect>,
    ) -> i32 {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let rows = bar.specs.len().div_ceil(2) as i32;
            let row_h = self.sc(38);
            let well_h = rows * row_h + self.sc(4);
            let well_r = RECT {
                left: ctx.pad,
                top: y,
                right: ctx.width - ctx.pad,
                bottom: y + well_h,
            };
            draw_round_box(
                mem_dc,
                &well_r,
                bar.palette.bg,
                bar.palette.border,
                self.sc(7),
            );

            let content_w = (well_r.right - well_r.left).max(1);
            let mid_x = well_r.left + content_w / 2;

            for (i, spec) in bar.specs.iter().enumerate() {
                let row = (i / 2) as i32;
                let col = (i % 2) as i32;
                let cell_t = well_r.top + self.sc(2) + row * row_h;
                let cell_r = RECT {
                    left: if col == 0 { well_r.left } else { mid_x },
                    top: cell_t,
                    right: if col == 0 { mid_x } else { well_r.right },
                    bottom: cell_t + row_h,
                };
                self.paint_market_index_standard_cell(ctx, bar, i, spec, cell_r, hits);
            }

            // 底盤內部十字細分隔線
            let mut segments = Vec::new();
            if bar.specs.len() >= 2 {
                segments.push((
                    mid_x,
                    well_r.top + self.sc(8),
                    mid_x,
                    well_r.bottom - self.sc(8),
                ));
            }
            for row in 1..rows {
                let sep_y = well_r.top + self.sc(2) + row * row_h;
                segments.push((
                    well_r.left + self.sc(8),
                    sep_y,
                    well_r.right - self.sc(8),
                    sep_y,
                ));
            }
            draw_well_lines(mem_dc, bar.palette.line, &segments);

            y + well_h + self.sc(6)
        }
    }

    fn paint_market_index_standard_cell(
        &self,
        ctx: &PaintCtx,
        bar: &IndicesBarCtx<'_>,
        idx: usize,
        spec: &crate::config::MarketIndexSpec,
        cell_r: RECT,
        hits: &mut Vec<HitRect>,
    ) {
        unsafe {
            let mem_dc = ctx.mem_dc;
            if ctx.hover_target == Some(HitTarget::MarketIndex(idx)) {
                let hov_r = RECT {
                    left: cell_r.left + self.sc(2),
                    top: cell_r.top + self.sc(1),
                    right: cell_r.right - self.sc(2),
                    bottom: cell_r.bottom - self.sc(1),
                };
                draw_round_box(
                    mem_dc,
                    &hov_r,
                    bar.palette.hover,
                    bar.palette.hover,
                    self.sc(5),
                );
            }
            hits.push(HitRect {
                rect: cell_r,
                target: HitTarget::MarketIndex(idx),
            });

            let inner_pad = self.sc(9);
            let inner_l = cell_r.left + inner_pad;
            let inner_r = (cell_r.right - inner_pad).max(inner_l);
            let row1_top = cell_r.top + self.sc(1);
            let row1_bot = row1_top + self.sc(19);
            let row2_top = row1_bot;
            let row2_bot = (row2_top + self.sc(17)).min(cell_r.bottom - self.sc(1));

            let q_opt = self.indices.get(spec.id);
            let (price_str, val_col) = if let Some(q) = q_opt
                && q.price.is_finite()
            {
                (format_number(q.price, 2), ctx.text_primary)
            } else {
                ("--".to_string(), ctx.text_muted)
            };

            let inner_w = (inner_r - inner_l).max(0);
            let price_fonts = [self.fonts.body, self.fonts.small, self.fonts.xs];
            let max_price_w = (inner_w - self.sc(24)).max(inner_w / 2);
            let price_w = fit_text_width(mem_dc, &price_str, &price_fonts, max_price_w);
            let price_r = RECT {
                left: (inner_r - price_w).max(inner_l),
                top: row1_top,
                right: inner_r,
                bottom: row1_bot,
            };
            draw_text_fit(
                mem_dc,
                &price_str,
                &price_r,
                val_col,
                &price_fonts,
                DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
            );

            let name_r = RECT {
                left: inner_l,
                top: row1_top,
                right: (price_r.left - self.sc(4)).max(inner_l),
                bottom: row1_bot,
            };
            draw_text(
                mem_dc,
                ctx.lang.index_name_full(spec.id),
                &name_r,
                self.fonts.small,
                ctx.text_muted,
                DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
            );

            let row2_r = RECT {
                left: inner_l,
                top: row2_top,
                right: inner_r,
                bottom: row2_bot,
            };
            let Some(q) = q_opt.filter(|q| q.price.is_finite() && q.change.is_finite()) else {
                draw_text(
                    mem_dc,
                    "--",
                    &row2_r,
                    self.fonts.xs,
                    ctx.text_muted,
                    DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
                );
                return;
            };
            let (full_chg, short_chg, chg_col) = format_index_standard_change(
                q,
                ctx.text_muted,
                self.price_color(bar.market, q.change),
            );
            let avail_w = (row2_r.right - row2_r.left).max(0);
            let chg_txt = if measure_text_width_gdi(mem_dc, &full_chg, self.fonts.xs) <= avail_w {
                &full_chg
            } else {
                &short_chg
            };
            draw_text_fit(
                mem_dc,
                chg_txt,
                &row2_r,
                chg_col,
                &[self.fonts.xs],
                DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
            );
        }
    }

    fn paint_market_indices_compact(
        &self,
        ctx: &PaintCtx,
        y: i32,
        bar: &IndicesBarCtx<'_>,
        hits: &mut Vec<HitRect>,
    ) -> i32 {
        unsafe {
            let mem_dc = ctx.mem_dc;
            // 浮動模式：同採方案 B 微凹底盤（台股 1 排 2 檔，美股直接 2 排 4 檔）
            let rows = bar.specs.len().div_ceil(2) as i32;
            let row_h = if rows > 1 { self.sc(22) } else { self.sc(24) };
            let bar_h = rows * row_h;
            let bar_r = RECT {
                left: ctx.pad,
                top: y,
                right: ctx.width - ctx.pad,
                bottom: y + bar_h,
            };
            draw_round_box(
                mem_dc,
                &bar_r,
                bar.palette.bg,
                bar.palette.border,
                self.sc(6),
            );

            let content_w = (bar_r.right - bar_r.left).max(1);
            let mid_x = bar_r.left + content_w / 2;
            let mut segments = Vec::new();

            for row in 0..rows {
                let start = (row as usize) * 2;
                let end = (start + 2).min(bar.specs.len());
                let visible_count = end.saturating_sub(start);
                let row_top = bar_r.top + row * row_h;
                let row_bot = row_top + row_h;

                for (slot, spec) in bar.specs[start..end].iter().enumerate() {
                    let (slot_l, slot_r) = if visible_count == 1 {
                        (bar_r.left, bar_r.right)
                    } else if slot == 0 {
                        (bar_r.left, mid_x)
                    } else {
                        (mid_x, bar_r.right)
                    };
                    let slot_rect = RECT {
                        left: slot_l,
                        top: row_top,
                        right: slot_r,
                        bottom: row_bot,
                    };
                    self.paint_market_index_compact_slot(
                        ctx,
                        bar,
                        start + slot,
                        spec,
                        slot_rect,
                        hits,
                    );
                }

                // 該排有 2 檔時繪製垂直中線
                if visible_count == 2 {
                    segments.push((mid_x, row_top + self.sc(4), mid_x, row_bot - self.sc(4)));
                }
            }

            // 多排時於排與排之間繪製水平分隔線
            for row in 1..rows {
                let sep_y = bar_r.top + row * row_h;
                segments.push((
                    bar_r.left + self.sc(6),
                    sep_y,
                    bar_r.right - self.sc(6),
                    sep_y,
                ));
            }
            draw_well_lines(mem_dc, bar.palette.line, &segments);

            y + bar_h + self.sc(6)
        }
    }

    fn paint_market_index_compact_slot(
        &self,
        ctx: &PaintCtx,
        bar: &IndicesBarCtx<'_>,
        actual_idx: usize,
        spec: &crate::config::MarketIndexSpec,
        slot_rect: RECT,
        hits: &mut Vec<HitRect>,
    ) {
        unsafe {
            let mem_dc = ctx.mem_dc;
            if ctx.hover_target == Some(HitTarget::MarketIndex(actual_idx)) {
                let hov_r = RECT {
                    left: slot_rect.left + 1,
                    top: slot_rect.top + 1,
                    right: slot_rect.right - 1,
                    bottom: slot_rect.bottom - 1,
                };
                draw_round_box(
                    mem_dc,
                    &hov_r,
                    bar.palette.hover,
                    bar.palette.hover,
                    self.sc(5),
                );
            }
            hits.push(HitRect {
                rect: slot_rect,
                target: HitTarget::MarketIndex(actual_idx),
            });

            let inner_pad = self.sc(6);
            let cell_l = slot_rect.left + inner_pad;
            let cell_r = (slot_rect.right - inner_pad).max(cell_l);
            let avail_w = (cell_r - cell_l).max(0);
            let short_name = ctx.lang.index_name_short(spec.id);
            let name_w = measure_text_width_gdi(mem_dc, short_name, self.fonts.xs);
            let gap = self.sc(4);

            let (val_str, val_col) = if let Some(q) = self.indices.get(spec.id) {
                let (full_val, pct_only, col) = format_index_compact_value(
                    q,
                    ctx.text_muted,
                    self.price_color(bar.market, q.change),
                );
                let full_w = measure_text_width_gdi(mem_dc, &full_val, self.fonts.xs);
                if name_w + gap + full_w <= avail_w {
                    (full_val, col)
                } else {
                    (pct_only, col)
                }
            } else {
                ("--".to_string(), ctx.text_muted)
            };

            let max_val_w = (avail_w - self.sc(20)).max(avail_w / 2);
            let val_w = fit_text_width(mem_dc, &val_str, &[self.fonts.xs], max_val_w);
            let val_r = RECT {
                left: (cell_r - val_w).max(cell_l),
                top: slot_rect.top,
                right: cell_r,
                bottom: slot_rect.bottom,
            };
            draw_text_fit(
                mem_dc,
                &val_str,
                &val_r,
                val_col,
                &[self.fonts.xs],
                DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
            );

            let name_r = RECT {
                left: cell_l,
                top: slot_rect.top,
                right: (val_r.left - gap).max(cell_l),
                bottom: slot_rect.bottom,
            };
            draw_text(
                mem_dc,
                short_name,
                &name_r,
                self.fonts.xs,
                ctx.text_muted,
                DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
            );
        }
    }

    /// 繪製快速換匯計算機入口列（標準模式顯示），回傳更新後的 y 游標
    pub(super) fn paint_fx_converter_bar(
        &self,
        ctx: &PaintCtx,
        y: i32,
        hits: &mut Vec<HitRect>,
    ) -> i32 {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let width = ctx.width;
            let pad = ctx.pad;
            let lang = ctx.lang;
            let hover_target = ctx.hover_target;
            let card_col = ctx.card_col;
            let card_hover = ctx.card_hover;
            let card_border = ctx.card_border;
            let text_primary = ctx.text_primary;
            let text_muted = ctx.text_muted;
            let accent_blue = ctx.accent_blue;

            let bar2_h = self.sc(26);
            let conv_r = RECT {
                left: pad,
                top: y,
                right: width - pad,
                bottom: y + bar2_h,
            };
            let conv_hov = hover_target == Some(HitTarget::FxConverterBar);
            let conv_fill = if conv_hov { card_hover } else { card_col };
            let conv_bd = if conv_hov { accent_blue } else { card_border };
            draw_round_box(mem_dc, &conv_r, conv_fill, conv_bd, self.sc(6));

            let sample_txt = self
                .config
                .fx_watchlist
                .first()
                .and_then(|p| {
                    self.fx_quotes.get(&p.key()).map(|q| {
                        format!(
                            "⇄ {}   1 {} ≈ {} {}",
                            lang.fx_converter_title(),
                            p.base,
                            format_fx_rate(q.rate),
                            p.quote
                        )
                    })
                })
                .unwrap_or_else(|| format!("⇄ {}", lang.fx_converter_title()));

            let txt_r = RECT {
                left: conv_r.left + self.sc(8),
                top: conv_r.top,
                right: conv_r.right - self.sc(20),
                bottom: conv_r.bottom,
            };
            draw_text(
                mem_dc,
                &sample_txt,
                &txt_r,
                self.fonts.small,
                if conv_hov { text_primary } else { text_muted },
                DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
            );
            let chev_r = RECT {
                left: conv_r.right - self.sc(18),
                top: conv_r.top,
                right: conv_r.right - self.sc(6),
                bottom: conv_r.bottom,
            };
            draw_text(
                mem_dc,
                "›",
                &chev_r,
                self.fonts.body,
                text_muted,
                DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
            );
            hits.push(HitRect {
                rect: conv_r,
                target: HitTarget::FxConverterBar,
            });
            y + bar2_h + self.sc(6)
        }
    }

    /// 繪製總收益摘要列（依目前分頁獨立顯示 TWD 或 USD），回傳更新後的 y 游標
    pub(super) fn paint_summary_bar(&self, ctx: &PaintCtx, y: i32) -> i32 {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let width = ctx.width;
            let pad = ctx.pad;
            let dark = ctx.dark;
            let lang = ctx.lang;
            let card_col = ctx.card_col;
            let card_border = ctx.card_border;
            let text_muted = ctx.text_muted;

            let mut y = y;
            let active_market = match self.config.market_filter {
                MarketFilter::TwOnly => Market::Tw,
                MarketFilter::UsOnly => Market::Us,
                // 匯率分頁不顯示股票總收益摘要列
                MarketFilter::FxOnly => return y,
            };
            if let Some((p, pct)) =
                compute_market_total_pnl(&self.config.watchlist, &self.quotes, active_market)
            {
                let sum_h = self.sc(26);
                let sum_r = RECT {
                    left: pad,
                    top: y,
                    right: width - pad,
                    bottom: y + sum_h,
                };
                draw_round_box(mem_dc, &sum_r, card_col, card_border, self.sc(6));
                let sum_col = if dark {
                    rgb(250, 204, 72)
                } else {
                    rgb(146, 92, 6)
                };
                let txt_r = RECT {
                    left: sum_r.left + self.sc(8),
                    top: sum_r.top,
                    right: sum_r.right - self.sc(8),
                    bottom: sum_r.bottom,
                };
                let avail_w = (txt_r.right - txt_r.left).max(0);
                let draw_txt = select_summary_bar_text(
                    mem_dc,
                    &self.fonts,
                    lang,
                    active_market,
                    p,
                    pct,
                    avail_w,
                );
                draw_text_fit(
                    mem_dc,
                    &draw_txt,
                    &txt_r,
                    sum_col,
                    &[self.fonts.small, self.fonts.xs],
                    DT_SINGLELINE | DT_VCENTER | DT_LEFT,
                );
                y += sum_h + self.sc(6);
            } else if self
                .config
                .watchlist
                .iter()
                .any(|it| it.market == active_market)
            {
                // 無有效持倉報價時，仍畫一條同高提示列，避免版面高度跳動；
                // 並區分「已設定持股但尚無報價」與「尚未設定持股」兩種情境
                let has_position = self
                    .config
                    .watchlist
                    .iter()
                    .any(|it| it.market == active_market && it.has_position());
                let hint_txt = summary_hint(has_position, lang);
                let sum_h = self.sc(26);
                let sum_r = RECT {
                    left: pad,
                    top: y,
                    right: width - pad,
                    bottom: y + sum_h,
                };
                draw_round_box(mem_dc, &sum_r, card_col, card_border, self.sc(6));
                let txt_r = RECT {
                    left: sum_r.left + self.sc(8),
                    top: sum_r.top,
                    right: sum_r.right - self.sc(8),
                    bottom: sum_r.bottom,
                };
                draw_text_fit(
                    mem_dc,
                    hint_txt,
                    &txt_r,
                    text_muted,
                    &[self.fonts.small, self.fonts.xs],
                    DT_SINGLELINE | DT_VCENTER | DT_LEFT,
                );
                y += sum_h + self.sc(6);
            }
            y
        }
    }

    // ----------------------------------------------------------------
    // 3. 自選股／匯率捲動清單卡片（帶裁切區域與細緻捲軸）
    // ----------------------------------------------------------------
    /// 依目前篩選分頁分派至匯率清單或自選股清單繪製
    pub(super) fn paint_list_area(
        &mut self,
        ctx: &PaintCtx,
        y: i32,
        bottom_bar_h: i32,
        hits: &mut Vec<HitRect>,
    ) {
        let list_top = y;
        // 浮動模式底部 8px 為縮放熱區，清單需保留同樣邊距，避免卡片下緣被縮放判定覆蓋。
        let bottom_gap = if ctx.mode == ViewMode::FloatingWidget {
            self.sc(8)
        } else {
            self.sc(4)
        };
        let list_bottom = compute_list_bottom(ctx.height, bottom_bar_h, bottom_gap, list_top);
        if list_bottom <= list_top {
            self.kbd_cards.clear();
            self.kbd_view = (list_top, list_bottom);
            return;
        }

        if self.config.market_filter == MarketFilter::FxOnly {
            self.paint_fx_list(ctx, list_top, list_bottom, hits);
        } else {
            self.paint_stock_list(ctx, list_top, list_bottom, hits);
        }
    }

    /// 繪製匯率自選清單（含空清單提示、卡片與細緻捲軸）
    pub(super) fn paint_fx_list(
        &mut self,
        ctx: &PaintCtx,
        list_top: i32,
        list_bottom: i32,
        hits: &mut Vec<HitRect>,
    ) {
        if list_bottom <= list_top {
            return;
        }
        unsafe {
            let mem_dc = ctx.mem_dc;
            let width = ctx.width;
            let pad = ctx.pad;
            let lang = ctx.lang;
            let is_compact = ctx.is_compact;
            let text_muted = ctx.text_muted;

            let gap = self.sc(if is_compact { 6 } else { 7 });
            let card_h = self.sc(if is_compact { 48 } else { 54 });
            let total_h = (self.config.fx_watchlist.len() as i32) * (card_h + gap);
            let view_h = (list_bottom - list_top).max(1);
            self.max_scroll = (total_h - view_h).max(0);
            self.scroll_y = self.scroll_y.clamp(0, self.max_scroll);

            let sb_reserve = if self.max_scroll > 0 { self.sc(8) } else { 0 };
            let card_right_edge = width - pad - sb_reserve;

            let saved_dc = SaveDC(mem_dc);
            IntersectClipRect(mem_dc, 0, list_top, width, list_bottom);

            if self.config.fx_watchlist.is_empty() {
                let empty_r = RECT {
                    left: pad,
                    top: list_top,
                    right: width - pad,
                    bottom: list_bottom,
                };
                draw_empty_centered(
                    mem_dc,
                    lang.empty_fx_watchlist(),
                    &empty_r,
                    self.fonts.body,
                    text_muted,
                    self.sc(8),
                );
            } else {
                let mut cy = list_top - self.scroll_y;
                for (idx, pair) in self.config.fx_watchlist.iter().enumerate() {
                    if cy + card_h >= list_top && cy <= list_bottom {
                        let card_r = RECT {
                            left: pad,
                            top: cy,
                            right: card_right_edge,
                            bottom: cy + card_h,
                        };
                        self.paint_fx_card(ctx, pair, idx, card_r, list_top, list_bottom, hits);
                    }

                    cy += card_h + gap;
                }
            }

            // 細緻捲軸（僅在 FX 內容超出高度時顯示）
            if self.max_scroll > 0 {
                self.paint_scrollbar(ctx, list_top, view_h, total_h, true);
            }

            RestoreDC(mem_dc, saved_dc);
        }
    }

    /// 繪製單張匯率卡片（拖曳把手、FX 膠囊、匯率、漲跌幅與貨幣對名稱）
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_fx_card(
        &self,
        ctx: &PaintCtx,
        pair: &FxPair,
        idx: usize,
        card_r: RECT,
        list_top: i32,
        list_bottom: i32,
        hits: &mut Vec<HitRect>,
    ) {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let dark = ctx.dark;
            let lang = ctx.lang;
            let is_compact = ctx.is_compact;
            let card_col = ctx.card_col;
            let card_hover = ctx.card_hover;
            let card_border = ctx.card_border;
            let text_primary = ctx.text_primary;
            let text_muted = ctx.text_muted;
            let accent_blue = ctx.accent_blue;

            let fx_badge_bg = if dark {
                rgb(18, 72, 64)
            } else {
                rgb(209, 250, 229)
            };
            let fx_badge_fg = if dark {
                rgb(52, 211, 153)
            } else {
                rgb(6, 110, 78)
            };
            let key = pair.key();
            let quote = self.fx_quotes.get(&key);

            let is_hovered = self.hover_card == Some(idx);
            let fill_c = if is_hovered { card_hover } else { card_col };
            let border_c = if self.dragging_fx_idx == Some(idx) {
                accent_blue
            } else if is_hovered {
                if dark {
                    rgb(66, 80, 108)
                } else {
                    rgb(180, 198, 224)
                }
            } else {
                card_border
            };
            draw_round_box(mem_dc, &card_r, fill_c, border_c, self.sc(8));
            push_clipped_hit(hits, card_r, list_top, list_bottom, HitTarget::FxCard(idx));

            let mut lx = card_r.left + self.sc(10);
            if !is_compact {
                let drag_r = RECT {
                    left: lx - self.sc(2),
                    top: card_r.top + self.sc(10),
                    right: lx + self.sc(16),
                    bottom: card_r.top + self.sc(38),
                };
                draw_text(
                    mem_dc,
                    "☰",
                    &drag_r,
                    self.fonts.small,
                    text_muted,
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                );
                push_clipped_hit(
                    hits,
                    drag_r,
                    list_top,
                    list_bottom,
                    HitTarget::FxDragHandle(idx),
                );
                lx += self.sc(22);
            }

            let row1_top = card_r.top + self.sc(6);
            let row1_h = self.sc(20);
            let mut sx = lx;
            if !is_compact {
                let badge_r = RECT {
                    left: sx,
                    top: row1_top + self.sc(2),
                    right: sx + self.sc(24),
                    bottom: row1_top + row1_h - self.sc(2),
                };
                draw_round_box(mem_dc, &badge_r, fx_badge_bg, fx_badge_bg, self.sc(4));
                draw_text(
                    mem_dc,
                    "FX",
                    &badge_r,
                    self.fonts.badge,
                    fx_badge_fg,
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                );
                sx += self.sc(30);
            }

            let right_pad = card_r.right - self.sc(10);
            let rate_min_left = (sx + self.sc(58)).min(right_pad);
            let max_rate_w = (right_pad - rate_min_left).max(0);
            let rate_fonts = [self.fonts.price, self.fonts.name, self.fonts.small_bold];
            let (rate_str, rate_col) = if let Some(q) = quote {
                (
                    format_fx_rate(q.rate),
                    self.price_color(Market::Tw, q.change),
                )
            } else {
                ("--".to_string(), text_muted)
            };
            let rate_w = fit_text_width(mem_dc, &rate_str, &rate_fonts, max_rate_w);
            let rate_r = RECT {
                left: (right_pad - rate_w).max(rate_min_left),
                top: row1_top,
                right: right_pad,
                bottom: row1_top + row1_h,
            };
            draw_text_fit(
                mem_dc,
                &rate_str,
                &rate_r,
                rate_col,
                &rate_fonts,
                DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
            );

            let code_r = RECT {
                left: sx,
                top: row1_top,
                right: (rate_r.left - self.sc(8)).max(sx),
                bottom: row1_top + row1_h,
            };
            draw_text(
                mem_dc,
                &key,
                &code_r,
                self.fonts.name,
                text_primary,
                DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
            );

            let row2_top = row1_top + row1_h + self.sc(1);
            let row2_bot = row1_top + row1_h + self.sc(18);
            let name_right = if let Some(q) = quote {
                let pcol = self.price_color(Market::Tw, q.change);
                let chg_pct = norm_zero_pct(q.change_percent);
                let sign = crate::win32_util::price_change_sign(chg_pct);
                let chg_str = if is_compact {
                    format!("{sign}{chg_pct:.2}%")
                } else {
                    format!(
                        "{} ({sign}{chg_pct:.2}%)",
                        format_fx_change(q.change, q.rate),
                    )
                };
                let max_chg_w = ((card_r.right - card_r.left) * 55 / 100).max(self.sc(48));
                let chg_fonts = [self.fonts.small, self.fonts.xs];
                let chg_w = fit_text_width(mem_dc, &chg_str, &chg_fonts, max_chg_w);
                let chg_r = RECT {
                    left: right_pad - chg_w,
                    top: row2_top,
                    right: right_pad,
                    bottom: row2_bot,
                };
                draw_text_fit(
                    mem_dc,
                    &chg_str,
                    &chg_r,
                    pcol,
                    &chg_fonts,
                    DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
                );
                (chg_r.left - self.sc(8)).max(lx + self.sc(30))
            } else {
                right_pad
            };

            let pair_name = lang.fx_pair_name(&pair.base, &pair.quote);
            let name_r = RECT {
                left: lx,
                top: row2_top,
                right: name_right,
                bottom: row2_bot,
            };
            draw_text(
                mem_dc,
                &pair_name,
                &name_r,
                self.fonts.small,
                text_muted,
                DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
            );
        }
    }

    /// 繪製自選股清單（含空清單提示、卡片、鍵盤焦點快取、捲軸與懸停詳細資訊浮動卡）
    pub(super) fn paint_stock_list(
        &mut self,
        ctx: &PaintCtx,
        list_top: i32,
        list_bottom: i32,
        hits: &mut Vec<HitRect>,
    ) {
        // 快取鍵盤焦點定位資訊（清單可視範圍與各卡矩形）
        self.kbd_cards.clear();
        self.kbd_view = (list_top, list_bottom);
        if list_bottom <= list_top {
            return;
        }
        unsafe {
            let mem_dc = ctx.mem_dc;
            let width = ctx.width;
            let pad = ctx.pad;
            let is_compact = ctx.is_compact;
            let lang = ctx.lang;

            let indices = self.visible_indices();

            let allow_drag = !is_compact;

            let gap = self.sc(if is_compact { 6 } else { 7 });
            let mut total_h = 0;
            for &idx in &indices {
                let item = &self.config.watchlist[idx];
                let has_pnl = self
                    .quotes
                    .get(&item.key())
                    .and_then(|q| item.pnl(q.price))
                    .is_some();
                let card_h = self.card_height(is_compact, has_pnl);
                total_h += card_h + gap;
            }
            let view_h = (list_bottom - list_top).max(1);
            self.max_scroll = (total_h - view_h).max(0);
            self.scroll_y = self.scroll_y.clamp(0, self.max_scroll);

            let sb_reserve = if self.max_scroll > 0 { self.sc(8) } else { 0 };
            let card_right_edge = width - pad - sb_reserve;

            let saved_dc = SaveDC(mem_dc);
            IntersectClipRect(mem_dc, 0, list_top, width, list_bottom);

            let mut hovered_card_rect: Option<RECT> = None;

            if indices.is_empty() {
                let empty_r = RECT {
                    left: pad,
                    top: list_top,
                    right: width - pad,
                    bottom: list_bottom,
                };
                draw_empty_centered(
                    mem_dc,
                    lang.empty_watchlist(),
                    &empty_r,
                    self.fonts.body,
                    ctx.text_muted,
                    self.sc(8),
                );
            } else {
                let mut cy = list_top - self.scroll_y;
                for (nth, &idx) in indices.iter().enumerate() {
                    let item = &self.config.watchlist[idx];
                    let quote = self.quotes.get(&item.key());
                    let has_pnl = quote.and_then(|q| item.pnl(q.price)).is_some();
                    let card_h = self.card_height(is_compact, has_pnl);
                    // 快取此可見卡的矩形（供鍵盤焦點捲動定位，不受是否繪製影響）
                    self.kbd_cards.push(RECT {
                        left: pad,
                        top: cy,
                        right: card_right_edge,
                        bottom: cy + card_h,
                    });

                    if cy + card_h >= list_top && cy <= list_bottom {
                        let card_r = RECT {
                            left: pad,
                            top: cy,
                            right: card_right_edge,
                            bottom: cy + card_h,
                        };
                        let is_hovered = self.hover_card == Some(idx);
                        if is_hovered {
                            hovered_card_rect = Some(card_r);
                        }
                        let slot = StockCardSlot {
                            item,
                            quote,
                            idx,
                            nth,
                            card_r,
                            allow_drag,
                        };
                        let bounds = ListBounds {
                            top: list_top,
                            bottom: list_bottom,
                        };
                        self.paint_stock_card(ctx, &slot, bounds, hits);
                    }

                    cy += card_h + gap;
                }
            }

            // 細緻現代捲軸（僅在內容超出時顯示）
            if self.max_scroll > 0 && total_h > 0 {
                self.paint_scrollbar(ctx, list_top, view_h, total_h, false);
            }

            RestoreDC(mem_dc, saved_dc);

            // ----------------------------------------------------------------
            // 4. 懸停詳細資訊浮動卡（自動避開目前懸停的卡片）
            // ----------------------------------------------------------------
            self.paint_hover_tooltip(ctx, list_top, list_bottom, hovered_card_rect);
        }
    }

    fn stock_card_colors(&self, ctx: &PaintCtx, idx: usize) -> (u32, u32) {
        let is_hovered = self.hover_card == Some(idx);
        let fill_c = if is_hovered {
            ctx.card_hover
        } else {
            ctx.card_col
        };
        let border_c = if self.dragging_idx == Some(idx) {
            ctx.accent_blue
        } else if is_hovered {
            if ctx.dark {
                rgb(66, 80, 108)
            } else {
                rgb(180, 198, 224)
            }
        } else {
            ctx.card_border
        };
        (fill_c, border_c)
    }

    /// 繪製單張自選股卡片（拖曳把手、市場膠囊、代碼、現價、漲跌幅、持股與即時收益）
    pub(super) fn paint_stock_card(
        &self,
        ctx: &PaintCtx,
        slot: &StockCardSlot<'_>,
        bounds: ListBounds,
        hits: &mut Vec<HitRect>,
    ) {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let item = slot.item;
            let quote = slot.quote;
            let idx = slot.idx;
            let card_r = slot.card_r;

            let (fill_c, border_c) = self.stock_card_colors(ctx, idx);
            draw_round_box(mem_dc, &card_r, fill_c, border_c, self.sc(8));

            // 鍵盤焦點環（藍色外框，深淺色皆適用）
            if self.kbd_focus == Some(slot.nth) {
                draw_focus_ring(mem_dc, &card_r, ctx.accent_blue, self.sc(8), self.sc(2));
            }

            push_clipped_hit(
                hits,
                card_r,
                bounds.top,
                bounds.bottom,
                HitTarget::StockCard(idx),
            );

            let mut lx = card_r.left + self.sc(10);
            if slot.allow_drag {
                let drag_r = RECT {
                    left: lx - self.sc(2),
                    top: card_r.top + self.sc(10),
                    right: lx + self.sc(16),
                    bottom: card_r.top + self.sc(38),
                };
                draw_text(
                    mem_dc,
                    "☰",
                    &drag_r,
                    self.fonts.small,
                    ctx.text_muted,
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                );
                push_clipped_hit(
                    hits,
                    drag_r,
                    bounds.top,
                    bounds.bottom,
                    HitTarget::DragHandle(idx),
                );
                lx += self.sc(22);
            }

            let row1_top = card_r.top + self.sc(6);
            let row1_h = self.sc(20);
            let layout = StockCardLayout {
                card_r,
                lx,
                right_pad: card_r.right - self.sc(10),
                row1_top,
                row1_h,
                row2_top: row1_top + row1_h + self.sc(1),
                row2_bot: row1_top + row1_h + self.sc(18),
                bounds,
            };

            let row1_left_end = self.paint_stock_card_row1_left(ctx, item, idx, &layout, hits);
            let price_min_left = (row1_left_end + self.sc(6)).min(layout.right_pad);
            let name_right =
                self.paint_stock_card_quote_and_pnl(ctx, item, quote, &layout, price_min_left);

            // 第二列左：股票名稱（台股優先中文原名、美股優先英文原名）
            let name_str = item.resolve_display_name(quote.map(|q| q.display_name.as_str()), None);
            let name_r = RECT {
                left: layout.lx,
                top: layout.row2_top,
                right: name_right,
                bottom: layout.row2_bot,
            };
            draw_text(
                mem_dc,
                name_str,
                &name_r,
                self.fonts.name,
                ctx.text_primary,
                DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
            );
            push_clipped_hit(
                hits,
                name_r,
                layout.bounds.top,
                layout.bounds.bottom,
                HitTarget::OpenQuote(idx),
            );
        }
    }

    fn paint_stock_card_row1_left(
        &self,
        ctx: &PaintCtx,
        item: &StockItem,
        idx: usize,
        layout: &StockCardLayout,
        hits: &mut Vec<HitRect>,
    ) -> i32 {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let mut sx = layout.lx;
            let badge_r = RECT {
                left: sx,
                top: layout.row1_top + self.sc(2),
                right: sx + self.sc(24),
                bottom: layout.row1_top + layout.row1_h - self.sc(2),
            };
            let (bbg, bfg) = match item.market {
                Market::Tw => (ctx.tw_badge_bg, ctx.tw_badge_fg),
                Market::Us => (ctx.us_badge_bg, ctx.us_badge_fg),
            };
            draw_round_box(mem_dc, &badge_r, bbg, bbg, self.sc(4));
            draw_text(
                mem_dc,
                item.market.badge(),
                &badge_r,
                self.fonts.badge,
                bfg,
                DT_SINGLELINE | DT_VCENTER | DT_CENTER,
            );
            sx += self.sc(30);

            let sym_w = self.sc(if ctx.is_compact { 72 } else { 64 });
            let sym_r = RECT {
                left: sx,
                top: layout.row1_top,
                right: sx + sym_w,
                bottom: layout.row1_top + layout.row1_h,
            };
            let sym_col = if ctx.dark {
                rgb(156, 168, 188)
            } else {
                rgb(90, 100, 118)
            };
            draw_text(
                mem_dc,
                &item.symbol,
                &sym_r,
                self.fonts.symbol,
                sym_col,
                DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
            );
            push_clipped_hit(
                hits,
                sym_r,
                layout.bounds.top,
                layout.bounds.bottom,
                HitTarget::OpenQuote(idx),
            );

            if ctx.is_compact {
                return sym_r.right;
            }

            let pos_btn_r = RECT {
                left: sx + sym_w + self.sc(2),
                top: layout.row1_top + self.sc(1),
                right: sx + sym_w + self.sc(38),
                bottom: layout.row1_top + layout.row1_h - self.sc(1),
            };
            let pos_hov = ctx.hover_target == Some(HitTarget::EditPos(idx));
            let pos_bg = if item.has_position() {
                ctx.pill_active
            } else if pos_hov {
                ctx.pill_hover
            } else {
                ctx.pill_idle
            };
            draw_round_box(mem_dc, &pos_btn_r, pos_bg, ctx.card_border, self.sc(4));
            draw_text(
                mem_dc,
                ctx.lang.btn_edit_pos_short(),
                &pos_btn_r,
                self.fonts.badge,
                if item.has_position() || pos_hov {
                    ctx.tw_badge_fg
                } else {
                    ctx.text_muted
                },
                DT_SINGLELINE | DT_VCENTER | DT_CENTER,
            );
            push_clipped_hit(
                hits,
                pos_btn_r,
                layout.bounds.top,
                layout.bounds.bottom,
                HitTarget::EditPos(idx),
            );
            pos_btn_r.right
        }
    }

    fn paint_stock_card_quote_and_pnl(
        &self,
        ctx: &PaintCtx,
        item: &StockItem,
        quote: Option<&QuoteData>,
        layout: &StockCardLayout,
        price_min_left: i32,
    ) -> i32 {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let Some(q) = quote else {
                let wait_r = RECT {
                    left: price_min_left,
                    top: layout.row1_top,
                    right: layout.right_pad,
                    bottom: layout.row1_top + layout.row1_h,
                };
                draw_text(
                    mem_dc,
                    "--",
                    &wait_r,
                    self.fonts.price,
                    ctx.text_muted,
                    DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
                );
                return layout.right_pad;
            };

            let pcol = self.price_color(item.market, q.change);
            let price_str = format_number(q.price, 2);
            let price_r = RECT {
                left: price_min_left,
                top: layout.row1_top,
                right: layout.right_pad,
                bottom: layout.row1_top + layout.row1_h,
            };
            draw_text_fit(
                mem_dc,
                &price_str,
                &price_r,
                pcol,
                &[self.fonts.price, self.fonts.name, self.fonts.small_bold],
                DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
            );

            let c_sign = crate::win32_util::price_change_sign(q.change);
            let chg_pct = norm_zero_pct(q.change_percent);
            let pct_sign = crate::win32_util::price_change_sign(chg_pct);
            let chg_str = format!(
                "{c_sign}{} ({pct_sign}{chg_pct:.2}%)",
                format_number(q.change, 2),
            );
            let max_chg_w =
                ((layout.card_r.right - layout.card_r.left) * 58 / 100).max(self.sc(72));
            let chg_fonts = [self.fonts.small, self.fonts.xs];
            let chg_w = fit_text_width(mem_dc, &chg_str, &chg_fonts, max_chg_w);
            let chg_r = RECT {
                left: (layout.right_pad - chg_w).max(layout.lx + self.sc(40)),
                top: layout.row2_top,
                right: layout.right_pad,
                bottom: layout.row2_bot,
            };
            draw_text_fit(
                mem_dc,
                &chg_str,
                &chg_r,
                pcol,
                &chg_fonts,
                DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
            );

            // 第三列：持股與即時收益（嚴格位於第二列下方，絕不重疊）
            self.paint_stock_card_pnl_row(ctx, item, q.price, layout);

            (chg_r.left - self.sc(8)).max(layout.lx + self.sc(32))
        }
    }

    fn format_stock_pnl_text(&self, ctx: &PaintCtx, input: &PnlTextInput) -> String {
        let dec = if input.market == Market::Tw { 0 } else { 2 };
        let p_sign = crate::win32_util::price_change_sign(input.profit);
        let disp_pct = norm_zero_pct(input.pct);
        let full_pnl_txt = format_pnl_variant(
            ctx.lang,
            &format_number(input.profit, dec),
            p_sign,
            disp_pct,
            input.is_loss_alert,
            true,
        );
        let fits_pnl = |s: &str| {
            measure_text_width_gdi(ctx.mem_dc, s, self.fonts.small_bold) <= input.pnl_text_avail
                || measure_text_width_gdi(ctx.mem_dc, s, self.fonts.xs_bold) <= input.pnl_text_avail
        };
        if fits_pnl(&full_pnl_txt) {
            return full_pnl_txt;
        }
        let compact_amt = format_compact_amount(input.profit, ctx.lang);
        let compact_labeled = format_pnl_variant(
            ctx.lang,
            &compact_amt,
            p_sign,
            disp_pct,
            input.is_loss_alert,
            true,
        );
        if fits_pnl(&compact_labeled) {
            return compact_labeled;
        }
        // 極窄寬度下省略次要「損益」前綴標籤，優先保全核心損益數值與百分比
        format_pnl_variant(
            ctx.lang,
            &compact_amt,
            p_sign,
            disp_pct,
            input.is_loss_alert,
            false,
        )
    }

    fn paint_stock_card_pnl_row(
        &self,
        ctx: &PaintCtx,
        item: &StockItem,
        quote_price: f64,
        layout: &StockCardLayout,
    ) {
        let Some((profit, pct)) = item.pnl(quote_price) else {
            return;
        };
        unsafe {
            let mem_dc = ctx.mem_dc;
            let mid_x =
                layout.card_r.left + (layout.card_r.right - layout.card_r.left) / 2 + self.sc(8);
            let right_left = mid_x - self.sc(18);
            let pnl_col = self.price_color(item.market, profit);
            let div_y = layout.row1_top + layout.row1_h + self.sc(21);
            let pnl_div_col = if ctx.dark {
                rgb(64, 76, 102)
            } else {
                rgb(194, 204, 218)
            };
            let div_r = RECT {
                left: layout.lx,
                top: div_y,
                right: layout.right_pad,
                bottom: div_y + self.sc(1).max(1),
            };
            let br = CreateSolidBrush(pnl_div_col);
            FillRect(mem_dc, &div_r, br);
            DeleteObject(br as _);

            let row3_top = div_y + self.sc(3);
            let row3_bot = layout.card_r.bottom - self.sc(4);
            let is_loss_alert =
                self.config.loss_alert_pct > 0.0 && pct <= -self.config.loss_alert_pct;
            let gap = self.sc(6);
            let row3_w = (layout.right_pad - layout.lx).max(0);
            // 極窄視窗下為左側持股區保留合理最小寬度（避免被壓至 <= 48px），同時優先保留右側損益數字空間
            let min_hold_w = self.sc(64).min((row3_w - gap).max(0) * 35 / 100);
            let pnl_max_left = (right_left - self.sc(42))
                .max(layout.lx + min_hold_w + gap)
                .min(layout.right_pad);
            let pnl_avail_w = (layout.right_pad - pnl_max_left).max(0);
            let pill_pad = if is_loss_alert { self.sc(12) } else { 0 };
            let pnl_text_avail = (pnl_avail_w - pill_pad).max(0);

            let pnl_txt = self.format_stock_pnl_text(
                ctx,
                &PnlTextInput {
                    market: item.market,
                    profit,
                    pct,
                    pnl_text_avail,
                    is_loss_alert,
                },
            );
            let pnl_font = if measure_text_width_gdi(mem_dc, &pnl_txt, self.fonts.small_bold)
                <= pnl_text_avail
            {
                self.fonts.small_bold
            } else {
                self.fonts.xs_bold
            };
            let pnl_tw = measure_text_width_gdi(mem_dc, &pnl_txt, pnl_font);
            let alert_pill_r = if is_loss_alert {
                Some(RECT {
                    left: (layout.right_pad - pnl_tw - self.sc(12)).max(pnl_max_left),
                    top: row3_top + self.sc(1),
                    right: layout.right_pad,
                    bottom: row3_bot - self.sc(1),
                })
            } else {
                None
            };
            let pnl_actual_left = (layout.right_pad - pnl_tw).max(pnl_max_left);
            let hold_right = alert_pill_r
                .map(|pr| (pr.left - gap).max(layout.lx))
                .unwrap_or_else(|| (pnl_actual_left - gap).max(layout.lx));
            let hold_r = RECT {
                left: layout.lx,
                top: row3_top,
                right: hold_right,
                bottom: row3_bot,
            };
            let hold_txt = format!(
                "{} {} @ {}",
                ctx.lang.label_holding_short(),
                format_shares(item.shares),
                format_number(item.avg_cost, 2)
            );
            draw_text_fit(
                mem_dc,
                &hold_txt,
                &hold_r,
                ctx.text_muted,
                &[self.fonts.small_bold, self.fonts.xs_bold],
                DT_SINGLELINE | DT_VCENTER | DT_LEFT,
            );

            let pnl_fonts = [self.fonts.small_bold, self.fonts.xs_bold];
            let Some(pill_r) = alert_pill_r else {
                let pnl_r = RECT {
                    left: pnl_max_left,
                    top: row3_top,
                    right: layout.right_pad,
                    bottom: row3_bot,
                };
                draw_text_fit(
                    mem_dc,
                    &pnl_txt,
                    &pnl_r,
                    pnl_col,
                    &pnl_fonts,
                    DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
                );
                return;
            };

            let loss_is_green = self.config.color_scheme.is_red_up(item.market);
            let (alert_bg, alert_bd, alert_fg) = loss_alert_pill_colors(ctx.dark, loss_is_green);
            draw_round_box(mem_dc, &pill_r, alert_bg, alert_bd, self.sc(4));
            let pill_pad_x = self.sc(6).min((pill_r.right - pill_r.left) / 2);
            let inner_pill_r = RECT {
                left: pill_r.left + pill_pad_x,
                top: pill_r.top,
                right: pill_r.right - pill_pad_x,
                bottom: pill_r.bottom,
            };
            draw_text_fit(
                mem_dc,
                &pnl_txt,
                &inner_pill_r,
                alert_fg,
                &pnl_fonts,
                DT_SINGLELINE | DT_VCENTER | DT_CENTER,
            );
        }
    }

    /// 繪製清單右側細緻捲軸（`fx` 為真時採匯率清單樣式，否則採自選股清單樣式）
    pub(super) fn paint_scrollbar(
        &self,
        ctx: &PaintCtx,
        list_top: i32,
        view_h: i32,
        total_h: i32,
        fx: bool,
    ) {
        unsafe {
            let enabled = if fx {
                self.max_scroll > 0
            } else {
                self.max_scroll > 0 && total_h > 0
            };
            if !enabled {
                return;
            }

            let mem_dc = ctx.mem_dc;
            let width = ctx.width;
            let pad = ctx.pad;
            let dark = ctx.dark;

            if fx {
                // 細緻捲軸（僅在 FX 內容超出高度時顯示）
                let sb_w = self.sc(4).max(3);
                let sb_x = width - pad - sb_w;
                let thumb_h = ((view_h as f32 * view_h as f32) / total_h.max(1) as f32)
                    .round()
                    .clamp(self.sc(24) as f32, view_h as f32) as i32;
                let track_span = (view_h - thumb_h).max(1);
                let thumb_y = list_top
                    + ((self.scroll_y as f32 / self.max_scroll as f32) * track_span as f32).round()
                        as i32;
                let thumb_r = RECT {
                    left: sb_x,
                    top: thumb_y,
                    right: sb_x + sb_w,
                    bottom: thumb_y + thumb_h,
                };
                let sb_col = if dark {
                    rgb(66, 78, 100)
                } else {
                    rgb(184, 194, 210)
                };
                draw_round_box(mem_dc, &thumb_r, sb_col, sb_col, sb_w);
            } else {
                // 細緻現代捲軸（僅在內容超出時顯示）
                let thumb_h = ((view_h as f32 * view_h as f32 / total_h as f32) as i32)
                    .clamp(self.sc(24), view_h);
                let ratio = self.scroll_y as f32 / self.max_scroll as f32;
                let thumb_y = list_top + ((view_h - thumb_h) as f32 * ratio).round() as i32;
                let sb_r = RECT {
                    left: width - pad - self.sc(4),
                    top: thumb_y,
                    right: width - pad,
                    bottom: thumb_y + thumb_h,
                };
                let sb_col = if dark {
                    rgb(68, 78, 98)
                } else {
                    rgb(185, 195, 210)
                };
                draw_round_box(mem_dc, &sb_r, sb_col, sb_col, self.sc(3));
            }
        }
    }

    // ----------------------------------------------------------------
    // 4. 懸停詳細資訊浮動卡（自動避開目前懸停的卡片）
    // ----------------------------------------------------------------
    /// 繪製懸停於自選股卡片時的詳細資訊浮動卡（開高低、成本基礎、市值與更新時間）
    pub(super) fn paint_hover_tooltip(
        &self,
        ctx: &PaintCtx,
        list_top: i32,
        list_bottom: i32,
        hovered_card_rect: Option<RECT>,
    ) {
        let (Some(hidx), Some(card_r)) = (self.hover_card, hovered_card_rect) else {
            return;
        };
        if self.dragging_idx.is_some() {
            return;
        }
        let Some(item) = self.config.watchlist.get(hidx) else {
            return;
        };
        let Some(q) = self.quotes.get(&item.key()) else {
            return;
        };

        let lines = self.build_hover_tooltip_lines(ctx, item, q);
        let line_h = self.sc(17);
        let tip_h = lines.len() as i32 * line_h + self.sc(12);
        // 若下方有空間則顯示在卡片下方，否則顯示在卡片上方
        let tip_top = if card_r.bottom + self.sc(4) + tip_h <= list_bottom {
            card_r.bottom + self.sc(4)
        } else {
            (card_r.top - tip_h - self.sc(4)).max(list_top)
        };
        let tip_bottom = (tip_top + tip_h).min(list_bottom);
        if tip_bottom <= tip_top {
            return;
        }

        let tip_r = RECT {
            left: ctx.pad + self.sc(4),
            top: tip_top,
            right: ctx.width - ctx.pad - self.sc(4),
            bottom: tip_bottom,
        };
        let tip_bg = if ctx.dark {
            rgb(20, 26, 38)
        } else {
            rgb(252, 253, 255)
        };
        unsafe {
            draw_round_box(ctx.mem_dc, &tip_r, tip_bg, ctx.accent_blue, self.sc(7));
        }
        self.draw_tooltip_lines(ctx, tip_r, line_h, &lines);
    }

    fn build_hover_tooltip_lines(
        &self,
        ctx: &PaintCtx,
        item: &StockItem,
        q: &QuoteData,
    ) -> Vec<String> {
        let lang = ctx.lang;
        let mut lines = vec![format!(
            "{} ({})  {}{:.2}",
            q.display_name,
            q.symbol,
            lang.prev_close(),
            q.prev_close
        )];
        let mut ohl = Vec::new();
        if let Some(o) = q.open {
            ohl.push(format!("{}{o:.2}", lang.open_price()));
        }
        if let (Some(h), Some(l)) = (q.high, q.low) {
            ohl.push(format!("{}{h:.2}/{l:.2}", lang.high_low()));
        }
        if !ohl.is_empty() {
            lines.push(ohl.join("  "));
        }
        if item.pnl(q.price).is_some() {
            self.push_tooltip_position_lines(ctx, item, q.price, &mut lines);
        }
        lines.push(lang.source_updated(q.source, &q.updated_at));
        lines
    }

    fn push_tooltip_position_lines(
        &self,
        ctx: &PaintCtx,
        item: &StockItem,
        quote_price: f64,
        lines: &mut Vec<String>,
    ) {
        let cost_basis = item.shares * item.avg_cost;
        let market_val = item.shares * quote_price;
        if !cost_basis.is_finite() || !market_val.is_finite() {
            return;
        }
        let lang = ctx.lang;
        let dec = if item.market == Market::Tw { 0 } else { 2 };
        let combined = format!(
            "{}{}  {}{}",
            lang.label_cost_basis(),
            format_number(cost_basis, dec),
            lang.label_market_value(),
            format_number(market_val, dec)
        );
        let tip_inner_w = (ctx.width - ctx.pad * 2 - self.sc(28)).max(0);
        let fits_combined =
            measure_text_width_gdi(ctx.mem_dc, &combined, self.fonts.small) <= tip_inner_w;
        if fits_combined {
            lines.push(combined);
            return;
        }
        lines.push(format!(
            "{}{}",
            lang.label_cost_basis(),
            format_number(cost_basis, dec)
        ));
        lines.push(format!(
            "{}{}",
            lang.label_market_value(),
            format_number(market_val, dec)
        ));
    }

    fn draw_tooltip_lines(&self, ctx: &PaintCtx, tip_r: RECT, line_h: i32, lines: &[String]) {
        let pad_x = self.sc(10);
        let pad_y = self.sc(6);
        let clip_left = tip_r.left + pad_x;
        let clip_top = tip_r.top + pad_y;
        let clip_right = tip_r.right - pad_x;
        let clip_bottom = tip_r.bottom - pad_y;
        if clip_right <= clip_left || clip_bottom <= clip_top {
            return;
        }
        unsafe {
            let mem_dc = ctx.mem_dc;
            let saved_dc = SaveDC(mem_dc);
            IntersectClipRect(mem_dc, clip_left, clip_top, clip_right, clip_bottom);
            for (i, ln) in lines.iter().enumerate() {
                let line_top = clip_top + (i as i32) * line_h;
                if line_top >= tip_r.bottom || line_top >= clip_bottom {
                    break;
                }
                let lr = RECT {
                    left: clip_left,
                    top: line_top,
                    right: clip_right,
                    bottom: line_top + line_h,
                };
                draw_text(
                    mem_dc,
                    ln,
                    &lr,
                    self.fonts.small,
                    if i == 0 {
                        ctx.text_primary
                    } else {
                        ctx.text_muted
                    },
                    DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
                );
            }
            RestoreDC(mem_dc, saved_dc);
        }
    }

    // ----------------------------------------------------------------
    // 5. 底部狀態列
    // ----------------------------------------------------------------
    /// 繪製底部狀態列（狀態／錯誤訊息、鍵盤操作提示與刷新頻率標籤）
    pub(super) fn paint_status_bar(
        &self,
        ctx: &PaintCtx,
        bottom_bar_h: i32,
        hits: &mut Vec<HitRect>,
    ) {
        unsafe {
            if bottom_bar_h <= 0 {
                return;
            }

            let mem_dc = ctx.mem_dc;
            let width = ctx.width;
            let height = ctx.height;
            let dark = ctx.dark;
            let pad = ctx.pad;
            let lang = ctx.lang;
            let divider_col = ctx.divider_col;
            let text_muted = ctx.text_muted;

            draw_hline(mem_dc, pad, width - pad, height - bottom_bar_h, divider_col);
            let bar_r = RECT {
                left: 0,
                top: height - bottom_bar_h + 1,
                right: width,
                bottom: height,
            };
            let config_readonly = self.config.skip_save_on_unbacked;
            let status_owned;
            let status_str = if config_readonly {
                lang.status_config_readonly()
            } else if let Some(err) = &self.last_error {
                // 錯誤時將「點擊查看詳情」前置，確保過長錯誤訊息省略時仍可辨識操作入口
                status_owned = format!("⚠ [{}] {}", lang.hint_view_error(), err.summary(lang));
                status_owned.as_str()
            } else {
                match self.worker_status {
                    WorkerStatus::Initializing => lang.status_init(),
                    WorkerStatus::Updating => lang.status_updating(),
                    WorkerStatus::Updated => {
                        if let Some(hms) = &self.last_updated_hms {
                            status_owned = format!("{} {hms}", lang.status_updated());
                            status_owned.as_str()
                        } else {
                            lang.status_updated()
                        }
                    }
                    WorkerStatus::IdleClosed => lang.status_idle_closed(),
                }
            };
            let status_col = if config_readonly {
                if dark {
                    rgb(245, 158, 11)
                } else {
                    rgb(180, 83, 9)
                }
            } else if self.last_error.is_some() {
                if dark {
                    rgb(245, 130, 100)
                } else {
                    rgb(185, 45, 20)
                }
            } else {
                text_muted
            };
            let refresh_txt = lang.refresh_label(self.config.refresh_mode);
            let rw =
                measure_text_width_gdi(mem_dc, refresh_txt, self.fonts.small).min(self.sc(120));
            let right_r = RECT {
                left: (width - pad - rw - self.sc(2)).max(pad),
                top: bar_r.top,
                right: width - pad,
                bottom: bar_r.bottom,
            };
            let left_r = RECT {
                left: pad,
                top: bar_r.top,
                right: (right_r.left - self.sc(8)).max(pad),
                bottom: bar_r.bottom,
            };
            // 有鍵盤焦點（且無錯誤、非唯讀）時，左側改顯示鍵盤操作提示（左列較寬，避免截斷）
            let show_kbd_hint = should_show_kbd_hint(
                config_readonly,
                self.last_error.is_some(),
                self.kbd_focus.is_some(),
            );
            let left_text = if show_kbd_hint {
                lang.hint_keyboard()
            } else {
                status_str
            };
            // 有錯誤時維持固定字型與結尾省略（保留前置操作入口），一般提示則嘗試 small/xs 降階防截斷
            if !config_readonly && self.last_error.is_some() {
                draw_text(
                    mem_dc,
                    left_text,
                    &left_r,
                    self.fonts.small,
                    status_col,
                    DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
                );
                hits.push(HitRect {
                    rect: left_r,
                    target: HitTarget::ErrorDetail,
                });
            } else {
                draw_text_fit(
                    mem_dc,
                    left_text,
                    &left_r,
                    status_col,
                    &[self.fonts.small, self.fonts.xs],
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }

            // 右側固定顯示刷新頻率標籤
            draw_text(
                mem_dc,
                refresh_txt,
                &right_r,
                self.fonts.small,
                text_muted,
                DT_SINGLELINE | DT_VCENTER | DT_RIGHT | DT_END_ELLIPSIS,
            );
        }
    }
}

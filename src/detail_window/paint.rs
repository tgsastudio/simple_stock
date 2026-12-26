use super::*;

pub(super) fn build_detail_palette(dark: bool, is_red_up: bool) -> ChartPalette {
    ChartPalette {
        bg_col: if dark {
            rgb(18, 21, 28)
        } else {
            rgb(243, 246, 251)
        },
        card_bg: if dark {
            rgb(24, 28, 36)
        } else {
            rgb(255, 255, 255)
        },
        card_border: if dark {
            rgb(40, 48, 64)
        } else {
            rgb(214, 222, 234)
        },
        text_primary: if dark {
            rgb(241, 245, 249)
        } else {
            rgb(15, 23, 42)
        },
        text_muted: if dark {
            rgb(148, 163, 184)
        } else {
            rgb(100, 116, 139)
        },
        text_dim: if dark {
            rgb(100, 116, 139)
        } else {
            rgb(148, 163, 184)
        },
        div_col: if dark {
            rgb(38, 45, 61)
        } else {
            rgb(226, 232, 240)
        },
        grid_col: if dark {
            rgb(35, 41, 54)
        } else {
            rgb(236, 240, 247)
        },
        up_col: crate::win32_util::price_colors(dark, is_red_up).fg,
        down_col: crate::win32_util::price_colors(dark, !is_red_up).fg,
        up_fill: crate::win32_util::price_colors(dark, is_red_up).fill,
        down_fill: crate::win32_util::price_colors(dark, !is_red_up).fill,
        amber_col: if dark {
            rgb(245, 158, 11)
        } else {
            rgb(217, 119, 6)
        },
        cyan_col: if dark {
            rgb(56, 189, 248)
        } else {
            rgb(2, 132, 199)
        },
        blue_col: if dark {
            rgb(96, 165, 250)
        } else {
            rgb(37, 99, 235)
        },
    }
}

impl DetailState {
    pub(super) fn paint(&mut self, hdc: HDC, w: i32, h: i32) {
        self.backbuf.ensure(hdc, w, h);
        let dc = if !self.backbuf.dc().is_null() {
            self.backbuf.dc()
        } else {
            hdc
        };

        self.hits.clear();
        self.kv_tooltips.clear();
        let dark = self.config.dark_mode;
        let dpi = self.dpi();
        let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
        let pal = build_detail_palette(dark, self.is_red_up());

        unsafe {
            SetBkMode(dc, TRANSPARENT as i32);
            let bg_br = CreateSolidBrush(pal.bg_col);
            let full_rc = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            FillRect(dc, &full_rc, bg_br);
            DeleteObject(bg_br as _);
        }

        let pad = sc(14);
        let top_y = sc(12);
        let (cur_price, prev_close) = self.paint_header(dc, w, pad, top_y, &pal, dark);

        let vlayout = compute_detail_vertical_layout_for_mode(h, dpi, self.is_index);
        self.paint_chart_section(dc, w, pad, &vlayout, prev_close, &pal, dark);
        self.paint_bottom_cards(dc, w, pad, &vlayout, cur_price, prev_close, &pal, dark);
        self.paint_footer(dc, w, pad, &vlayout, &pal);
        self.paint_kv_tooltip(dc, w, h, pad, &pal, dark);

        // 輸出雙緩衝至視窗
        if !self.backbuf.dc().is_null() {
            unsafe {
                BitBlt(hdc, 0, 0, w, h, self.backbuf.dc(), 0, 0, SRCCOPY);
            }
        }
    }

    fn paint_header(
        &mut self,
        dc: HDC,
        w: i32,
        pad: i32,
        top_y: i32,
        pal: &ChartPalette,
        dark: bool,
    ) -> (Option<f64>, Option<f64>) {
        let lang = self.lang();
        let dpi = self.dpi();
        let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
        let ChartPalette {
            card_border,
            text_primary,
            text_muted,
            cyan_col,
            blue_col,
            ..
        } = *pal;

        // ─── 1. 頂部摘要列 ───
        // 右側按鈕（從右往左排版）
        let btn_h = sc(26);
        let mut rx = w - pad;

        // 網頁 ↗ 按鈕
        let web_w = pill_width_for_text(
            dc,
            lang.btn_web_link(),
            self.fonts.small_bold,
            sc(18),
            sc(58),
        );
        let web_rc = RECT {
            left: rx - web_w,
            top: top_y,
            right: rx,
            bottom: top_y + btn_h,
        };
        let web_hover = matches!(self.hover_target, Some(DetailHitTarget::OpenWeb));
        draw_pill(
            dc,
            &web_rc,
            sc(6),
            if web_hover {
                if dark {
                    rgb(45, 55, 72)
                } else {
                    rgb(226, 232, 240)
                }
            } else {
                if dark {
                    rgb(30, 36, 48)
                } else {
                    rgb(241, 245, 249)
                }
            },
            card_border,
            lang.btn_web_link(),
            text_primary,
            self.fonts.small_bold,
        );
        self.hits.push(DetailHitRect {
            rect: web_rc,
            target: DetailHitTarget::OpenWeb,
        });
        rx -= web_w + sc(6);

        // 手動刷新按鈕（青藍色）
        let ref_w = sc(30);
        let ref_rc = RECT {
            left: rx - ref_w,
            top: top_y,
            right: rx,
            bottom: top_y + btn_h,
        };
        let ref_hover = matches!(self.hover_target, Some(DetailHitTarget::RefreshNow));
        draw_pill(
            dc,
            &ref_rc,
            sc(6),
            if ref_hover {
                if dark {
                    rgb(18, 72, 96)
                } else {
                    rgb(186, 230, 253)
                }
            } else {
                if dark {
                    rgb(14, 58, 77)
                } else {
                    rgb(224, 242, 254)
                }
            },
            if dark {
                rgb(2, 132, 199)
            } else {
                rgb(56, 189, 248)
            },
            lang.btn_refresh_icon(),
            cyan_col,
            self.fonts.small_bold,
        );
        self.hits.push(DetailHitRect {
            rect: ref_rc,
            target: DetailHitTarget::RefreshNow,
        });
        rx -= ref_w + sc(8);

        // 30s / 5m / 10m 刷新選項
        for choice in RefreshChoice::all().iter().rev() {
            let cw = sc(36);
            let crc = RECT {
                left: rx - cw,
                top: top_y,
                right: rx,
                bottom: top_y + btn_h,
            };
            let active = self.refresh_choice == *choice;
            let hov = matches!(self.hover_target, Some(DetailHitTarget::RefreshChoice(c)) if c == *choice);
            let fill = if active {
                rgb(37, 99, 235)
            } else if hov {
                if dark {
                    rgb(45, 55, 72)
                } else {
                    rgb(226, 232, 240)
                }
            } else {
                if dark {
                    rgb(30, 36, 48)
                } else {
                    rgb(241, 245, 249)
                }
            };
            let border = if active {
                rgb(59, 130, 246)
            } else {
                card_border
            };
            let fg = if active {
                rgb(255, 255, 255)
            } else {
                text_muted
            };
            draw_pill(
                dc,
                &crc,
                sc(6),
                fill,
                border,
                choice.label(),
                fg,
                self.fonts.small_bold,
            );
            self.hits.push(DetailHitRect {
                rect: crc,
                target: DetailHitTarget::RefreshChoice(*choice),
            });
            rx -= cw + sc(4);
        }

        // 左側：市場徽章 + 代碼名稱 + 開/休市標記 + 現價與漲跌
        let mut lx = pad;
        let mkt_w = sc(30);
        let mkt_rc = RECT {
            left: lx,
            top: top_y + sc(3),
            right: lx + mkt_w,
            bottom: top_y + sc(23),
        };
        let (mkt_bg, mkt_bd, mkt_fg) = match self.item.market {
            Market::Tw => (
                if dark {
                    rgb(30, 58, 95)
                } else {
                    rgb(219, 234, 254)
                },
                rgb(37, 99, 235),
                blue_col,
            ),
            Market::Us => (
                if dark {
                    rgb(49, 46, 129)
                } else {
                    rgb(224, 231, 255)
                },
                rgb(99, 102, 241),
                if dark {
                    rgb(165, 180, 252)
                } else {
                    rgb(79, 70, 229)
                },
            ),
        };
        draw_pill(
            dc,
            &mkt_rc,
            sc(5),
            mkt_bg,
            mkt_bd,
            self.item.market.badge(),
            mkt_fg,
            self.fonts.badge,
        );
        lx += mkt_w + sc(8);

        let disp_name = self.preferred_display_name();
        let shown_sym = if self.is_index {
            crate::config::display_symbol(&self.item.symbol)
        } else {
            self.item.symbol.to_uppercase()
        };
        let title_str = if disp_name.is_empty()
            || disp_name.eq_ignore_ascii_case(&self.item.symbol)
            || disp_name.eq_ignore_ascii_case(&shown_sym)
        {
            shown_sym
        } else {
            format!("{shown_sym} {disp_name}")
        };

        let title_max_r = (rx - sc(10)).max(lx + sc(80));
        if self.is_index {
            let ro_txt = lang.index_readonly_badge();
            let ro_w = pill_width_for_text(dc, ro_txt, self.fonts.badge, sc(14), sc(42));
            let ro_gap = sc(6);
            let avail_for_title = (title_max_r - lx - ro_w - ro_gap).max(sc(40));
            let title_meas_w = measure_text_width_gdi(dc, &title_str, self.fonts.title);
            let actual_title_w = title_meas_w.min(avail_for_title);
            let title_rc = RECT {
                left: lx,
                top: top_y,
                right: lx + actual_title_w,
                bottom: top_y + sc(26),
            };
            draw_text_rect(
                dc,
                &title_str,
                &title_rc,
                text_primary,
                self.fonts.title,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
            let ro_left = title_rc.right + ro_gap;
            if ro_left + ro_w <= title_max_r {
                let ro_rc = RECT {
                    left: ro_left,
                    top: top_y + sc(4),
                    right: ro_left + ro_w,
                    bottom: top_y + sc(22),
                };
                let ro_bg = if dark {
                    rgb(33, 40, 54)
                } else {
                    rgb(235, 240, 247)
                };
                draw_pill(
                    dc,
                    &ro_rc,
                    sc(5),
                    ro_bg,
                    card_border,
                    ro_txt,
                    text_muted,
                    self.fonts.badge,
                );
            }
        } else {
            let title_rc = RECT {
                left: lx,
                top: top_y,
                right: title_max_r,
                bottom: top_y + sc(26),
            };
            draw_text_rect(
                dc,
                &title_str,
                &title_rc,
                text_primary,
                self.fonts.title,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }

        // 第二行：現價 + 漲跌 + 開休市徽章
        let row2_y = top_y + sc(30);
        let (cur_price, prev_close, chg, pct) = if let Some(c) = &self.chart {
            (
                Some(c.price),
                Some(c.prev_close),
                c.change,
                c.change_percent,
            )
        } else if let Some(q) = &self.initial_quote {
            (
                Some(q.price),
                Some(q.prev_close),
                q.change,
                q.change_percent,
            )
        } else {
            (None, None, 0.0, 0.0)
        };
        let dec = self.price_decimals();
        let valid_cur = cur_price.filter(|p| p.is_finite());
        let price_str = valid_cur.map_or("--".to_string(), |p| format_number(p, dec));
        let p_col = if valid_cur.is_none() {
            text_muted
        } else {
            crate::win32_util::price_fg_color(dark, self.is_red_up(), chg)
        };

        let chg_str = if valid_cur.is_some() && chg.is_finite() {
            let sign = crate::win32_util::price_change_sign(chg);
            let pct_str = format_pct_value(pct, crate::win32_util::norm_zero_pct(pct) > 0.0);
            format!("{sign}{} ({pct_str})", format_number(chg, dec))
        } else {
            "--".to_string()
        };

        let (st_label, st_bg, st_fg) = self.market_status_badge();
        let st_w = pill_width_for_text(dc, st_label, self.fonts.badge, sc(18), sc(68));
        let st_rc = RECT {
            left: w - pad - st_w,
            top: row2_y + sc(3),
            right: w - pad,
            bottom: row2_y + sc(23),
        };
        draw_pill(
            dc,
            &st_rc,
            sc(10),
            st_bg,
            st_bg,
            st_label,
            st_fg,
            self.fonts.badge,
        );

        let avail_right = (st_rc.left - sc(10)).max(pad + sc(40));
        let avail_w = (avail_right - pad).max(sc(40));
        let gap_pc = sc(10);
        let price_w_lg = measure_text_width_gdi(dc, &price_str, self.fonts.price);
        let chg_w_lg = measure_text_width_gdi(dc, &chg_str, self.fonts.change);
        let (p_font, c_font, raw_p_w) = if price_w_lg + gap_pc + chg_w_lg <= avail_w {
            (self.fonts.price, self.fonts.change, price_w_lg)
        } else {
            (
                self.fonts.title,
                self.fonts.small_bold,
                measure_text_width_gdi(dc, &price_str, self.fonts.title),
            )
        };
        let actual_price_w = raw_p_w.min((avail_w - sc(40)).max(sc(30))).min(avail_w);
        let price_rc = RECT {
            left: pad,
            top: row2_y,
            right: pad + actual_price_w,
            bottom: row2_y + sc(26),
        };
        draw_text_fit(
            dc,
            &price_str,
            &price_rc,
            p_col,
            &[p_font, self.fonts.title, self.fonts.body_bold],
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let chg_left = (price_rc.right + gap_pc).min(avail_right);
        let chg_rc = RECT {
            left: chg_left,
            top: row2_y + sc(2),
            right: avail_right,
            bottom: row2_y + sc(24),
        };
        if chg_rc.right > chg_rc.left {
            draw_text_fit(
                dc,
                &chg_str,
                &chg_rc,
                p_col,
                &[c_font, self.fonts.small_bold, self.fonts.badge],
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }

        (cur_price, prev_close)
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_chart_section(
        &mut self,
        dc: HDC,
        w: i32,
        pad: i32,
        vlayout: &DetailVerticalLayout,
        prev_close: Option<f64>,
        pal: &ChartPalette,
        dark: bool,
    ) {
        let lang = self.lang();
        let dpi = self.dpi();
        let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
        let dec = self.price_decimals();
        let ChartPalette {
            card_bg,
            card_border,
            text_muted,
            ..
        } = *pal;

        // ─── 2. 中央當日走勢折線圖 + 成交量副圖 ───
        let chart_bottom = vlayout.chart_bottom;
        let chart_rc = RECT {
            left: pad,
            top: vlayout.chart_top,
            right: w - pad,
            bottom: chart_bottom,
        };
        draw_round_card(dc, &chart_rc, sc(10), card_bg, card_border);

        // 十字查價列
        let readout_rc = RECT {
            left: chart_rc.left + sc(12),
            top: chart_rc.top + sc(8),
            right: chart_rc.right - sc(12),
            bottom: chart_rc.top + sc(26),
        };
        if let (Some(c), Some(idx)) = (&self.chart, self.hover_point_idx)
            && let Some(pt) = c.points.get(idx)
            && pt.price.is_finite()
        {
            let has_pc = c.prev_close.is_finite() && c.prev_close > 0.0;
            let valid_open = c.open.filter(|o| o.is_finite() && *o > 0.0);
            let (chg_disp, pct_disp, col) = if has_pc {
                let d_chg = pt.price - c.prev_close;
                let d_pct = (d_chg / c.prev_close) * 100.0;
                let sgn = crate::win32_util::price_change_sign(d_chg);
                let col = crate::win32_util::price_fg_color(dark, self.is_red_up(), d_chg);
                (
                    format!("{sgn}{}", format_number(d_chg, dec)),
                    format_pct_value(d_pct, crate::win32_util::norm_zero_pct(d_pct) > 0.0),
                    col,
                )
            } else {
                let col = valid_open.map_or_else(
                    || crate::win32_util::price_fg_color(dark, self.is_red_up(), 0.0),
                    |op| crate::win32_util::price_fg_color(dark, self.is_red_up(), pt.price - op),
                );
                ("--".to_string(), "--".to_string(), col)
            };
            let msg = format!(
                "{}   {} {}   {} {} ({})   {} {}",
                chart_axis::format_ts_hm_for_market(self.item.market, pt.ts),
                lang.crosshair_price(),
                format_number(pt.price, dec),
                lang.crosshair_change(),
                chg_disp,
                pct_disp,
                lang.crosshair_vol(),
                format_compact_volume(pt.volume, lang)
            );
            draw_text_fit(
                dc,
                &msg,
                &readout_rc,
                col,
                &[self.fonts.small_bold, self.fonts.badge],
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        } else if let Some(err) = &self.last_error {
            let err_col = if dark {
                rgb(248, 113, 113)
            } else {
                rgb(220, 38, 38)
            };
            let summary = err.summary(lang);
            draw_text_rect(
                dc,
                &summary,
                &readout_rc,
                err_col,
                self.fonts.small,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        } else if self.loading {
            draw_text_rect(
                dc,
                lang.chart_loading(),
                &readout_rc,
                text_muted,
                self.fonts.small,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }

        // 繪圖區域計算（依 Y 軸數值實際寬度動態預留）
        let mut axis_w = sc(64);
        if let Some(c) = &self.chart
            && !c.points.is_empty()
        {
            let (min_p, max_p, _) = chart_price_bounds(c, prev_close.unwrap_or(c.prev_close));
            let w_max =
                measure_text_width_gdi(dc, &format_number(max_p, dec), self.fonts.small_bold);
            let w_min =
                measure_text_width_gdi(dc, &format_number(min_p, dec), self.fonts.small_bold);
            let w_vol = measure_text_width_gdi(dc, lang.chart_volume(), self.fonts.small);
            let w_tz =
                measure_text_width_gdi(dc, self.chart_timezone_label(c), self.fonts.small_bold);
            let max_lbl_w = w_max.max(w_min).max(w_vol).max(w_tz);
            let max_axis_cap = ((chart_rc.right - chart_rc.left) / 3).max(sc(64));
            axis_w = (max_lbl_w + sc(12)).clamp(sc(52), max_axis_cap);
        }
        let plot_l = chart_rc.left + sc(12);
        let plot_r = (chart_rc.right - axis_w - sc(8)).max(plot_l + sc(100));
        let plot_t = vlayout.plot_t;
        let _total_plot_h = vlayout.total_plot_h;
        let line_b = vlayout.line_b;
        let vol_t = vlayout.vol_t;
        let vol_b = vlayout.vol_b;
        let geom = PlotGeom {
            plot_l,
            plot_r,
            plot_t,
            line_b,
            vol_t,
            vol_b,
            axis_w,
        };

        self.plot_rect = RECT {
            left: plot_l,
            top: plot_t,
            right: plot_r,
            bottom: vol_b,
        };

        if let Some(c) = &self.chart {
            if c.points.is_empty() {
                draw_text_rect(
                    dc,
                    lang.chart_no_data(),
                    &self.plot_rect,
                    text_muted,
                    self.fonts.body,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
            } else {
                unsafe {
                    let saved_dc = SaveDC(dc);
                    IntersectClipRect(
                        dc,
                        chart_rc.left,
                        chart_rc.top,
                        chart_rc.right,
                        chart_rc.bottom,
                    );
                    self.paint_chart_data(
                        dc,
                        c,
                        prev_close.unwrap_or(c.prev_close),
                        &geom,
                        pal,
                        dark,
                    );
                    RestoreDC(dc, saved_dc);
                }
            }
        } else if self.loading {
            draw_text_rect(
                dc,
                lang.chart_loading(),
                &self.plot_rect,
                text_muted,
                self.fonts.body,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        } else if let Some(err) = &self.last_error {
            let err_col = if dark {
                rgb(248, 113, 113)
            } else {
                rgb(220, 38, 38)
            };
            let summary = err.summary(lang);
            draw_wrapped_centered_text(dc, &summary, &self.plot_rect, err_col, self.fonts.body);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_bottom_cards(
        &mut self,
        dc: HDC,
        w: i32,
        pad: i32,
        vlayout: &DetailVerticalLayout,
        cur_price: Option<f64>,
        prev_close: Option<f64>,
        pal: &ChartPalette,
        dark: bool,
    ) {
        let dpi = self.dpi();
        let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
        let ChartPalette {
            card_bg,
            card_border,
            ..
        } = *pal;

        // ─── 3. 底部詳情卡片（指數模式隱藏持股區塊，當日行情展開為全寬緊湊列） ───
        let cards_top = vlayout.cards_top;
        let cards_bot = vlayout.cards_bot;
        if self.is_index {
            let full_card = RECT {
                left: pad,
                top: cards_top,
                right: w - pad,
                bottom: cards_bot,
            };
            draw_round_card(dc, &full_card, sc(10), card_bg, card_border);
            self.paint_market_card(dc, &full_card, cur_price, prev_close, pal);
        } else {
            let gap = sc(10);
            let half_w = (w - pad * 2 - gap) / 2;

            // 左卡：當日行情
            let left_card = RECT {
                left: pad,
                top: cards_top,
                right: pad + half_w,
                bottom: cards_bot,
            };
            draw_round_card(dc, &left_card, sc(10), card_bg, card_border);
            self.paint_market_card(dc, &left_card, cur_price, prev_close, pal);

            // 右卡：持股與損益
            let right_card = RECT {
                left: left_card.right + gap,
                top: cards_top,
                right: w - pad,
                bottom: cards_bot,
            };
            draw_round_card(dc, &right_card, sc(10), card_bg, card_border);
            self.paint_position_card(dc, &right_card, cur_price, pal, dark);
        }
    }

    fn paint_footer(
        &self,
        dc: HDC,
        w: i32,
        pad: i32,
        vlayout: &DetailVerticalLayout,
        pal: &ChartPalette,
    ) {
        let lang = self.lang();
        let dpi = self.dpi();
        let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;

        // ─── 4. 底部狀態列 ───
        let foot_top = vlayout.foot_top;
        let foot_bot = vlayout.foot_bot;
        let src_text = if let Some(c) = &self.chart {
            lang.detail_footer_source(c.source, &c.updated_at)
        } else if let Some(q) = &self.initial_quote {
            lang.detail_footer_source(q.source, &q.updated_at)
        } else {
            lang.detail_footer_source("Yahoo", "--:--:--")
        };
        let esc_txt = lang.esc_to_close();
        let esc_w = pill_width_for_text(dc, esc_txt, self.fonts.small, sc(10), sc(120));
        let foot_l_rc = RECT {
            left: pad + sc(2),
            top: foot_top,
            right: (w - pad - esc_w).max(pad + sc(42)),
            bottom: foot_bot,
        };
        draw_text_rect(
            dc,
            &src_text,
            &foot_l_rc,
            pal.text_dim,
            self.fonts.small,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        let foot_r_rc = RECT {
            left: w - pad - esc_w,
            top: foot_top,
            right: w - pad - sc(2),
            bottom: foot_bot,
        };
        draw_text_rect(
            dc,
            esc_txt,
            &foot_r_rc,
            pal.text_dim,
            self.fonts.small,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
        );
    }

    fn paint_kv_tooltip(&self, dc: HDC, w: i32, h: i32, pad: i32, pal: &ChartPalette, dark: bool) {
        // ─── 5. 滑鼠懸停完整數值 Tooltip（繪於所有卡片與圖表之上） ───
        if let Some((ref anchor, ref tip_text)) = self.hover_kv_tooltip {
            let dpi = self.dpi();
            let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
            let tip_pad_x = sc(10);
            let raw_tip_w = measure_text_width_gdi(dc, tip_text, self.fonts.small) + tip_pad_x * 2;
            let max_tip_w = (w - pad * 2).max(sc(60));
            let box_w = raw_tip_w.min(max_tip_w).max(sc(40));
            let box_h = sc(24);
            let anchor_cx = (anchor.left + anchor.right) / 2;
            let box_x = (anchor_cx - box_w / 2).clamp(pad, (w - pad - box_w).max(pad));
            let gap_tip = sc(4);
            let box_y = if anchor.top - gap_tip - box_h >= pad {
                anchor.top - gap_tip - box_h
            } else {
                (anchor.bottom + gap_tip).min((h - pad - box_h).max(pad))
            };
            let tip_rc = RECT {
                left: box_x,
                top: box_y,
                right: box_x + box_w,
                bottom: box_y + box_h,
            };
            let tip_bg = if dark {
                rgb(30, 37, 50)
            } else {
                rgb(252, 253, 255)
            };
            let tip_bd = if dark {
                rgb(71, 85, 105)
            } else {
                rgb(148, 163, 184)
            };
            draw_round_card(dc, &tip_rc, sc(6), tip_bg, tip_bd);
            let tip_text_rc = RECT {
                left: tip_rc.left + tip_pad_x,
                top: tip_rc.top,
                right: tip_rc.right - tip_pad_x,
                bottom: tip_rc.bottom,
            };
            draw_text_rect(
                dc,
                tip_text,
                &tip_text_rc,
                pal.text_primary,
                self.fonts.small,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }
    }

    pub(super) fn paint_chart_data(
        &self,
        dc: HDC,
        chart: &IntradayChartData,
        prev_close: f64,
        geom: &PlotGeom,
        pal: &ChartPalette,
        dark: bool,
    ) {
        let (min_p, max_p, has_prev_close) = chart_price_bounds(chart, prev_close);
        let ref_close = if has_prev_close {
            Some(prev_close)
        } else {
            chart
                .open
                .filter(|o| o.is_finite() && *o > 0.0)
                .or_else(|| {
                    self.initial_quote
                        .as_ref()
                        .and_then(|q| q.open)
                        .filter(|o| o.is_finite() && *o > 0.0)
                })
        };
        let max_vol = chart
            .points
            .iter()
            .filter(|pt| pt.price.is_finite())
            .map(|pt| pt.volume)
            .max()
            .unwrap_or(1)
            .max(1);
        let axis = resolve_chart_time_axis(
            self.item.market,
            chart,
            self.config.include_us_extended && !self.is_index,
        );
        let ctx = ChartPaintCtx {
            chart,
            geom: *geom,
            pal: *pal,
            dark,
            axis: &axis,
            line_h: (geom.line_b - geom.plot_t).max(1),
            plot_w: (geom.plot_r - geom.plot_l).max(1),
            max_p,
            range: (max_p - min_p).max(0.0001),
            has_prev_close,
            ref_close,
            max_vol,
        };

        // 建立折線點座標與填色多邊形（依完整開市時間軸映射，盤中自然向右增長，先過濾非有限數點位）
        let valid_pts: Vec<(usize, POINT, &crate::quote::IntradayPoint)> = chart
            .points
            .iter()
            .enumerate()
            .filter(|(_, p)| p.price.is_finite())
            .map(|(orig_idx, p)| {
                let x = ts_to_plot_x(p.ts, axis.start_ts, axis.end_ts, geom.plot_l, ctx.plot_w);
                (
                    orig_idx,
                    POINT {
                        x,
                        y: ctx.price_to_y(p.price),
                    },
                    p,
                )
            })
            .collect();
        let prev_y = if has_prev_close {
            ctx.price_to_y(prev_close)
        } else {
            geom.line_b
        };

        // 水平網格、右側價格軸、正規開收盤標記與底部時間軸刻度
        self.draw_grid_and_axes(dc, &ctx);
        // 走勢折線與昨收上下分界填色（含昨收虛線標籤與盤中最新端點圓點）
        self.draw_price_polyline_and_fill(dc, &ctx, prev_close, &valid_pts, prev_y);
        // 成交量副圖柱狀
        self.draw_volume_bars(dc, &ctx, &valid_pts);
        // 十字準線與右側價格膠囊
        self.draw_crosshair_readout(dc, &ctx, &valid_pts);
    }

    /// 繪製水平網格、右側價格軸、成交量分隔線與底部時間軸刻度（含右下角時區標示）
    pub(super) fn draw_grid_and_axes(&self, dc: HDC, ctx: &ChartPaintCtx) {
        let PlotGeom {
            plot_l,
            plot_r,
            plot_t,
            line_b,
            vol_t,
            vol_b,
            axis_w,
        } = ctx.geom;
        let ChartPalette {
            grid_col,
            div_col,
            text_muted,
            text_dim,
            ..
        } = ctx.pal;
        let sc = |px: i32| self.sc(px);
        let lang = self.lang();
        let dec = self.price_decimals();
        let line_h = ctx.line_h;
        let plot_w = ctx.plot_w;
        let axis = ctx.axis;
        let max_p = ctx.max_p;
        let range = ctx.range;

        unsafe {
            // 水平網格與右側價格軸
            let gpen = CreatePen(PS_SOLID, 1, grid_col);
            let old_pen = SelectObject(dc, gpen as _);
            for i in 0..=4 {
                let gy = plot_t + (line_h * i) / 4;
                MoveToEx(dc, plot_l, gy, ptr::null_mut());
                LineTo(dc, plot_r, gy);
                let val = max_p - range * (i as f64 / 4.0);
                let ax_rc = RECT {
                    left: plot_r + sc(6),
                    top: gy - sc(8),
                    right: plot_r + axis_w,
                    bottom: gy + sc(8),
                };
                draw_text_fit(
                    dc,
                    &format_number(val, dec),
                    &ax_rc,
                    text_muted,
                    &[self.fonts.small, self.fonts.badge],
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }
            SelectObject(dc, old_pen);
            DeleteObject(gpen as _);
        }

        // 美股開啟盤前盤後時，以細淡垂直虛線與小標區隔正規開盤（09:30）與正規收盤（16:00）
        self.draw_regular_session_markers(dc, ctx);

        unsafe {
            // K/折線與成交量分隔線
            if vol_t - line_b >= 2 {
                let div_y = (line_b + vol_t) / 2;
                let dpen = CreatePen(PS_SOLID, 1, div_col);
                let old_pen = SelectObject(dc, dpen as _);
                MoveToEx(dc, plot_l, div_y, ptr::null_mut());
                LineTo(dc, plot_r, div_y);
                SelectObject(dc, old_pen);
                DeleteObject(dpen as _);
            }
            if vol_b - vol_t >= sc(10) {
                let vol_lbl_rc = RECT {
                    left: plot_r + sc(6),
                    top: vol_t,
                    right: plot_r + axis_w,
                    bottom: (vol_t + sc(16)).min(vol_b),
                };
                draw_text_rect(
                    dc,
                    lang.chart_volume(),
                    &vol_lbl_rc,
                    text_dim,
                    self.fonts.small,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }
        }

        // 底部完整開市時間軸刻度（依語意時間點定位，附窄視窗防重疊保護）
        let time_y = vol_b + sc(3);
        let tick_count = axis.ticks.len();
        if tick_count >= 2 {
            let min_gap = sc(6);
            let last_lbl = &axis.ticks[tick_count - 1].1;
            let last_w = measure_text_width_gdi(dc, last_lbl, self.fonts.small).max(sc(34));
            let last_left_bound = (plot_r - last_w - min_gap).max(plot_l);
            let mut prev_right_edge = plot_l - min_gap;

            for (t, (ts, lbl)) in axis.ticks.iter().enumerate() {
                let lbl_w = measure_text_width_gdi(dc, lbl, self.fonts.small).max(sc(34));
                let tw = lbl_w + sc(4);
                let (trc, align) = if t == 0 {
                    let r = (plot_l + tw).min(plot_r);
                    prev_right_edge = r;
                    (
                        RECT {
                            left: plot_l,
                            top: time_y,
                            right: r,
                            bottom: time_y + sc(16),
                        },
                        DT_LEFT,
                    )
                } else if t == tick_count - 1 {
                    (
                        RECT {
                            left: (plot_r - tw).max(plot_l),
                            top: time_y,
                            right: plot_r,
                            bottom: time_y + sc(16),
                        },
                        DT_RIGHT,
                    )
                } else {
                    let tx = ts_to_plot_x(*ts, axis.start_ts, axis.end_ts, plot_l, plot_w);
                    let l = (tx - tw / 2).max(plot_l);
                    let r = (l + tw).min(plot_r);
                    if l < prev_right_edge + min_gap || r > last_left_bound {
                        continue;
                    }
                    prev_right_edge = r;
                    (
                        RECT {
                            left: l,
                            top: time_y,
                            right: r,
                            bottom: time_y + sc(16),
                        },
                        DT_CENTER,
                    )
                };
                draw_text_rect(
                    dc,
                    lbl,
                    &trc,
                    text_muted,
                    self.fonts.small,
                    align | DT_VCENTER | DT_SINGLELINE,
                );
            }
        } else if let Some((_, lbl)) = axis.ticks.first() {
            let trc = RECT {
                left: plot_l,
                top: time_y,
                right: (plot_l + sc(48)).min(plot_r),
                bottom: time_y + sc(16),
            };
            draw_text_rect(
                dc,
                lbl,
                &trc,
                text_muted,
                self.fonts.small,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }

        // 右下角時區標示（粗體，對齊右側價格／成交量欄，與時間刻度保留安全間距不重疊）
        let tz_lbl = self.chart_timezone_label(ctx.chart);
        let tz_rc = RECT {
            left: plot_r + sc(6),
            top: time_y,
            right: plot_r + axis_w,
            bottom: time_y + sc(16),
        };
        draw_text_fit(
            dc,
            tz_lbl,
            &tz_rc,
            text_muted,
            &[self.fonts.small_bold, self.fonts.badge],
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
    }

    /// 美股開啟盤前盤後時，以細淡垂直虛線與小標區隔正規開盤（09:30）與正規收盤（16:00）
    pub(super) fn draw_regular_session_markers(&self, dc: HDC, ctx: &ChartPaintCtx) {
        let PlotGeom {
            plot_l,
            plot_r,
            plot_t,
            vol_b,
            ..
        } = ctx.geom;
        let ChartPalette { text_dim, .. } = ctx.pal;
        let sc = |px: i32| self.sc(px);
        let lang = self.lang();
        let plot_w = ctx.plot_w;
        let axis = ctx.axis;
        let dark = ctx.dark;

        let Some((reg_s, reg_e)) = axis.us_regular_bounds else {
            return;
        };
        let sep_col = if dark {
            rgb(62, 74, 96)
        } else {
            rgb(203, 213, 225)
        };
        let rx_open = ts_to_plot_x(reg_s, axis.start_ts, axis.end_ts, plot_l, plot_w);
        let rx_close = ts_to_plot_x(reg_e, axis.start_ts, axis.end_ts, plot_l, plot_w);
        unsafe {
            let spen = CreatePen(PS_DOT, 1, sep_col);
            let old_pen = SelectObject(dc, spen as _);
            for sx in [rx_open, rx_close] {
                if sx > plot_l + sc(4) && sx < plot_r - sc(4) {
                    MoveToEx(dc, sx, plot_t, ptr::null_mut());
                    LineTo(dc, sx, vol_b);
                }
            }
            SelectObject(dc, old_pen);
            DeleteObject(spen as _);
        }

        let open_lbl = lang.chart_regular_open();
        let close_lbl = lang.chart_regular_close();
        let open_w = measure_text_width_gdi(dc, open_lbl, self.fonts.badge);
        let close_w = measure_text_width_gdi(dc, close_lbl, self.fonts.badge);
        let lbl_pad = sc(4);
        let lbl_top = plot_t + sc(2);
        let lbl_bot = lbl_top + sc(14);
        // 優先靠虛線右側顯示；若與下條虛線或右邊界衝突則略過或改置左側
        if rx_open + lbl_pad + open_w <= (rx_close - lbl_pad).min(plot_r) {
            let rc = RECT {
                left: rx_open + lbl_pad,
                top: lbl_top,
                right: (rx_open + lbl_pad + open_w + sc(2)).min(plot_r),
                bottom: lbl_bot,
            };
            draw_text_rect(
                dc,
                open_lbl,
                &rc,
                text_dim,
                self.fonts.badge,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }
        if rx_close + lbl_pad + close_w <= plot_r {
            let rc = RECT {
                left: rx_close + lbl_pad,
                top: lbl_top,
                right: (rx_close + lbl_pad + close_w + sc(2)).min(plot_r),
                bottom: lbl_bot,
            };
            draw_text_rect(
                dc,
                close_lbl,
                &rc,
                text_dim,
                self.fonts.badge,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        } else if rx_close - lbl_pad - close_w >= rx_open + lbl_pad + open_w + sc(6) {
            let rc = RECT {
                left: rx_close - lbl_pad - close_w - sc(2),
                top: lbl_top,
                right: rx_close - lbl_pad,
                bottom: lbl_bot,
            };
            draw_text_rect(
                dc,
                close_lbl,
                &rc,
                text_dim,
                self.fonts.badge,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
            );
        }
    }

    /// 繪製走勢折線與昨收上下分界填色（含昨收虛線標籤與盤中最新端點圓點）
    pub(super) fn draw_price_polyline_and_fill(
        &self,
        dc: HDC,
        ctx: &ChartPaintCtx,
        prev_close: f64,
        valid_pts: &[(usize, POINT, &crate::quote::IntradayPoint)],
        prev_y: i32,
    ) {
        let PlotGeom {
            plot_l,
            plot_r,
            plot_t,
            line_b,
            ..
        } = ctx.geom;
        let ChartPalette {
            amber_col,
            up_col,
            down_col,
            up_fill,
            down_fill,
            ..
        } = ctx.pal;
        let sc = |px: i32| self.sc(px);
        let lang = self.lang();
        let dec = self.price_decimals();
        let dark = ctx.dark;
        let has_prev_close = ctx.has_prev_close;

        let n = valid_pts.len();
        let mut poly_pts: Vec<POINT> = Vec::with_capacity(n + 2);
        poly_pts.extend(valid_pts.iter().map(|(_, pt, _)| *pt));
        if let (Some(&first), Some(&last)) = (poly_pts.first(), poly_pts.last()) {
            poly_pts.push(POINT {
                x: last.x,
                y: prev_y,
            });
            poly_pts.push(POINT {
                x: first.x,
                y: prev_y,
            });
        }
        let pts = &poly_pts[..n];

        let stroke_w = sc(2).max(2);
        unsafe {
            // 1) 昨收以上（漲）
            let saved_above = SaveDC(dc);
            IntersectClipRect(
                dc,
                plot_l,
                plot_t - stroke_w,
                plot_r + 1,
                prev_y.max(plot_t),
            );
            if poly_pts.len() >= 3 {
                let br = CreateSolidBrush(up_fill);
                let np = CreatePen(PS_SOLID, 0, up_fill);
                let obr = SelectObject(dc, br as _);
                let opn = SelectObject(dc, np as _);
                Polygon(dc, poly_pts.as_ptr(), poly_pts.len() as i32);
                SelectObject(dc, obr);
                SelectObject(dc, opn);
                DeleteObject(br as _);
                DeleteObject(np as _);
            }
            if pts.len() >= 2 {
                let pen = CreatePen(PS_SOLID, stroke_w, up_col);
                let opn = SelectObject(dc, pen as _);
                Polyline(dc, pts.as_ptr(), pts.len() as i32);
                SelectObject(dc, opn);
                DeleteObject(pen as _);
            }
            RestoreDC(dc, saved_above);

            // 2) 昨收以下（跌）
            let saved_below = SaveDC(dc);
            IntersectClipRect(
                dc,
                plot_l,
                prev_y.min(line_b),
                plot_r + 1,
                line_b + stroke_w,
            );
            if poly_pts.len() >= 3 {
                let br = CreateSolidBrush(down_fill);
                let np = CreatePen(PS_SOLID, 0, down_fill);
                let obr = SelectObject(dc, br as _);
                let opn = SelectObject(dc, np as _);
                Polygon(dc, poly_pts.as_ptr(), poly_pts.len() as i32);
                SelectObject(dc, obr);
                SelectObject(dc, opn);
                DeleteObject(br as _);
                DeleteObject(np as _);
            }
            if pts.len() >= 2 {
                let pen = CreatePen(PS_SOLID, stroke_w, down_col);
                let opn = SelectObject(dc, pen as _);
                Polyline(dc, pts.as_ptr(), pts.len() as i32);
                SelectObject(dc, opn);
                DeleteObject(pen as _);
            }
            RestoreDC(dc, saved_below);

            // 昨收虛線與標籤繪製於走勢填色與折線之上，避免被上層圖層遮擋
            if has_prev_close {
                let ppen = CreatePen(PS_DOT, 1, amber_col);
                let opn = SelectObject(dc, ppen as _);
                MoveToEx(dc, plot_l, prev_y, ptr::null_mut());
                LineTo(dc, plot_r, prev_y);
                SelectObject(dc, opn);
                DeleteObject(ppen as _);

                let prev_lbl = format!(
                    "{} {}",
                    lang.chart_prev_close(),
                    format_number(prev_close, dec)
                );
                let prev_lbl_y = if prev_y - sc(18) >= plot_t {
                    prev_y - sc(18)
                } else {
                    prev_y + sc(2)
                };
                let pad_x = sc(3);
                let text_w = measure_text_width_gdi(dc, &prev_lbl, self.fonts.small);
                let bg_w = (text_w + pad_x * 2).min((plot_r - plot_l - sc(8)).max(sc(40)));
                let bg_rc = RECT {
                    left: plot_l + sc(4),
                    top: prev_lbl_y,
                    right: plot_l + sc(4) + bg_w,
                    bottom: prev_lbl_y + sc(16),
                };
                let prev_bg = if dark {
                    rgb(16, 20, 27)
                } else {
                    rgb(255, 255, 255)
                };
                let bg_br = CreateSolidBrush(prev_bg);
                let bg_pen = CreatePen(PS_SOLID, 1, prev_bg);
                let obr = SelectObject(dc, bg_br as _);
                let opn = SelectObject(dc, bg_pen as _);
                let r = sc(3) * 2;
                RoundRect(dc, bg_rc.left, bg_rc.top, bg_rc.right, bg_rc.bottom, r, r);
                SelectObject(dc, obr);
                SelectObject(dc, opn);
                DeleteObject(bg_br as _);
                DeleteObject(bg_pen as _);

                let text_rc = RECT {
                    left: bg_rc.left + pad_x,
                    top: bg_rc.top,
                    right: (bg_rc.right - pad_x).max(bg_rc.left + pad_x),
                    bottom: bg_rc.bottom,
                };
                draw_text_rect(
                    dc,
                    &prev_lbl,
                    &text_rc,
                    amber_col,
                    self.fonts.small,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }

            // 盤中即時最新端點圓點（含淡光暈，強化向右推進感；開盤單點時也確保可見）
            if (self.is_market_open_for_timer() || n == 1)
                && let Some((_, lp, lpt)) = valid_pts.last()
            {
                let is_up = ctx.is_price_up(lpt.price);
                let dot_col = if is_up { up_col } else { down_col };
                let halo_col = blend_rgb(dot_col, ctx.pal.card_bg, 0.28);
                let r_halo = sc(6);
                let r_dot = sc(3);
                let hbr = CreateSolidBrush(halo_col);
                let hpen = CreatePen(PS_SOLID, 1, halo_col);
                let dbr = CreateSolidBrush(dot_col);
                let dpen = CreatePen(PS_SOLID, 1, dot_col);
                let obr = SelectObject(dc, hbr as _);
                let opn = SelectObject(dc, hpen as _);
                Ellipse(
                    dc,
                    lp.x - r_halo,
                    lp.y - r_halo,
                    lp.x + r_halo,
                    lp.y + r_halo,
                );
                SelectObject(dc, dbr as _);
                SelectObject(dc, dpen as _);
                Ellipse(dc, lp.x - r_dot, lp.y - r_dot, lp.x + r_dot, lp.y + r_dot);
                SelectObject(dc, obr);
                SelectObject(dc, opn);
                DeleteObject(hbr as _);
                DeleteObject(hpen as _);
                DeleteObject(dbr as _);
                DeleteObject(dpen as _);
            }
        }
    }

    /// 繪製成交量柱狀圖（依完整開市分鐘數計算固定柱寬，開盤初期不會過寬重疊）
    pub(super) fn draw_volume_bars(
        &self,
        dc: HDC,
        ctx: &ChartPaintCtx,
        valid_pts: &[(usize, POINT, &crate::quote::IntradayPoint)],
    ) {
        let PlotGeom {
            plot_l,
            plot_r,
            vol_t,
            vol_b,
            ..
        } = ctx.geom;
        let ChartPalette {
            up_col, down_col, ..
        } = ctx.pal;
        let plot_w = ctx.plot_w;
        let axis = ctx.axis;
        let max_vol = ctx.max_vol;

        // 成交量柱狀圖（依完整開市分鐘數計算固定柱寬，開盤初期不會過寬重疊）
        let vol_h = vol_b - vol_t;
        if vol_h <= 0 {
            return;
        }
        let expected_bars = ((axis.end_ts - axis.start_ts) / 60).max(1) as f32;
        let bar_w = ((plot_w as f32 / expected_bars) * 0.72).round().max(1.0) as i32;
        unsafe {
            let up_br = CreateSolidBrush(up_col);
            let down_br = CreateSolidBrush(down_col);
            for (_, pt, p) in valid_pts {
                if p.volume == 0 {
                    continue;
                }
                let vh = ((p.volume as f64 / max_vol as f64) * vol_h as f64)
                    .round()
                    .max(1.0) as i32;
                let cx = pt.x;
                let left = (cx - bar_w / 2).max(plot_l);
                let right = (cx + (bar_w - bar_w / 2).max(1)).min(plot_r).max(left + 1);
                let rc = RECT {
                    left,
                    top: vol_b - vh,
                    right,
                    bottom: vol_b,
                };
                FillRect(
                    dc,
                    &rc,
                    if ctx.is_price_up(p.price) {
                        up_br
                    } else {
                        down_br
                    },
                );
            }
            DeleteObject(up_br as _);
            DeleteObject(down_br as _);
        }
    }

    /// 繪製十字準線、圓點標記與右側價格膠囊
    pub(super) fn draw_crosshair_readout(
        &self,
        dc: HDC,
        ctx: &ChartPaintCtx,
        valid_pts: &[(usize, POINT, &crate::quote::IntradayPoint)],
    ) {
        let PlotGeom {
            plot_l,
            plot_r,
            plot_t,
            vol_b,
            axis_w,
            ..
        } = ctx.geom;
        let ChartPalette {
            up_col, down_col, ..
        } = ctx.pal;
        let sc = |px: i32| self.sc(px);
        let dec = self.price_decimals();
        let dark = ctx.dark;

        // 十字準線繪製
        if let Some(hidx) = self.hover_point_idx
            && let Some((_, hp, pt)) = valid_pts.iter().find(|(orig_idx, _, _)| *orig_idx == hidx)
        {
            let is_up = ctx.is_price_up(pt.price);
            let dot_col = if is_up { up_col } else { down_col };
            let cross_col = if dark {
                rgb(148, 163, 184)
            } else {
                rgb(100, 116, 139)
            };
            unsafe {
                let cpen = CreatePen(PS_DOT, 1, cross_col);
                let opn = SelectObject(dc, cpen as _);
                MoveToEx(dc, hp.x, plot_t, ptr::null_mut());
                LineTo(dc, hp.x, vol_b);
                MoveToEx(dc, plot_l, hp.y, ptr::null_mut());
                LineTo(dc, plot_r, hp.y);
                SelectObject(dc, opn);
                DeleteObject(cpen as _);

                // 圓點標記
                let r_outer = sc(5);
                let r_inner = sc(3);
                let wbr = CreateSolidBrush(rgb(255, 255, 255));
                let dbr = CreateSolidBrush(dot_col);
                let np = CreatePen(PS_SOLID, 1, dot_col);
                let obr = SelectObject(dc, wbr as _);
                let opn2 = SelectObject(dc, np as _);
                Ellipse(
                    dc,
                    hp.x - r_outer,
                    hp.y - r_outer,
                    hp.x + r_outer,
                    hp.y + r_outer,
                );
                SelectObject(dc, dbr as _);
                Ellipse(
                    dc,
                    hp.x - r_inner,
                    hp.y - r_inner,
                    hp.x + r_inner,
                    hp.y + r_inner,
                );
                SelectObject(dc, obr);
                SelectObject(dc, opn2);
                DeleteObject(wbr as _);
                DeleteObject(dbr as _);
                DeleteObject(np as _);
            }

            // 右側價格膠囊
            let pill_bg = if is_up == self.is_red_up() {
                if dark {
                    rgb(127, 29, 29)
                } else {
                    rgb(220, 38, 38)
                }
            } else {
                if dark {
                    rgb(20, 83, 45)
                } else {
                    rgb(22, 163, 74)
                }
            };
            let prc = RECT {
                left: plot_r + sc(4),
                top: hp.y - sc(10),
                right: plot_r + axis_w + sc(4),
                bottom: hp.y + sc(10),
            };
            draw_pill(
                dc,
                &prc,
                sc(4),
                pill_bg,
                dot_col,
                &format_number(pt.price, dec),
                rgb(255, 255, 255),
                self.fonts.small_bold,
            );
        }
    }

    pub(super) fn paint_market_card(
        &mut self,
        dc: HDC,
        card: &RECT,
        cur_price: Option<f64>,
        prev_close: Option<f64>,
        pal: &ChartPalette,
    ) {
        let ChartPalette {
            text_primary,
            text_muted,
            div_col,
            up_col,
            down_col,
            ..
        } = *pal;
        let sc = |px: i32| self.sc(px);
        let lang = self.lang();
        let dec = self.price_decimals();

        let title_rc = RECT {
            left: card.left + sc(14),
            top: card.top + sc(10),
            right: card.right - sc(14),
            bottom: card.top + sc(30),
        };
        let is_open = self.is_market_open_for_timer();
        let card_title = if is_open {
            lang.detail_market_card()
        } else {
            lang.detail_market_card_closed()
        };
        draw_text_rect(
            dc,
            card_title,
            &title_rc,
            text_primary,
            self.fonts.card_title,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        if !is_open && let Some(tag_text) = self.closed_trading_day_tag() {
            let title_w = measure_text_width_gdi(dc, card_title, self.fonts.card_title);
            let tag_x = title_rc.left + title_w + sc(8);
            if tag_x < title_rc.right {
                let tag_rc = RECT {
                    left: tag_x,
                    top: title_rc.top,
                    right: title_rc.right,
                    bottom: title_rc.bottom,
                };
                let note_col = if self.config.dark_mode {
                    rgb(251, 191, 36)
                } else {
                    rgb(180, 110, 10)
                };
                draw_text_fit(
                    dc,
                    &tag_text,
                    &tag_rc,
                    note_col,
                    &[self.fonts.small, self.fonts.badge],
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }
        }

        let div_y = card.top + sc(34);
        unsafe {
            let p = CreatePen(PS_SOLID, 1, div_col);
            let op = SelectObject(dc, p as _);
            MoveToEx(dc, card.left + sc(14), div_y, ptr::null_mut());
            LineTo(dc, card.right - sc(14), div_y);
            SelectObject(dc, op);
            DeleteObject(p as _);
        }

        let (open_v, high_v, low_v, vol_v) = if let Some(c) = &self.chart {
            (c.open, c.high, c.low, c.volume)
        } else if let Some(q) = &self.initial_quote {
            (q.open, q.high, q.low, q.volume)
        } else {
            (None, None, None, None)
        };

        let valid_pc = prev_close.filter(|pc| pc.is_finite() && *pc > 0.0);
        let amp_str = match (high_v, low_v, valid_pc) {
            (Some(hi), Some(lo), Some(pc)) if hi.is_finite() && lo.is_finite() => {
                format_pct_value(((hi - lo) / pc) * 100.0, false)
            }
            _ => "--".to_string(),
        };
        let open_col = match (open_v.filter(|v| v.is_finite()), valid_pc) {
            (Some(o), Some(pc)) if o > pc => up_col,
            (Some(o), Some(pc)) if o < pc => down_col,
            _ => text_primary,
        };
        let hi_col = match (high_v.filter(|v| v.is_finite()), valid_pc) {
            (Some(hi), Some(pc)) if hi > pc => up_col,
            (Some(hi), Some(pc)) if hi < pc => down_col,
            _ => text_primary,
        };
        let lo_col = match (low_v.filter(|v| v.is_finite()), valid_pc) {
            (Some(lo), Some(pc)) if lo > pc => up_col,
            (Some(lo), Some(pc)) if lo < pc => down_col,
            _ => text_primary,
        };
        let _ = cur_price;

        let vol_disp = vol_v.map_or("--".to_string(), |v| format_compact_volume(v, lang));
        let vol_tip = vol_v
            .filter(|&v| v >= 10_000)
            .map(|v| format_kv_tooltip(lang.volume(), &format_number(v as f64, 0)));

        if self.is_index {
            let rows = [
                (
                    KvCell::new(
                        lang.lbl_open_price(),
                        open_v.map_or("--".to_string(), |v| format_number(v, dec)),
                        open_col,
                    ),
                    KvCell::new(
                        lang.lbl_high_price(),
                        high_v.map_or("--".to_string(), |v| format_number(v, dec)),
                        hi_col,
                    ),
                    KvCell {
                        label: lang.volume(),
                        value: vol_disp,
                        compact_value: None,
                        color: text_primary,
                        tooltip: vol_tip,
                    },
                ),
                (
                    KvCell::new(
                        lang.lbl_prev_close_price(),
                        prev_close.map_or("--".to_string(), |v| format_number(v, dec)),
                        text_primary,
                    ),
                    KvCell::new(
                        lang.lbl_low_price(),
                        low_v.map_or("--".to_string(), |v| format_number(v, dec)),
                        lo_col,
                    ),
                    KvCell::new(lang.lbl_amplitude(), amp_str, text_primary),
                ),
            ];

            draw_kv_rows_3col(
                dc,
                card,
                div_y + sc(10),
                &rows,
                &self.fonts,
                text_muted,
                &mut self.kv_tooltips,
            );
        } else {
            let rows = [
                (
                    KvCell::new(
                        lang.lbl_open_price(),
                        open_v.map_or("--".to_string(), |v| format_number(v, dec)),
                        open_col,
                    ),
                    KvCell::new(
                        lang.lbl_prev_close_price(),
                        prev_close.map_or("--".to_string(), |v| format_number(v, dec)),
                        text_primary,
                    ),
                ),
                (
                    KvCell::new(
                        lang.lbl_high_price(),
                        high_v.map_or("--".to_string(), |v| format_number(v, dec)),
                        hi_col,
                    ),
                    KvCell::new(
                        lang.lbl_low_price(),
                        low_v.map_or("--".to_string(), |v| format_number(v, dec)),
                        lo_col,
                    ),
                ),
                (
                    KvCell {
                        label: lang.volume(),
                        value: vol_disp,
                        compact_value: None,
                        color: text_primary,
                        tooltip: vol_tip,
                    },
                    KvCell::new(lang.lbl_amplitude(), amp_str, text_primary),
                ),
            ];

            draw_kv_rows(
                dc,
                card,
                div_y + sc(10),
                &rows,
                &self.fonts,
                text_muted,
                &mut self.kv_tooltips,
            );
        }
    }

    pub(super) fn paint_position_card(
        &mut self,
        dc: HDC,
        card: &RECT,
        cur_price: Option<f64>,
        pal: &ChartPalette,
        dark: bool,
    ) {
        let ChartPalette {
            text_primary,
            text_muted,
            div_col,
            blue_col,
            card_border,
            ..
        } = *pal;
        let dpi = self.dpi();
        let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
        let lang = self.lang();
        let dec = self.price_decimals();

        let btn_w = pill_width_for_text(
            dc,
            lang.btn_edit_position(),
            self.fonts.small_bold,
            sc(18),
            sc(74),
        );
        let btn_rc = RECT {
            left: card.right - sc(14) - btn_w,
            top: card.top + sc(8),
            right: card.right - sc(14),
            bottom: card.top + sc(30),
        };
        let hov = matches!(self.hover_target, Some(DetailHitTarget::EditPosition));
        draw_pill(
            dc,
            &btn_rc,
            sc(6),
            if hov {
                if dark {
                    rgb(45, 55, 72)
                } else {
                    rgb(226, 232, 240)
                }
            } else {
                if dark {
                    rgb(30, 41, 59)
                } else {
                    rgb(241, 245, 249)
                }
            },
            card_border,
            lang.btn_edit_position(),
            blue_col,
            self.fonts.small_bold,
        );
        self.hits.push(DetailHitRect {
            rect: btn_rc,
            target: DetailHitTarget::EditPosition,
        });

        let title_rc = RECT {
            left: card.left + sc(14),
            top: card.top + sc(10),
            right: btn_rc.left - sc(8),
            bottom: card.top + sc(30),
        };
        draw_text_rect(
            dc,
            lang.detail_position_card(),
            &title_rc,
            text_primary,
            self.fonts.card_title,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let div_y = card.top + sc(34);
        unsafe {
            let p = CreatePen(PS_SOLID, 1, div_col);
            let op = SelectObject(dc, p as _);
            MoveToEx(dc, card.left + sc(14), div_y, ptr::null_mut());
            LineTo(dc, card.right - sc(14), div_y);
            SelectObject(dc, op);
            DeleteObject(p as _);
        }

        if !self.item.has_position() {
            let hint_rc = RECT {
                left: card.left + sc(14),
                top: div_y + sc(10),
                right: card.right - sc(14),
                bottom: card.bottom - sc(12),
            };
            let hint_txt = lang.no_position_hint();
            let wide = to_wide(hint_txt);
            let mut calc_rc = RECT {
                left: 0,
                top: 0,
                right: (hint_rc.right - hint_rc.left).max(1),
                bottom: 0,
            };
            let th = unsafe {
                let old_f = SelectObject(dc, self.fonts.small as _);
                DrawTextW(
                    dc,
                    wide.as_ptr(),
                    (wide.len().saturating_sub(1)) as i32,
                    &mut calc_rc,
                    DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
                );
                SelectObject(dc, old_f);
                (calc_rc.bottom - calc_rc.top).max(0)
            };
            let top = (hint_rc.top + (hint_rc.bottom - hint_rc.top - th) / 2).max(hint_rc.top);
            let draw_rc = RECT {
                left: hint_rc.left,
                top,
                right: hint_rc.right,
                bottom: hint_rc.bottom,
            };
            draw_text_rect(
                dc,
                hint_txt,
                &draw_rc,
                text_muted,
                self.fonts.small,
                DT_WORDBREAK | DT_CENTER,
            );
            return;
        }

        let cost_basis = self.item.shares * self.item.avg_cost;
        let cost_compact = (cost_basis.is_finite() && cost_basis.abs() >= 10_000.0)
            .then(|| format_compact_amount(cost_basis, lang));
        let (mkt_val_str, mkt_compact, pnl_str, pnl_compact, pct_str, pnl_col) =
            match cur_price.and_then(|p| self.item.pnl(p).map(|res| (p, res))) {
                Some((p, (pnl, pct))) => {
                    let sgn = crate::win32_util::price_change_sign(pnl);
                    let col = crate::win32_util::price_fg_color(dark, self.is_red_up(), pnl);
                    let mkt_val = self.item.shares * p;
                    let mkt_c = (mkt_val.is_finite() && mkt_val.abs() >= 10_000.0)
                        .then(|| format_compact_amount(mkt_val, lang));
                    let pnl_c = (pnl.is_finite() && pnl.abs() >= 10_000.0)
                        .then(|| format!("{sgn}{}", format_compact_amount(pnl, lang)));
                    (
                        format_number(mkt_val, dec),
                        mkt_c,
                        format!("{sgn}{}", format_number(pnl, dec)),
                        pnl_c,
                        format_pct_value(pct, crate::win32_util::norm_zero_pct(pct) > 0.0),
                        col,
                    )
                }
                None => (
                    "--".to_string(),
                    None,
                    "--".to_string(),
                    None,
                    "--".to_string(),
                    text_muted,
                ),
            };

        let rows = [
            (
                KvCell::new(
                    lang.lbl_shares(),
                    format_shares(self.item.shares),
                    text_primary,
                ),
                KvCell::new(
                    lang.lbl_avg_cost(),
                    format_number(self.item.avg_cost, dec),
                    text_primary,
                ),
            ),
            (
                KvCell::new(
                    lang.lbl_total_cost(),
                    format_number(cost_basis, dec),
                    text_primary,
                )
                .with_compact(cost_compact),
                KvCell::new(lang.lbl_market_value(), mkt_val_str, text_primary)
                    .with_compact(mkt_compact),
            ),
            (
                KvCell::new(lang.lbl_unrealized_pnl(), pnl_str, pnl_col).with_compact(pnl_compact),
                KvCell::new(lang.lbl_return_pct(), pct_str, pnl_col),
            ),
        ];

        draw_kv_rows(
            dc,
            card,
            div_y + sc(10),
            &rows,
            &self.fonts,
            text_muted,
            &mut self.kv_tooltips,
        );
    }
}

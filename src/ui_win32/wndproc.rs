use super::*;

const WM_POWERBROADCAST: u32 = 0x0218;
const PBT_APMRESUMESUSPEND: usize = 0x0007;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
const WM_DISPLAYCHANGE: u32 = 0x007E;
const TIMER_POWER_RESUME_ID: usize = 9001;
const POWER_RESUME_DELAY_MS: u32 = 2500;
const DISPLAY_CHANGE_SETTLE_MS: u64 = 1500;

pub(super) unsafe extern "system" fn main_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<AppState> };
    if ptr.is_null() {
        if msg == WM_GETMINMAXINFO {
            if lparam == 0 {
                return 0;
            }
            let dpi = unsafe { GetDpiForWindow(hwnd).max(96) };
            let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
            let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
            mmi.ptMinTrackSize.x = sc(260);
            mmi.ptMinTrackSize.y = sc(200);
            return 0;
        }
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let state_rc = unsafe {
        Rc::increment_strong_count(ptr);
        Rc::from_raw(ptr)
    };
    let cell: &RefCell<AppState> = &state_rc;

    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            cell.borrow_mut().paint();
            0
        }
        WM_APP_WORKER_EVENT => {
            cell.borrow_mut().drain_worker_events();
            0
        }
        WM_APP_AUTO_UPDATE => {
            let prompt_info = {
                let mut st = cell.borrow_mut();
                if let Some((latest_version, download_url)) = st.pending_auto_update.take() {
                    Some((latest_version, download_url, st.config.clone()))
                } else {
                    st.update_rx.take().and_then(|rx| {
                        if let Ok(Ok(info)) = rx.try_recv() {
                            st.config.last_update_check = Utc::now().timestamp();
                            if st.try_save_best_effort() {
                                st.repaint();
                            }
                            if info.has_update {
                                Some((info.latest_version, info.download_url, st.config.clone()))
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    })
                }
            };
            if let Some((latest_version, download_url, cfg_copy)) = prompt_info {
                if unsafe { IsWindowEnabled(hwnd) } == 0 {
                    cell.borrow_mut().pending_auto_update = Some((latest_version, download_url));
                    return 0;
                }
                if open_update_prompt_dialog(hwnd, &cfg_copy, &latest_version) {
                    open_url_in_browser(&download_url);
                }
            }
            0
        }
        WM_ENABLE => {
            if wparam != 0
                && cell
                    .try_borrow()
                    .is_ok_and(|st| st.pending_auto_update.is_some())
            {
                unsafe {
                    PostMessageW(hwnd, WM_APP_AUTO_UPDATE, 0, 0);
                }
            }
            0
        }
        WM_APP_DETAIL_POS_SAVE_SYNC => {
            if lparam != 0 {
                let req = unsafe { &mut *(lparam as *mut DetailPosSaveSyncReq) };
                let mut st = cell.borrow_mut();
                if let Some(idx) = st.config.watchlist.iter().position(|i| i.key() == req.key) {
                    let prev_cfg = st.config.clone();
                    st.config.watchlist[idx].shares = req.shares;
                    st.config.watchlist[idx].avg_cost = req.avg_cost;
                    req.result = st.try_save_and_sync_or_rollback(prev_cfg);
                    st.repaint();
                } else {
                    let lang = st.lang();
                    req.result = Err((lang, crate::i18n::SaveError::TargetNotFound.describe(lang)));
                }
            }
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            let (len, cur) = {
                let st = cell.borrow();
                (st.visible_indices().len(), st.kbd_focus)
            };
            match vk {
                VK_UP | VK_DOWN => {
                    if len > 0 {
                        let next = next_kbd_focus(cur, len, vk == VK_UP).unwrap_or(0);
                        let mut st = cell.borrow_mut();
                        st.kbd_focus = Some(next);
                        // 確保焦點卡完整顯示於可視範圍
                        st.ensure_kbd_visible(next);
                        st.repaint();
                    }
                    0
                }
                VK_LEFT | VK_RIGHT => {
                    // 在 [台股, 美股, 匯率] 間循環切換分頁
                    let order = [
                        MarketFilter::TwOnly,
                        MarketFilter::UsOnly,
                        MarketFilter::FxOnly,
                    ];
                    let cur_filter = cell.borrow().config.market_filter;
                    let cur_pos = order.iter().position(|f| *f == cur_filter).unwrap_or(0);
                    let next_pos = cycled_index(cur_pos, order.len(), vk == VK_LEFT);
                    switch_market_filter(cell, order[next_pos]);
                    0
                }
                VK_RETURN => {
                    if let Some(nth) = cur {
                        let idx_opt = cell.borrow().visible_indices().get(nth).copied();
                        if let Some(idx) = idx_opt {
                            let detail_args = {
                                let st = cell.borrow();
                                st.config.watchlist.get(idx).cloned().map(|item| {
                                    let initial_quote = st.quotes.get(&item.key()).cloned();
                                    (item, initial_quote, st.config.clone())
                                })
                            };
                            if let Some((item, initial_quote, cfg_copy)) = detail_args {
                                open_stock_detail_window(hwnd, idx, item, initial_quote, cfg_copy);
                            }
                        }
                    }
                    0
                }
                VK_E => {
                    if let Some(nth) = cur {
                        let idx_opt = cell.borrow().visible_indices().get(nth).copied();
                        if let Some(idx) = idx_opt {
                            open_edit_position(cell, idx);
                        }
                    }
                    0
                }
                VK_DELETE | VK_BACK => {
                    if let Some(nth) = cur {
                        // 先取股票資訊（單次借用），離開借用後才彈確認框（避免跨 RefCell 借用重入）
                        let info_opt = {
                            let st = cell.borrow();
                            st.visible_indices().get(nth).copied().and_then(|idx| {
                                st.stock_delete_info(idx).map(|(key, sym, name, has_pos)| {
                                    (
                                        st.hwnd,
                                        st.config.dark_mode,
                                        st.lang(),
                                        key,
                                        sym,
                                        name,
                                        has_pos,
                                    )
                                })
                            })
                        };
                        if let Some((hwnd2, dark, lang, key, sym, name, has_pos)) = info_opt {
                            if focus_active_edit_or_detail_modal_for_key(&key) {
                                return 0;
                            }
                            if confirm_delete_stock(hwnd2, dark, lang, &sym, &name, has_pos)
                                && unsafe { IsWindow(hwnd2) } != 0
                            {
                                delete_watch_item(cell, &key);
                            }
                        }
                    }
                    0
                }
                VK_ESCAPE => {
                    let cancelled = cell.borrow_mut().cancel_drag();
                    if cancelled {
                        unsafe {
                            ReleaseCapture();
                        }
                        return 0;
                    }
                    unsafe {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                    0
                }
                _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
            }
        }
        WM_NCHITTEST => {
            let is_floating = cell.borrow().config.view_mode == ViewMode::FloatingWidget;
            if is_floating {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                let border = cell.borrow().sc(8);
                return unsafe { floating_resize_code(hwnd, x, y, border) } as LRESULT;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SETCURSOR => {
            let hit = (lparam & 0xFFFF) as u32;
            let resize_cursor = match hit {
                HTLEFT | HTRIGHT => Some(IDC_SIZEWE),
                HTTOP | HTBOTTOM => Some(IDC_SIZENS),
                HTTOPLEFT | HTBOTTOMRIGHT => Some(IDC_SIZENWSE),
                HTTOPRIGHT | HTBOTTOMLEFT => Some(IDC_SIZENESW),
                _ => None,
            };
            if let Some(c) = resize_cursor {
                unsafe {
                    SetCursor(LoadCursorW(ptr::null_mut(), c));
                }
                return 1;
            }
            if hit == HTCLIENT {
                let is_btn = cell.borrow().hover_target.is_some_and(|t| t.is_button());
                if is_btn {
                    unsafe {
                        SetCursor(LoadCursorW(ptr::null_mut(), IDC_HAND));
                    }
                    return 1;
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_GETMINMAXINFO => {
            if lparam == 0 {
                return 0;
            }
            let (min_x, min_y) = {
                let st = cell.borrow();
                match st.config.view_mode {
                    ViewMode::Standard => {
                        st.outer_size_for_client(300.0, 220.0, WS_OVERLAPPEDWINDOW)
                    }
                    ViewMode::FloatingWidget => (st.sc(260), st.sc(200)),
                }
            };
            let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
            mmi.ptMinTrackSize.x = min_x;
            mmi.ptMinTrackSize.y = min_y;
            0
        }
        WM_ACTIVATE => {
            {
                let mut st = cell.borrow_mut();
                st.is_focused = (wparam & 0xFFFF) != 0;
                st.sync_keep_awake();
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SETFOCUS => {
            let mut st = cell.borrow_mut();
            st.is_focused = true;
            st.sync_keep_awake();
            0
        }
        WM_KILLFOCUS => {
            let cancelled = {
                let mut st = cell.borrow_mut();
                st.is_focused = false;
                let c = st.cancel_drag();
                st.sync_keep_awake();
                c
            };
            if cancelled {
                unsafe {
                    ReleaseCapture();
                }
            }
            0
        }
        WM_CAPTURECHANGED => {
            if let Ok(mut st) = cell.try_borrow_mut() {
                st.cancel_drag();
            }
            0
        }
        WM_DPICHANGED => {
            let new_dpi = ((wparam & 0xFFFF) as u32).max(96);
            {
                let mut st = cell.borrow_mut();
                if new_dpi != st.fonts.dpi {
                    let lang = st.fonts.lang;
                    st.fonts.destroy();
                    st.fonts = FontSet::new(new_dpi, lang);
                    st.backbuf.destroy();
                }
            }
            if lparam != 0 {
                let suggested = unsafe { *(lparam as *const RECT) };
                unsafe {
                    SetWindowPos(
                        hwnd,
                        ptr::null_mut(),
                        suggested.left,
                        suggested.top,
                        suggested.right - suggested.left,
                        suggested.bottom - suggested.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            update_floating_region(cell);
            cell.borrow().repaint();
            0
        }
        WM_SIZE => {
            let is_min = wparam == SIZE_MINIMIZED as usize;
            {
                let mut st = cell.borrow_mut();
                if is_min != st.last_minimized {
                    st.last_minimized = is_min;
                    st.sync_keep_awake();
                    if let Some(w) = &st.worker {
                        let _ = w.tx.send(WorkerCommand::SetMinimized(is_min));
                    }
                }
                if is_min {
                    st.backbuf.destroy();
                } else {
                    st.capture_geometry();
                }
            }
            if !is_min {
                update_floating_region(cell);
                cell.borrow().repaint();
            }
            0
        }
        WM_MOVE => {
            cell.borrow_mut().capture_geometry();
            0
        }
        WM_EXITSIZEMOVE => {
            let mut st = cell.borrow_mut();
            st.suppress_geometry_until = None;
            st.capture_geometry();
            if st.try_save_best_effort() {
                st.repaint();
            }
            0
        }
        WM_POWERBROADCAST => {
            if wparam == PBT_APMRESUMESUSPEND || wparam == PBT_APMRESUMEAUTOMATIC {
                cell.borrow_mut().suppress_geometry_until = Some(
                    std::time::Instant::now()
                        + std::time::Duration::from_millis(DISPLAY_CHANGE_SETTLE_MS),
                );
                unsafe {
                    SetTimer(hwnd, TIMER_POWER_RESUME_ID, POWER_RESUME_DELAY_MS, None);
                }
                return 1;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_TIMER => {
            if wparam == TIMER_POWER_RESUME_ID {
                unsafe {
                    KillTimer(hwnd, TIMER_POWER_RESUME_ID);
                }
                crate::quote::reset_shared_agent();
                crate::win32_util::ensure_window_and_popup_on_screen(hwnd);
                let always_on_top = {
                    let st = cell.borrow();
                    if let Some(w) = &st.worker {
                        let _ = w.tx.send(WorkerCommand::PowerResume);
                    }
                    st.config.always_on_top
                };
                crate::detail_window::notify_detail_windows_power_resume();
                if always_on_top {
                    unsafe {
                        SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                }
                return 0;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_DISPLAYCHANGE => {
            cell.borrow_mut().suppress_geometry_until = Some(
                std::time::Instant::now()
                    + std::time::Duration::from_millis(DISPLAY_CHANGE_SETTLE_MS),
            );
            crate::win32_util::ensure_window_and_popup_on_screen(hwnd);
            if !cell.borrow().last_minimized {
                update_floating_region(cell);
                cell.borrow().repaint();
            }
            0
        }
        WM_MOUSEWHEEL => {
            let mut st = cell.borrow_mut();
            let delta = ((wparam >> 16) as i16) as i32;
            let step = st.sc(delta / 3);
            st.scroll_y = (st.scroll_y - step).clamp(0, st.max_scroll);
            st.repaint();
            0
        }
        WM_MOUSEMOVE => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;

            let need_track = {
                let mut st = cell.borrow_mut();
                let was = st.tracking_mouse;
                if !was {
                    st.tracking_mouse = true;
                }
                !was
            };
            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    TrackMouseEvent(&mut tme);
                }
            }

            let swapped = {
                let mut st = cell.borrow_mut();
                if let Some(from_idx) = st.dragging_fx_idx {
                    if let Some(HitTarget::FxCard(to_idx) | HitTarget::FxDragHandle(to_idx)) =
                        st.hit_test(x, y)
                        && from_idx != to_idx
                        && from_idx < st.config.fx_watchlist.len()
                        && to_idx < st.config.fx_watchlist.len()
                    {
                        let old_visible = st.visible_fx_indices();
                        let item = st.config.fx_watchlist.remove(from_idx);
                        st.config.fx_watchlist.insert(to_idx, item);
                        let new_visible = st.visible_fx_indices();
                        st.remap_fx_hit_indices(&old_visible, &new_visible);
                        st.dragging_fx_idx = Some(to_idx);
                        st.hover_card = None;
                        st.drag_dirty = true;
                        st.repaint();
                        true
                    } else {
                        false
                    }
                } else if let Some(from_idx) = st.dragging_idx {
                    if let Some(
                        HitTarget::StockCard(to_idx)
                        | HitTarget::DragHandle(to_idx)
                        | HitTarget::OpenQuote(to_idx)
                        | HitTarget::EditPos(to_idx),
                    ) = st.hit_test(x, y)
                        && from_idx != to_idx
                        && from_idx < st.config.watchlist.len()
                        && to_idx < st.config.watchlist.len()
                    {
                        let old_visible = st.visible_indices();
                        let item = st.config.watchlist.remove(from_idx);
                        st.config.watchlist.insert(to_idx, item);
                        let new_visible = st.visible_indices();
                        st.remap_stock_hit_indices(&old_visible, &new_visible);
                        st.dragging_idx = Some(to_idx);
                        st.hover_card = None;
                        st.drag_dirty = true;
                        st.repaint();
                        true
                    } else {
                        false
                    }
                } else {
                    let hit = st.hit_test(x, y);
                    let new_hover_card = match hit {
                        Some(
                            HitTarget::StockCard(i)
                            | HitTarget::EditPos(i)
                            | HitTarget::OpenQuote(i)
                            | HitTarget::DragHandle(i)
                            | HitTarget::FxCard(i)
                            | HitTarget::FxDragHandle(i),
                        ) => Some(i),
                        _ => None,
                    };
                    // 滑鼠操作時清除鍵盤焦點（鍵盤操作時才設為 Some）
                    let mut changed = hit != st.hover_target || new_hover_card != st.hover_card;
                    if st.kbd_focus.is_some() {
                        st.kbd_focus = None;
                        changed = true;
                    }
                    if changed {
                        st.hover_target = hit;
                        st.hover_card = new_hover_card;
                        st.repaint();
                    }
                    false
                }
            };
            if swapped {
                unsafe {
                    UpdateWindow(hwnd);
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            let mut st = cell.borrow_mut();
            st.tracking_mouse = false;
            if st.hover_target.is_some() || st.hover_card.is_some() {
                st.hover_target = None;
                st.hover_card = None;
                st.repaint();
            }
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let (hit, is_floating) = {
                let st = cell.borrow();
                (
                    st.hit_test(x, y),
                    st.config.view_mode == ViewMode::FloatingWidget,
                )
            };
            match hit {
                Some(HitTarget::DragTitle) if is_floating => unsafe {
                    ReleaseCapture();
                    SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                },
                Some(HitTarget::Mode(new_mode)) => {
                    let action = {
                        let mut st = cell.borrow_mut();
                        if st.config.view_mode != new_mode {
                            let prev_cfg = st.config.clone();
                            let dark = st.config.dark_mode;
                            st.capture_geometry();
                            st.config.view_mode = new_mode;
                            if new_mode == ViewMode::FloatingWidget {
                                st.config.always_on_top = true;
                            }
                            Some((st.try_save_and_sync_or_rollback(prev_cfg), dark))
                        } else {
                            None
                        }
                    };
                    if let Some((save_res, dark)) = action {
                        match save_res {
                            Ok(()) => {
                                apply_window_style(cell, true);
                                let mut st = cell.borrow_mut();
                                st.sync_keep_awake();
                                st.repaint();
                            }
                            Err((lang, err)) => {
                                cell.borrow().repaint();
                                show_save_failed_alert(hwnd, dark, lang, &err);
                            }
                        }
                    }
                }
                Some(HitTarget::TogglePin) => {
                    let (save_res, dark) = {
                        let mut st = cell.borrow_mut();
                        let prev_cfg = st.config.clone();
                        let dark = st.config.dark_mode;
                        st.config.always_on_top = !st.config.always_on_top;
                        (st.try_save_and_sync_or_rollback(prev_cfg), dark)
                    };
                    match save_res {
                        Ok(()) => {
                            apply_window_style(cell, false);
                            cell.borrow().repaint();
                        }
                        Err((lang, err)) => {
                            cell.borrow().repaint();
                            show_save_failed_alert(hwnd, dark, lang, &err);
                        }
                    }
                }
                Some(HitTarget::Refresh) => {
                    trigger_force_refresh(cell);
                }
                Some(HitTarget::AddStock) => {
                    let (is_fx, cfg_copy) = {
                        let st = cell.borrow();
                        (
                            st.config.market_filter == MarketFilter::FxOnly,
                            st.config.clone(),
                        )
                    };
                    if is_fx {
                        open_add_fx_dialog(hwnd, &cfg_copy, |pair| {
                            let k = pair.key();
                            let mut st = cell.borrow_mut();
                            if st.config.fx_watchlist.iter().any(|x| x.key() == k) {
                                return Ok(());
                            }
                            let prev_cfg = st.config.clone();
                            st.config.fx_watchlist.push(pair.clone());
                            let res = st.try_save_and_sync_or_rollback(prev_cfg);
                            st.repaint();
                            res
                        });
                    } else {
                        open_add_stock_dialog(hwnd, &cfg_copy, |item| {
                            let k = item.key();
                            let mut st = cell.borrow_mut();
                            if st.config.watchlist.iter().any(|x| x.key() == k) {
                                return Ok(());
                            }
                            let prev_cfg = st.config.clone();
                            st.config.watchlist.push(item.clone());
                            let res = st.try_save_and_sync_or_rollback(prev_cfg);
                            st.repaint();
                            res
                        });
                    }
                }
                Some(HitTarget::Settings) => {
                    let mut cfg_copy = cell.borrow().config.clone();
                    let prev_check = cfg_copy.last_update_check;
                    let saved_cfg = open_settings_dialog(hwnd, &mut cfg_copy, |new_cfg| {
                        let mut st = cell.borrow_mut();
                        let prev_cfg = st.config.clone();
                        // 僅合併設定對話框可編輯欄位，保留自選清單與視窗位置記憶
                        st.config.dark_mode = new_cfg.dark_mode;
                        st.config.opacity = new_cfg.opacity;
                        st.config.color_scheme = new_cfg.color_scheme;
                        st.config.language = new_cfg.language;
                        st.config.refresh_mode = new_cfg.refresh_mode;
                        st.config.smart_market_hours = new_cfg.smart_market_hours;
                        st.config.pause_when_minimized = new_cfg.pause_when_minimized;
                        st.config.include_us_extended = new_cfg.include_us_extended;
                        st.config.loss_alert_pct = new_cfg.loss_alert_pct;
                        st.config.always_on_top = new_cfg.always_on_top;
                        st.config.last_update_check = new_cfg.last_update_check;
                        let res = st.try_save_and_sync_or_rollback(prev_cfg);
                        let new_lang = st.lang();
                        if new_lang != st.fonts.lang {
                            st.fonts.destroy();
                            st.fonts = FontSet::new(st.fonts.dpi, new_lang);
                        }
                        st.repaint();
                        res
                    });
                    if saved_cfg.is_some() {
                        if unsafe { IsWindow(hwnd) } != 0 {
                            apply_window_style(cell, false);
                            cell.borrow().repaint();
                        }
                    } else if cfg_copy.last_update_check != prev_check
                        && unsafe { IsWindow(hwnd) } != 0
                    {
                        let mut st = cell.borrow_mut();
                        st.config.last_update_check = cfg_copy.last_update_check;
                        if st.try_save_best_effort() {
                            st.repaint();
                        }
                    }
                }
                Some(HitTarget::CloseApp) => unsafe {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                },
                Some(HitTarget::Filter(f)) => {
                    switch_market_filter(cell, f);
                }
                Some(HitTarget::ToggleMarketIndices) => {
                    let (save_err, dark) = {
                        let mut st = cell.borrow_mut();
                        let prev_cfg = st.config.clone();
                        let dark = st.config.dark_mode;
                        st.config.show_market_indices = !st.config.show_market_indices;
                        let res = st.try_save_and_sync_or_rollback(prev_cfg);
                        if res.is_ok() && st.config.show_market_indices {
                            let active_mkt = match st.config.market_filter {
                                MarketFilter::TwOnly => Some(Market::Tw),
                                MarketFilter::UsOnly => Some(Market::Us),
                                MarketFilter::FxOnly => None,
                            };
                            if let Some(m) = active_mkt
                                && market_indices(m)
                                    .iter()
                                    .any(|s| !st.indices.contains_key(s.id))
                            {
                                st.worker_status = WorkerStatus::Updating;
                            }
                        }
                        st.repaint();
                        (res.err(), dark)
                    };
                    if let Some((lang, err)) = save_err {
                        show_save_failed_alert(hwnd, dark, lang, &err);
                    }
                }
                Some(HitTarget::MarketIndex(idx)) => {
                    let index_args = {
                        let st = cell.borrow();
                        let market = match st.config.market_filter {
                            MarketFilter::TwOnly => Some(Market::Tw),
                            MarketFilter::UsOnly => Some(Market::Us),
                            MarketFilter::FxOnly => None,
                        };
                        market.and_then(|m| {
                            market_indices(m).get(idx).map(|spec| {
                                let initial_quote = st.indices.get(spec.id).cloned();
                                let localized = st.lang().index_name_full(spec.id);
                                let display_name = if !localized.is_empty() {
                                    localized.to_string()
                                } else if let Some(q) = &initial_quote
                                    && !q.display_name.trim().is_empty()
                                {
                                    q.display_name.clone()
                                } else {
                                    spec.id.to_string()
                                };
                                (spec, display_name, initial_quote, st.config.clone())
                            })
                        })
                    };
                    if let Some((spec, display_name, initial_quote, cfg_copy)) = index_args {
                        open_index_detail_window(hwnd, spec, display_name, initial_quote, cfg_copy);
                    }
                }
                Some(HitTarget::EditPos(idx)) => {
                    open_edit_position(cell, idx);
                }
                Some(HitTarget::OpenQuote(idx)) => {
                    let detail_args = {
                        let st = cell.borrow();
                        st.config.watchlist.get(idx).cloned().map(|item| {
                            let initial_quote = st.quotes.get(&item.key()).cloned();
                            (item, initial_quote, st.config.clone())
                        })
                    };
                    if let Some((item, initial_quote, cfg_copy)) = detail_args {
                        open_stock_detail_window(hwnd, idx, item, initial_quote, cfg_copy);
                    }
                }
                Some(HitTarget::DragHandle(idx)) => {
                    {
                        let mut st = cell.borrow_mut();
                        st.drag_prev_cfg = Some(st.config.clone());
                        st.dragging_idx = Some(idx);
                        st.hover_card = None;
                    }
                    unsafe {
                        SetCapture(hwnd);
                    }
                    cell.borrow().repaint();
                }
                Some(HitTarget::FxConverterBar) => {
                    open_fx_converter_for(cell, None);
                }
                Some(HitTarget::FxDragHandle(idx)) => {
                    {
                        let mut st = cell.borrow_mut();
                        st.drag_prev_cfg = Some(st.config.clone());
                        st.dragging_fx_idx = Some(idx);
                        st.hover_card = None;
                    }
                    unsafe {
                        SetCapture(hwnd);
                    }
                    cell.borrow().repaint();
                }
                Some(HitTarget::ErrorDetail) => {
                    // 狀態列錯誤：開啟完整錯誤詳情；存檔錯誤按下動作鈕時重試寫檔，報價錯誤則強制刷新
                    let (diag_opt, is_save_err, cfg_copy) = {
                        let st = cell.borrow();
                        let lang = st.lang();
                        (
                            st.last_error.as_ref().map(|e| e.diagnostic(lang)),
                            matches!(st.last_error, Some(AppError::Save(_))),
                            st.config.clone(),
                        )
                    };
                    if let Some(diag) = diag_opt
                        && open_error_detail_dialog(hwnd, &diag, &cfg_copy)
                    {
                        if is_save_err {
                            let mut st = cell.borrow_mut();
                            let _ = st.try_save_best_effort();
                            st.repaint();
                        } else {
                            trigger_force_refresh(cell);
                        }
                    }
                }
                _ => {}
            }
            0
        }
        WM_LBUTTONUP => {
            let is_dragging = {
                let st = cell.borrow();
                st.dragging_idx.is_some() || st.dragging_fx_idx.is_some()
            };
            if is_dragging {
                let (save_err, dark) = {
                    let mut st = cell.borrow_mut();
                    (st.end_drag(), st.config.dark_mode)
                };
                unsafe {
                    ReleaseCapture();
                }
                if let Some((lang, err)) = save_err {
                    show_save_failed_alert(hwnd, dark, lang, &err);
                }
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let hit = cell.borrow().hit_test(x, y);
            if let Some(HitTarget::StockCard(idx) | HitTarget::EditPos(idx)) = hit {
                open_edit_position(cell, idx);
            }
            0
        }
        WM_RBUTTONUP => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let hit = cell.borrow().hit_test(x, y);
            match hit {
                Some(
                    HitTarget::StockCard(idx)
                    | HitTarget::EditPos(idx)
                    | HitTarget::OpenQuote(idx)
                    | HitTarget::DragHandle(idx),
                ) => {
                    show_context_menu(cell, idx);
                }
                Some(HitTarget::FxCard(idx) | HitTarget::FxDragHandle(idx)) => {
                    show_fx_context_menu(cell, idx);
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            {
                let mut st = cell.borrow_mut();
                st.capture_geometry();
                let _ = try_save_once_with_retry(|| st.config.try_save());
            }
            unsafe {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            unsafe {
                KillTimer(hwnd, TIMER_POWER_RESUME_ID);
            }
            close_all_detail_windows();
            {
                let mut st = cell.borrow_mut();
                if st.preventing_sleep {
                    st.preventing_sleep = false;
                    set_prevent_sleep(false);
                }
                if let Some(w) = &st.worker {
                    let _ = w.tx.send(WorkerCommand::Shutdown);
                }
                st.fonts.destroy();
                st.backbuf.destroy();
            }
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        WM_NCDESTROY => {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Rc::from_raw(ptr));
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

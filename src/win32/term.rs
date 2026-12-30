//! Double-buffered GDI terminal viewport over the `vt100` grid.

use super::*;
use omnicrt_native::encoding::encode_text;
use omnicrt_native::theme::{cell_color, theme_by_id, Rgb};
use std::mem::zeroed;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::SystemServices::MK_LBUTTON;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub unsafe extern "system" fn term_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let owner = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HWND;
    if owner.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(app) = with_app(owner) {
                app.paint_terminal(hwnd, hdc);
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_SIZE => {
            if let Some(app) = with_app(owner) {
                app.sync_term_grid(false);
            }
            0
        }
        WM_LBUTTONDOWN => {
            SetFocus(hwnd);
            SetCapture(hwnd);
            if let Some(app) = with_app(owner) {
                let cell = app.cell_at(xl(lparam), yl(lparam));
                if let Some(tab) = app.active_mut() {
                    tab.selection = Some((cell, cell));
                    tab.selecting = true;
                }
                invalidate(hwnd);
            }
            0
        }
        WM_MOUSEMOVE => {
            if (wparam & MK_LBUTTON as usize) != 0 {
                if let Some(app) = with_app(owner) {
                    let cell = app.cell_at(xl(lparam), yl(lparam));
                    if let Some(tab) = app.active_mut() {
                        if let Some((start, _)) = tab.selection {
                            tab.selection = Some((start, cell));
                        }
                    }
                    invalidate(hwnd);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            if let Some(app) = with_app(owner) {
                let dragged = app
                    .active()
                    .map(|t| t.selecting && t.selection.map(|(a, b)| a != b).unwrap_or(false));
                if let Some(tab) = app.active_mut() {
                    tab.selecting = false;
                    if dragged != Some(true) {
                        tab.selection = None;
                    }
                }
                if dragged == Some(true) {
                    app.copy_selection();
                }
                invalidate(hwnd);
            }
            0
        }
        WM_RBUTTONUP => {
            if let Some(app) = with_app(owner) {
                let has_sel = app
                    .active()
                    .and_then(|t| t.selection)
                    .map(|(a, b)| a != b)
                    .unwrap_or(false);
                if has_sel {
                    let sel_text = app.selection_text();
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    let cmd = app.popup_term_menu(pt.x, pt.y);
                    match cmd {
                        ID_TERM_COPY => app.copy_selection(),
                        ID_TERM_PASTE => {
                            if let Some(text) = clipboard_get() {
                                app.paste_text(&text);
                            }
                        }
                        _ => {}
                    }
                    if cmd != 0 {
                        if let Some(tab) = app.active_mut() {
                            tab.selection = None;
                        }
                    }
                    invalidate(hwnd);
                    if let Some(text) = sel_text {
                        match cmd {
                            ID_TERM_AI_PARSE => super::dialogs::ai_with_text(owner, &text, Some(1), true),
                            ID_TERM_AI_FILL => super::dialogs::ai_with_text(owner, &text, None, false),
                            _ => {}
                        }
                    }
                } else if let Some(text) = clipboard_get() {
                    app.paste_text(&text);
                }
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as i16 as i32) / 120;
            if let Some(app) = with_app(owner) {
                if let Some(tab) = app.active_mut() {
                    let cur = tab.parser.screen().scrollback() as i32;
                    let next = (cur + delta).max(0) as usize;
                    tab.parser.screen_mut().set_scrollback(next);
                    tab.selection = None;
                }
                invalidate(hwnd);
            }
            0
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            invalidate(hwnd);
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = (wparam & 0xffff) as u16;
            let ctrl = key_down(VK_CONTROL);
            let alt = key_down(VK_MENU) || msg == WM_SYSKEYDOWN;
            if let Some(app) = with_app(owner) {
                let fresh_enter = vk == VK_RETURN as u16
                    && !ctrl
                    && !alt
                    && (lparam as usize) & (1usize << 30) == 0;
                if fresh_enter && app.reconnect_if_down() {
                    return 0;
                }
                if ctrl && vk == VK_TAB as u16 {
                    app.cycle_tab(key_down(VK_SHIFT));
                    return 0;
                }
                if ctrl && vk == 0x57 {
                    // Ctrl+W
                    app.close_active_tab();
                    return 0;
                }
                if ctrl && (vk == VK_OEM_PLUS as u16 || vk == VK_ADD as u16) {
                    app.zoom(1);
                    return 0;
                }
                if ctrl && (vk == VK_OEM_MINUS as u16 || vk == VK_SUBTRACT as u16) {
                    app.zoom(-1);
                    return 0;
                }
                if ctrl && vk == 0x41 && key_down(VK_SHIFT) {
                    // Ctrl+Shift+A: AI-parse the current selection
                    if let Some(text) = app.selection_text() {
                        if let Some(tab) = app.active_mut() {
                            tab.selection = None;
                        }
                        invalidate(hwnd);
                        super::dialogs::ai_with_text(owner, &text, Some(1), true);
                    }
                    return 0;
                }
                if ctrl && vk == 0x43 && key_down(VK_SHIFT) {
                    app.copy_selection();
                    return 0;
                }
                if ctrl && vk == 0x56 {
                    if let Some(text) = clipboard_get() {
                        app.paste_text(&text);
                    }
                    return 0;
                }
                let app_cursor = app
                    .active()
                    .map(|t| t.parser.screen().application_cursor())
                    .unwrap_or(false);
                if alt && !ctrl {
                    if let Some(bytes) = crate::win32::keys::alt_letter(vk) {
                        app.send_input(bytes);
                        return 0;
                    }
                }
                if let Some(bytes) = crate::win32::keys::key_down(vk, ctrl, alt, app_cursor) {
                    // Ctrl+C is both copy (when a selection exists and Shift is held)
                    // and the terminal interrupt. Plain Ctrl+C goes to the host.
                    app.send_input(bytes);
                    return 0;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CHAR => {
            let unit = wparam as u16;
            // Enter is handled on WM_KEYDOWN. Swallow the follow-up CR so a
            // reconnect does not type into the new session.
            if unit == b'\r' as u16 || unit == b'\n' as u16 {
                if let Some(app) = with_app(owner) {
                    let idle = app
                        .active()
                        .map(|t| t.status != ConnStatus::Connected)
                        .unwrap_or(false);
                    if idle {
                        return 0;
                    }
                }
            }
            if key_down(VK_CONTROL) {
                return 0;
            }
            if let Some(app) = with_app(owner) {
                let (pending, ch) = crate::win32::keys::decode_wm_char(app.high_surrogate, unit);
                app.high_surrogate = pending;
                if let Some(ch) = ch {
                    app.push_char(ch as u32);
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn key_down(vk: u16) -> bool {
    unsafe { GetKeyState(vk as i32) as u16 & 0x8000 != 0 }
}

impl App {
    pub(super) fn paint_terminal(&mut self, hwnd: HWND, hdc: HDC) {
        let mut rc: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(hwnd, &mut rc) };
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);
        if self.backbuf_suspended {
            return;
        }
        self.ensure_backbuf(hdc, w, h);
        let mem = self.back_dc;
        if mem.is_null() {
            return;
        }
        let theme = theme_by_id(self.active_theme());
        unsafe {
            let brush = CreateSolidBrush(theme.bg.to_colorref());
            FillRect(mem, &rc, brush);
            DeleteObject(brush as HGDIOBJ);
            SelectObject(mem, self.term_font as HGDIOBJ);
            SetBkMode(mem, TRANSPARENT as i32);
        }
        let Some(tab) = self.tabs.get(self.active) else {
            paint_welcome(mem, w, h, theme, self.ui_font);
            unsafe {
                BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
            }
            return;
        };
        let cw = self.char_w.max(1);
        let ch = self.char_h.max(1);
        let ts_w = if tab.timestamps { self.ts_w } else { 0 };
        let screen = tab.parser.screen();
        let (cur_r, cur_c) = screen.cursor_position();
        let hide = screen.hide_cursor();
        let live = screen.scrollback() == 0;
        let sel = tab.selection;
        let rows = tab.rows;
        let cols = tab.cols;
        let cursor_style = tab.cursor_style.clone();
        let focused = unsafe { GetFocus() } == self.term;
        let blink_on = self.blink_on || !tab.cursor_blink;
        let view_offset = screen.scrollback();

        for row in 0..rows {
            let y = row as i32 * ch;
            if let Some(stamp) = tab
                .timestamps
                .then(|| tab.stamps.for_view(view_offset, row))
                .flatten()
            {
                draw_text(
                    mem,
                    2,
                    y,
                    &format!("[{stamp}] "),
                    theme.accent,
                    theme.bg,
                    false,
                );
            }
            for col in 0..cols {
                let Some(cell) = screen.cell(row, col) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                let span = if cell.is_wide() { 2 } else { 1 };
                let x = ts_w + col as i32 * cw;
                let mut fg = cell_color(cell.fgcolor(), theme, true);
                let mut bg = cell_color(cell.bgcolor(), theme, false);
                if cell.inverse() {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if cell.dim() {
                    fg = mix(fg, theme.bg);
                }
                if cell_selected(sel, row, col) {
                    bg = theme.selection;
                }
                let text = cell.contents();
                let rect = RECT {
                    left: x,
                    top: y,
                    right: x + cw * span,
                    bottom: y + ch,
                };
                if bg != theme.bg || !text.is_empty() {
                    unsafe {
                        SetBkColor(mem, bg.to_colorref());
                        SetTextColor(mem, fg.to_colorref());
                        SetBkMode(mem, OPAQUE as i32);
                        let wide = utf16(text);
                        ExtTextOutW(
                            mem,
                            x,
                            y,
                            ETO_OPAQUE | ETO_CLIPPED,
                            &rect,
                            wide.as_ptr(),
                            wide.len() as u32,
                            null_mut(),
                        );
                        if cell.underline() && !text.is_empty() {
                            let pen = CreatePen(PS_SOLID as i32, 1, fg.to_colorref());
                            let old = SelectObject(mem, pen as HGDIOBJ);
                            MoveToEx(mem, x, y + ch - 1, null_mut());
                            LineTo(mem, x + cw * span, y + ch - 1);
                            SelectObject(mem, old);
                            DeleteObject(pen as HGDIOBJ);
                        }
                    }
                }
            }
        }

        if !hide && live && cur_r < rows && cur_c < cols && (focused && blink_on || !focused) {
            let x = ts_w + cur_c as i32 * cw;
            let y = cur_r as i32 * ch;
            let (rw, rh, ry) = match cursor_style.as_str() {
                "underline" => (cw, 2.max(ch / 8), y + ch - 2.max(ch / 8)),
                "bar" => (2.max(cw / 8), ch, y),
                _ => (cw, ch, y),
            };
            unsafe {
                let brush = CreateSolidBrush(theme.cursor.to_colorref());
                let rect = RECT {
                    left: x,
                    top: ry,
                    right: x + rw,
                    bottom: ry + rh,
                };
                if focused {
                    FillRect(mem, &rect, brush);
                } else {
                    FrameRect(mem, &rect, brush);
                }
                DeleteObject(brush as HGDIOBJ);
            }
        }

        unsafe {
            BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
        }
    }

    pub(super) fn ensure_backbuf(&mut self, hdc: HDC, w: i32, h: i32) {
        if self.back_dc.is_null() || self.back_w != w || self.back_h != h {
            self.drop_backbuf();
            unsafe {
                let mem = CreateCompatibleDC(hdc);
                let bmp = CreateCompatibleBitmap(hdc, w, h);
                let old = SelectObject(mem, bmp as HGDIOBJ);
                self.back_dc = mem;
                self.back_bmp = bmp;
                self.back_old = old;
                self.back_w = w;
                self.back_h = h;
            }
        }
    }

    pub(super) fn drop_backbuf(&mut self) {
        if self.back_dc.is_null() {
            return;
        }
        unsafe {
            SelectObject(self.back_dc, self.back_old);
            DeleteObject(self.back_bmp as HGDIOBJ);
            DeleteDC(self.back_dc);
        }
        self.back_dc = null_mut();
        self.back_bmp = null_mut();
        self.back_old = null_mut();
    }

    pub(super) fn sync_term_grid(&mut self, force_send: bool) {
        if self.backbuf_suspended || self.term.is_null() || self.char_w <= 0 || self.char_h <= 0 {
            return;
        }
        let mut rc: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(self.term, &mut rc) };
        let width = rc.right - rc.left;
        let height = rc.bottom - rc.top;
        let ts = self.active().map(|t| t.timestamps).unwrap_or(false);
        let ts_w = if ts { self.ts_w } else { 0 };
        let usable_w = width - ts_w;
        if usable_w < self.char_w * 10 || height < self.char_h * 2 {
            return;
        }
        let cols = (usable_w / self.char_w).max(10) as u16;
        let rows = (height / self.char_h).max(2) as u16;
        let Some(tab) = self.active_mut() else {
            return;
        };
        let changed = tab.cols != cols || tab.rows != rows;
        if changed {
            tab.cols = cols;
            tab.rows = rows;
            if let (Some(r), Some(c)) = (
                std::num::NonZeroU16::new(rows),
                std::num::NonZeroU16::new(cols),
            ) {
                tab.parser.set_size(r, c);
            }
        }
        if (changed || force_send) && tab.status == omnicrt_native::backend::ConnStatus::Connected {
            let id = tab.id;
            self.backend
                .send(omnicrt_native::backend::BackendCmd::Resize { id, cols, rows });
        }
    }

    pub(super) fn cell_at(&self, x: i32, y: i32) -> (u16, u16) {
        let ts = self.active().map(|t| t.timestamps).unwrap_or(false);
        let ts_w = if ts { self.ts_w } else { 0 };
        let col = ((x - ts_w).max(0) / self.char_w.max(1)).max(0) as u16;
        let row = (y.max(0) / self.char_h.max(1)).max(0) as u16;
        let (rows, cols) = self.active().map(|t| (t.rows, t.cols)).unwrap_or((24, 80));
        (
            row.min(rows.saturating_sub(1)),
            col.min(cols.saturating_sub(1)),
        )
    }

    pub(super) fn selection_text(&self) -> Option<String> {
        let tab = self.tabs.get(self.active)?;
        let (a, b) = tab.selection?;
        let (r1, c1, r2, c2) = order_sel(a, b);
        let text = tab
            .parser
            .screen()
            .contents_between(r1, c1, r2, c2.saturating_add(1));
        (!text.trim().is_empty()).then_some(text)
    }

    pub(super) fn copy_selection(&mut self) {
        if let Some(text) = self.selection_text() {
            let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
            clipboard_set(self.hwnd, &text);
            self.set_status(omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::CopiedSelection));
        }
    }

    pub(super) fn paste_text(&mut self, text: &str) {
        let Some(tab) = self.active() else {
            return;
        };
        if tab.status != omnicrt_native::backend::ConnStatus::Connected {
            return;
        }
        let encoding = tab.session.encoding.clone();
        let bracket = tab.parser.screen().bracketed_paste();
        let mut payload = Vec::new();
        if bracket {
            payload.extend_from_slice(b"\x1b[200~");
        }
        // Terminals expect CR for Enter; CRLF from the clipboard would send two.
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        payload.extend(encode_text(&encoding, &text));
        if bracket {
            payload.extend_from_slice(b"\x1b[201~");
        }
        self.send_input(payload);
    }

    pub(super) fn push_char(&mut self, ch: u32) {
        let Some(decoded) = char::from_u32(ch) else {
            return;
        };
        if decoded.is_control() {
            return;
        }
        let encoding = self
            .active()
            .map(|t| t.session.encoding.clone())
            .unwrap_or_else(|| "utf-8".into());
        let mut tmp = [0u8; 4];
        let s = decoded.encode_utf8(&mut tmp);
        self.send_input(encode_text(&encoding, s));
    }

    pub(super) fn measure_font(&mut self) {
        if self.term_font.is_null() {
            self.char_w = 8;
            self.char_h = 16;
            self.ts_w = 15 * 8;
            return;
        }
        unsafe {
            let hdc = GetDC(self.hwnd);
            let old = SelectObject(hdc, self.term_font as HGDIOBJ);
            let mut tm: TEXTMETRICW = zeroed();
            GetTextMetricsW(hdc, &mut tm);
            let mut sz: SIZE = zeroed();
            let sample = utf16("M");
            GetTextExtentPoint32W(hdc, sample.as_ptr(), sample.len() as i32, &mut sz);
            self.char_w = sz.cx.max(tm.tmAveCharWidth).max(1);
            self.char_h = tm.tmHeight.max(1);
            let stamp = utf16("[00:00:00.000] ");
            GetTextExtentPoint32W(hdc, stamp.as_ptr(), stamp.len() as i32, &mut sz);
            self.ts_w = sz.cx.max(self.char_w * 14);
            SelectObject(hdc, old);
            ReleaseDC(self.hwnd, hdc);
        }
    }
}

fn paint_welcome(hdc: HDC, w: i32, h: i32, theme: &omnicrt_native::theme::Theme, font: HFONT) {
        let subtitle = format!(
            "OmniCRT Native · {}",
            omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::AppSubtitle)
        );
        let lines = [
            subtitle.as_str(),
            omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::WelcomeLine1),
            omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::WelcomeLine2),
        ];
    unsafe {
        SelectObject(hdc, font as HGDIOBJ);
        SetBkMode(hdc, TRANSPARENT as i32);
        let mut y = (h / 2 - 36).max(12);
        for (i, line) in lines.iter().enumerate() {
            let color = if i == 0 { theme.accent } else { theme.fg };
            SetTextColor(hdc, color.to_colorref());
            let wide = utf16(line);
            let mut sz: SIZE = zeroed();
            GetTextExtentPoint32W(hdc, wide.as_ptr(), wide.len() as i32, &mut sz);
            let x = ((w - sz.cx) / 2).max(8);
            TextOutW(hdc, x, y, wide.as_ptr(), wide.len() as i32);
            y += sz.cy + 10;
        }
    }
}

fn draw_text(hdc: HDC, x: i32, y: i32, text: &str, fg: Rgb, bg: Rgb, opaque: bool) {
    let wide = utf16(text);
    unsafe {
        SetTextColor(hdc, fg.to_colorref());
        SetBkColor(hdc, bg.to_colorref());
        SetBkMode(hdc, if opaque { OPAQUE } else { TRANSPARENT } as i32);
        TextOutW(hdc, x, y, wide.as_ptr(), wide.len() as i32);
    }
}

fn mix(a: Rgb, b: Rgb) -> Rgb {
    Rgb::new(
        ((a.r as u16 + b.r as u16) / 2) as u8,
        ((a.g as u16 + b.g as u16) / 2) as u8,
        ((a.b as u16 + b.b as u16) / 2) as u8,
    )
}

pub(super) fn cell_selected(sel: Option<((u16, u16), (u16, u16))>, row: u16, col: u16) -> bool {
    let Some((a, b)) = sel else {
        return false;
    };
    let (r1, c1, r2, c2) = order_sel(a, b);
    if row < r1 || row > r2 {
        return false;
    }
    if r1 == r2 {
        col >= c1 && col <= c2
    } else if row == r1 {
        col >= c1
    } else if row == r2 {
        col <= c2
    } else {
        true
    }
}

pub(super) fn order_sel(a: (u16, u16), b: (u16, u16)) -> (u16, u16, u16, u16) {
    if a.0 < b.0 || (a.0 == b.0 && a.1 <= b.1) {
        (a.0, a.1, b.0, b.1)
    } else {
        (b.0, b.1, a.0, a.1)
    }
}

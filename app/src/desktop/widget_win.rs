use std::{
    sync::{
        atomic::{AtomicIsize, Ordering},
        mpsc::Sender,
        Arc, Mutex, OnceLock,
    },
    time::Instant,
};

use windows::{
    core::w,
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::Gdi::{
            CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetMonitorInfoW,
            MonitorFromPoint, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
            BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
            MONITORINFO, MONITOR_DEFAULTTOPRIMARY, MONITOR_DEFAULTTONULL,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::WM_MOUSELEAVE,
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{
                ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
                DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics,
                GetWindowRect, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage,
                RegisterClassExW, SetCursor, SetTimer, SetWindowPos, ShowWindow, TrackPopupMenu,
                TranslateMessage, UpdateLayeredWindow, GWLP_USERDATA, HTCLIENT, HTTRANSPARENT,
                IDC_ARROW, IDC_HAND, IDC_SIZEALL, MA_NOACTIVATE, MF_SEPARATOR, MF_STRING, MSG,
                SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE,
                SW_SHOWNA, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, ULW_ALPHA, WM_APP,
                WM_CONTEXTMENU, WM_DESTROY, WM_DPICHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP,
                WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCHITTEST, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW,
                WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
                WS_POPUP,
            },
        },
    },
};

use crate::{audio::AudioPipe, config::ThemeMode};

// Logical canvas size (points). Fixed forever — zero resizing, zero flicker!
const CANVAS_W_PT: f32 = 248.0;
const CANVAS_H_PT: f32 = 68.0;

// Close target logical canvas size (points).
const TARGET_SIZE_PT: f32 = 96.0;

// Custom window messages.
const WM_WISPR_WAKE: u32 = WM_APP + 10;
const WM_WISPR_QUIT: u32 = WM_APP + 11;
const WM_WISPR_RESET_POS: u32 = WM_APP + 12;

// Timer IDs.
const TIMER_ANIM: usize = 1;

// Context menu command IDs.
const MENU_TOGGLE: usize = 1001;
const MENU_DASHBOARD: usize = 1002;
const MENU_RESET_POS: usize = 1003;
const MENU_HIDE: usize = 1004;
const MENU_QUIT: usize = 1005;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum WidgetPhase {
    #[default]
    Idle,
    Recording,
    Processing,
    Done,
    Error,
}

#[derive(Clone, Debug)]
pub enum WidgetEvent {
    Toggle,
    Cancel,
    OpenDashboard,
    Hide,
    Quit,
    Moved([i32; 2]),
}

struct SharedState {
    phase: WidgetPhase,
    phase_started: Instant,
    visible: bool,
    dark_theme: bool,
    pipe: Option<AudioPipe>,
}

impl Default for SharedState {
    fn default() -> Self {
        Self {
            phase: WidgetPhase::Idle,
            phase_started: Instant::now(),
            visible: true,
            dark_theme: true,
            pipe: None,
        }
    }
}

/// Handle held by the desktop app to drive the native layered widget.
pub struct WidgetHandle {
    shared: Arc<Mutex<SharedState>>,
    hwnd: Arc<AtomicIsize>,
}

impl WidgetHandle {
    pub fn spawn(
        initial_center_px: Option<[i32; 2]>,
        visible: bool,
        theme: ThemeMode,
        events: Sender<WidgetEvent>,
        on_wake_ui: impl Fn() + Send + 'static,
    ) -> Self {
        let shared = Arc::new(Mutex::new(SharedState {
            visible,
            dark_theme: theme == ThemeMode::Dark,
            ..Default::default()
        }));
        let hwnd_atomic = Arc::new(AtomicIsize::new(0));
        let shared_t = Arc::clone(&shared);
        let hwnd_t = Arc::clone(&hwnd_atomic);

        std::thread::Builder::new()
            .name("wispr-widget-win32".into())
            .spawn(move || {
                run_widget_thread(initial_center_px, shared_t, hwnd_t, events, Box::new(on_wake_ui));
            })
            .expect("failed to spawn widget thread");

        Self {
            shared,
            hwnd: hwnd_atomic,
        }
    }

    pub fn set_phase(&self, phase: WidgetPhase, pipe: Option<AudioPipe>) {
        {
            let mut s = self.shared.lock().unwrap();
            if s.phase != phase || pipe.is_some() || phase != WidgetPhase::Recording {
                s.phase = phase;
                s.phase_started = Instant::now();
                s.pipe = pipe;
            }
        }
        self.post(WM_WISPR_WAKE);
    }

    pub fn set_visible(&self, visible: bool) {
        {
            let mut s = self.shared.lock().unwrap();
            s.visible = visible;
        }
        self.post(WM_WISPR_WAKE);
    }

    pub fn set_theme(&self, theme: ThemeMode) {
        {
            let mut s = self.shared.lock().unwrap();
            s.dark_theme = theme == ThemeMode::Dark;
        }
        self.post(WM_WISPR_WAKE);
    }

    pub fn reset_position(&self) {
        self.post(WM_WISPR_RESET_POS);
    }

    pub fn shutdown(&self) {
        self.post(WM_WISPR_QUIT);
    }

    fn post(&self, msg: u32) {
        let raw = self.hwnd.load(Ordering::SeqCst);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(raw as *mut core::ffi::c_void)),
                    msg,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// DIB surface for atomic UpdateLayeredWindow commits
// ---------------------------------------------------------------------------

struct DibSurface {
    dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl DibSurface {
    fn new(width: i32, height: i32) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            if bits.is_null() {
                let _ = DeleteObject(bitmap.into());
                let _ = DeleteDC(dc);
                return None;
            }
            let old_obj = SelectObject(dc, bitmap.into());
            Some(Self {
                dc,
                bitmap,
                old_obj,
                bits: bits as *mut u8,
                width,
                height,
            })
        }
    }

    fn pixels_mut(&mut self) -> &mut [u32] {
        let len = (self.width * self.height) as usize;
        unsafe { std::slice::from_raw_parts_mut(self.bits as *mut u32, len) }
    }

    fn commit(&self, hwnd: HWND, x: i32, y: i32) {
        let pt_dst = POINT { x, y };
        let pt_src = POINT { x: 0, y: 0 };
        let size = SIZE {
            cx: self.width,
            cy: self.height,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&pt_dst),
                Some(&size),
                Some(self.dc),
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for DibSurface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old_obj);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

// ---------------------------------------------------------------------------
// Per-window state owned strictly by the Win32 widget thread
// ---------------------------------------------------------------------------

struct WidgetCtx {
    hwnd: HWND,
    target_hwnd: HWND,
    surface: Option<DibSurface>,
    target_surface: Option<DibSurface>,
    dpi_scale: f32,
    center_px: [i32; 2],

    shared: Arc<Mutex<SharedState>>,
    events: Sender<WidgetEvent>,
    on_wake_ui: Box<dyn Fn() + Send>,

    // Smooth animation scalars (0.0..=1.0).
    hover_t: f32,
    rec_t: f32,
    proc_t: f32,
    done_t: f32,
    err_t: f32,
    target_alpha: f32,
    target_hot_t: f32,

    last_frame: Instant,
    anim_time: f32,
    timer_running: bool,
    tracking_leave: bool,

    // Pointer interaction.
    hovered: bool,
    hover_cancel: bool,
    hover_confirm: bool,
    pointer_down: bool,
    dragging: bool,
    drag_start_cursor: [i32; 2],
    drag_start_center: [i32; 2],
    down_button: DownTarget,
    last_level: f32,
    wave_history: [f32; 9],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DownTarget {
    None,
    Body,
    Cancel,
    Confirm,
}

static CLASSES_REGISTERED: OnceLock<()> = OnceLock::new();

fn run_widget_thread(
    initial_center_px: Option<[i32; 2]>,
    shared: Arc<Mutex<SharedState>>,
    hwnd_out: Arc<AtomicIsize>,
    events: Sender<WidgetEvent>,
    on_wake_ui: Box<dyn Fn() + Send>,
) {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        CLASSES_REGISTERED.get_or_init(|| {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(widget_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: w!("WisprLocalPillWnd"),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);

            let tc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(target_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: w!("WisprLocalCloseTargetWnd"),
                ..Default::default()
            };
            let _ = RegisterClassExW(&tc);
        });

        let ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let hwnd = CreateWindowExW(
            ex_style,
            w!("WisprLocalPillWnd"),
            w!("Wispr Local Pill"),
            WS_POPUP,
            0,
            0,
            100,
            100,
            None,
            None,
            Some(hinst.into()),
            None,
        );
        let Ok(hwnd) = hwnd else {
            return;
        };

        let target_hwnd = CreateWindowExW(
            ex_style | WS_EX_TRANSPARENT,
            w!("WisprLocalCloseTargetWnd"),
            w!("Wispr Local Close Target"),
            WS_POPUP,
            0,
            0,
            100,
            100,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .unwrap_or_default();

        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let dpi_scale = dpi / 96.0;
        let center_px = validated_center(initial_center_px, dpi_scale);

        let mut ctx = Box::new(WidgetCtx {
            hwnd,
            target_hwnd,
            surface: DibSurface::new(
                (CANVAS_W_PT * dpi_scale).round() as i32,
                (CANVAS_H_PT * dpi_scale).round() as i32,
            ),
            target_surface: DibSurface::new(
                (TARGET_SIZE_PT * dpi_scale).round() as i32,
                (TARGET_SIZE_PT * dpi_scale).round() as i32,
            ),
            dpi_scale,
            center_px,
            shared,
            events,
            on_wake_ui,
            hover_t: 0.0,
            rec_t: 0.0,
            proc_t: 0.0,
            done_t: 0.0,
            err_t: 0.0,
            target_alpha: 0.0,
            target_hot_t: 0.0,
            last_frame: Instant::now(),
            anim_time: 0.0,
            timer_running: false,
            tracking_leave: false,
            hovered: false,
            hover_cancel: false,
            hover_confirm: false,
            pointer_down: false,
            dragging: false,
            drag_start_cursor: [0, 0],
            drag_start_center: [0, 0],
            down_button: DownTarget::None,
            last_level: 0.0,
            wave_history: [0.15; 9],
        });

        let ptr = (&mut *ctx) as *mut WidgetCtx as isize;
        windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr);
        hwnd_out.store(hwnd.0 as isize, Ordering::SeqCst);

        ctx.render_and_commit();
        let visible = ctx.shared.lock().unwrap().visible;
        if visible {
            let _ = ShowWindow(hwnd, SW_SHOWNA);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        hwnd_out.store(0, Ordering::SeqCst);
        if !target_hwnd.is_invalid() {
            let _ = DestroyWindow(target_hwnd);
        }
        // `ctx` drops cleanly here.
        windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        drop(ctx);
    }
}

fn default_center_px(dpi_scale: f32) -> [i32; 2] {
    unsafe {
        let mut rect = RECT::default();
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut info).as_bool() {
            rect = info.rcWork;
        } else {
            rect.right = GetSystemMetrics(SM_CXSCREEN);
            rect.bottom = GetSystemMetrics(SM_CYSCREEN);
        }
        let cx = (rect.left + rect.right) / 2;
        let cy = rect.bottom - (26.0 * dpi_scale).round() as i32;
        [cx, cy]
    }
}

fn validated_center(saved: Option<[i32; 2]>, dpi_scale: f32) -> [i32; 2] {
    let Some([cx, cy]) = saved else {
        return default_center_px(dpi_scale);
    };
    unsafe {
        let mon = MonitorFromPoint(POINT { x: cx, y: cy }, MONITOR_DEFAULTTONULL);
        if mon.is_invalid() {
            return default_center_px(dpi_scale);
        }
        clamp_to_monitor([cx, cy], dpi_scale)
    }
}

fn clamp_to_monitor(center: [i32; 2], dpi_scale: f32) -> [i32; 2] {
    unsafe {
        let mon = MonitorFromPoint(
            POINT {
                x: center[0],
                y: center[1],
            },
            MONITOR_DEFAULTTOPRIMARY,
        );
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut info).as_bool() {
            return center;
        }
        let pad_x = (36.0 * dpi_scale).round() as i32;
        let pad_y = (18.0 * dpi_scale).round() as i32;
        let r = info.rcWork;
        [
            center[0].clamp(r.left + pad_x, (r.right - pad_x).max(r.left + pad_x)),
            center[1].clamp(r.top + pad_y, (r.bottom - pad_y).max(r.top + pad_y)),
        ]
    }
}

fn close_target_center(widget_center: [i32; 2], dpi_scale: f32) -> [i32; 2] {
    unsafe {
        let mon = MonitorFromPoint(
            POINT {
                x: widget_center[0],
                y: widget_center[1],
            },
            MONITOR_DEFAULTTOPRIMARY,
        );
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut info).as_bool() {
            let r = info.rcWork;
            let cx = (r.left + r.right) / 2;
            let cy = r.bottom - (76.0 * dpi_scale).round() as i32;
            [cx, cy]
        } else {
            let w = GetSystemMetrics(SM_CXSCREEN);
            let h = GetSystemMetrics(SM_CYSCREEN);
            [w / 2, h - (96.0 * dpi_scale).round() as i32]
        }
    }
}

impl WidgetCtx {
    fn ensure_timer(&mut self) {
        if !self.timer_running {
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_ANIM, 16, None);
            }
            self.timer_running = true;
            self.last_frame = Instant::now();
        }
    }

    fn stop_timer(&mut self) {
        if self.timer_running {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
            }
            self.timer_running = false;
        }
    }

    fn pill_geometry(&self) -> PillGeom {
        let eh = ease_out(self.hover_t);
        let er = ease_out(self.rec_t);
        let ep = ease_out(self.proc_t);
        let ed = ease_out(self.done_t);
        let ee = ease_out(self.err_t);

        // Idle compact capsule -> Hover mic capsule -> Recording bar / Proc / Done / Err.
        let mut w = 54.0 + (98.0 - 54.0) * eh;
        let mut h = 11.0 + (32.0 - 11.0) * eh;

        // Recording bar takes priority.
        w = lerp(w, 210.0, er);
        h = lerp(h, 42.0, er);

        // Processing capsule.
        w = lerp(w, 118.0, ep * (1.0 - er));
        h = lerp(h, 34.0, ep * (1.0 - er));

        // Done / Error capsule.
        let flash = ed.max(ee) * (1.0 - er) * (1.0 - ep);
        w = lerp(w, 92.0, flash);
        h = lerp(h, 34.0, flash);

        let cx = CANVAS_W_PT * 0.5;
        let cy = CANVAS_H_PT * 0.5;
        let left = cx - w * 0.5;
        let right = cx + w * 0.5;
        let btn_r = 13.0;
        let cancel_cx = left + 7.5 + btn_r;
        let confirm_cx = right - 7.5 - btn_r;

        PillGeom {
            cx,
            cy,
            w,
            h,
            cancel_cx,
            confirm_cx,
            btn_r,
            eh,
            er,
            ep,
            ed,
            ee,
        }
    }

    fn cursor_to_local_pt(&self, screen_x: i32, screen_y: i32) -> (f32, f32) {
        let win_w = (CANVAS_W_PT * self.dpi_scale).round() as i32;
        let win_h = (CANVAS_H_PT * self.dpi_scale).round() as i32;
        let left = self.center_px[0] - win_w / 2;
        let top = self.center_px[1] - win_h / 2;
        (
            (screen_x - left) as f32 / self.dpi_scale,
            (screen_y - top) as f32 / self.dpi_scale,
        )
    }

    fn is_over_hitbox(&self, lx: f32, ly: f32) -> bool {
        let g = self.pill_geometry();
        let pad_x = if self.hovered { 8.0 } else { 10.0 };
        let pad_y = if self.hovered { 6.0 } else { 10.0 };
        let hw = (g.w * 0.5).max(30.0) + pad_x;
        let hh = (g.h * 0.5).max(12.0) + pad_y;
        (lx - g.cx).abs() <= hw && (ly - g.cy).abs() <= hh
    }

    fn button_at(&self, lx: f32, ly: f32) -> DownTarget {
        let phase = self.shared.lock().unwrap().phase;
        if phase == WidgetPhase::Recording && self.rec_t > 0.65 {
            let g = self.pill_geometry();
            let hit_r = g.btn_r + 4.0;
            let dc = ((lx - g.cancel_cx).powi(2) + (ly - g.cy).powi(2)).sqrt();
            if dc <= hit_r {
                return DownTarget::Cancel;
            }
            let dk = ((lx - g.confirm_cx).powi(2) + (ly - g.cy).powi(2)).sqrt();
            if dk <= hit_r {
                return DownTarget::Confirm;
            }
        }
        if self.is_over_hitbox(lx, ly) {
            DownTarget::Body
        } else {
            DownTarget::None
        }
    }

    fn update_hover_buttons(&mut self, lx: f32, ly: f32) {
        let t = self.button_at(lx, ly);
        self.hover_cancel = t == DownTarget::Cancel;
        self.hover_confirm = t == DownTarget::Confirm;
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.saturating_duration_since(self.last_frame).as_secs_f32().clamp(0.001, 0.05);
        self.last_frame = now;
        self.anim_time += dt;

        // Auto-clear transient Done / Error flashes on the widget thread so it
        // never gets stuck even if the dashboard isn't repainting.
        let (phase, visible, pipe) = {
            let mut s = self.shared.lock().unwrap();
            let elapsed = s.phase_started.elapsed().as_secs_f32();
            if (s.phase == WidgetPhase::Done && elapsed > 1.25)
                || (s.phase == WidgetPhase::Error && elapsed > 1.75)
            {
                s.phase = WidgetPhase::Idle;
                s.phase_started = now;
            }
            (s.phase, s.visible, s.pipe.clone())
        };

        unsafe {
            if !visible {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                if !self.target_hwnd.is_invalid() {
                    let _ = ShowWindow(self.target_hwnd, SW_HIDE);
                }
                self.stop_timer();
                return;
            }
        }

        // Safety hover check against real cursor position (eliminates stuck hover
        // if Windows ever drops WM_MOUSELEAVE).
        if self.hovered && !self.dragging {
            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                let (lx, ly) = self.cursor_to_local_pt(pt.x, pt.y);
                let inside = (lx - CANVAS_W_PT * 0.5).abs() <= 58.0
                    && (ly - CANVAS_H_PT * 0.5).abs() <= 24.0;
                if !inside && phase == WidgetPhase::Idle {
                    self.hovered = false;
                    self.hover_cancel = false;
                    self.hover_confirm = false;
                } else if phase == WidgetPhase::Recording {
                    self.update_hover_buttons(lx, ly);
                }
            }
        }

        // Update waveform history lock-free while recording.
        if phase == WidgetPhase::Recording {
            let raw = pipe.as_ref().map(|p| p.level()).unwrap_or(0.0);
            self.last_level = self.last_level * 0.5 + raw * 0.5;
            for i in 0..8 {
                self.wave_history[i] = self.wave_history[i + 1];
            }
            self.wave_history[8] = self.last_level.max(0.06);
        }

        let hover_goal = if self.hovered && phase == WidgetPhase::Idle && !self.dragging {
            1.0
        } else {
            0.0
        };
        let rec_goal = if phase == WidgetPhase::Recording { 1.0 } else { 0.0 };
        let proc_goal = if phase == WidgetPhase::Processing { 1.0 } else { 0.0 };
        let done_goal = if phase == WidgetPhase::Done { 1.0 } else { 0.0 };
        let err_goal = if phase == WidgetPhase::Error { 1.0 } else { 0.0 };
        let target_goal = if self.dragging { 1.0 } else { 0.0 };

        let speed = 11.0 * dt;
        self.hover_t = move_toward(self.hover_t, hover_goal, speed);
        self.rec_t = move_toward(self.rec_t, rec_goal, speed);
        self.proc_t = move_toward(self.proc_t, proc_goal, speed);
        self.done_t = move_toward(self.done_t, done_goal, speed * 1.15);
        self.err_t = move_toward(self.err_t, err_goal, speed * 1.15);
        self.target_alpha = move_toward(self.target_alpha, target_goal, 9.0 * dt);

        let tc = close_target_center(self.center_px, self.dpi_scale);
        let dist = (((self.center_px[0] - tc[0]) as f32).powi(2)
            + ((self.center_px[1] - tc[1]) as f32).powi(2))
        .sqrt();
        let is_hot = self.dragging && dist <= 48.0 * self.dpi_scale;
        self.target_hot_t = move_toward(self.target_hot_t, if is_hot { 1.0 } else { 0.0 }, 12.0 * dt);

        self.render_and_commit();
        self.render_target(tc);

        // Stop timer when completely settled at idle — true 0% CPU!
        let settled = phase == WidgetPhase::Idle
            && !self.dragging
            && (self.hover_t - hover_goal).abs() < 0.002
            && self.rec_t < 0.002
            && self.proc_t < 0.002
            && self.done_t < 0.002
            && self.err_t < 0.002
            && self.target_alpha < 0.002;
        if settled {
            self.hover_t = hover_goal;
            self.rec_t = 0.0;
            self.proc_t = 0.0;
            self.done_t = 0.0;
            self.err_t = 0.0;
            self.target_alpha = 0.0;
            self.render_and_commit();
            if !self.target_hwnd.is_invalid() {
                unsafe {
                    let _ = ShowWindow(self.target_hwnd, SW_HIDE);
                }
            }
            self.stop_timer();
        }
    }

    fn render_and_commit(&mut self) {
        let g = self.pill_geometry();
        let (dark, phase) = {
            let s = self.shared.lock().unwrap();
            (s.dark_theme, s.phase)
        };
        let scale = self.dpi_scale;
        let anim_time = self.anim_time;
        let wave = self.wave_history;
        let hover_cancel = self.hover_cancel;
        let hover_confirm = self.hover_confirm;
        let dragging = self.dragging;
        let center_px = self.center_px;
        let hwnd = self.hwnd;

        let Some(surf) = self.surface.as_mut() else {
            return;
        };
        let w_px = surf.width;
        let h_px = surf.height;
        let pixels = surf.pixels_mut();
        render_pill(
            pixels,
            w_px,
            h_px,
            scale,
            &g,
            dark,
            phase,
            anim_time,
            &wave,
            hover_cancel,
            hover_confirm,
            dragging,
        );
        let x = center_px[0] - w_px / 2;
        let y = center_px[1] - h_px / 2;
        surf.commit(hwnd, x, y);
    }

    fn render_target(&mut self, center_px: [i32; 2]) {
        if self.target_hwnd.is_invalid() {
            return;
        }
        if self.target_alpha <= 0.005 {
            unsafe {
                let _ = ShowWindow(self.target_hwnd, SW_HIDE);
            }
            return;
        }
        let scale = self.dpi_scale;
        let alpha = self.target_alpha;
        let hot_t = self.target_hot_t;
        let target_hwnd = self.target_hwnd;
        let Some(surf) = self.target_surface.as_mut() else {
            return;
        };
        let w_px = surf.width;
        let h_px = surf.height;
        render_close_target(surf.pixels_mut(), w_px, h_px, scale, alpha, hot_t);
        let x = center_px[0] - w_px / 2;
        let y = center_px[1] - h_px / 2;
        surf.commit(target_hwnd, x, y);
        unsafe {
            let _ = ShowWindow(target_hwnd, SW_SHOWNA);
        }
    }

    fn show_context_menu(&mut self, screen_x: i32, screen_y: i32) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let phase = self.shared.lock().unwrap().phase;
            let toggle_label = match phase {
                WidgetPhase::Recording => w!("Stop & transcribe"),
                _ => w!("Start dictation"),
            };
            let _ = AppendMenuW(menu, MF_STRING, MENU_TOGGLE, toggle_label);
            let _ = AppendMenuW(menu, MF_STRING, MENU_DASHBOARD, w!("Open dashboard"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, MENU_RESET_POS, w!("Reset pill position"));
            let _ = AppendMenuW(menu, MF_STRING, MENU_HIDE, w!("Hide floating pill"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, w!("Quit Wispr Local"));

            // Ensure popup menu closes cleanly when clicking outside.
            let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
                screen_x,
                screen_y,
                Some(0),
                self.hwnd,
                None,
            );
            let _ = PostMessageW(
                Some(self.hwnd),
                windows::Win32::UI::WindowsAndMessaging::WM_NULL,
                WPARAM(0),
                LPARAM(0),
            );
            let _ = DestroyMenu(menu);
            let ev = match cmd.0 as usize {
                MENU_TOGGLE => Some(WidgetEvent::Toggle),
                MENU_DASHBOARD => Some(WidgetEvent::OpenDashboard),
                MENU_RESET_POS => {
                    self.center_px = default_center_px(self.dpi_scale);
                    self.render_and_commit();
                    Some(WidgetEvent::Moved(self.center_px))
                }
                MENU_HIDE => {
                    self.shared.lock().unwrap().visible = false;
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                    Some(WidgetEvent::Hide)
                }
                MENU_QUIT => Some(WidgetEvent::Quit),
                _ => None,
            };
            if let Some(ev) = ev {
                let _ = self.events.send(ev);
                (self.on_wake_ui)();
            }
        }
    }

    fn handle_dpi_change(&mut self, new_dpi: u32) {
        self.dpi_scale = new_dpi.max(96) as f32 / 96.0;
        self.surface = DibSurface::new(
            (CANVAS_W_PT * self.dpi_scale).round() as i32,
            (CANVAS_H_PT * self.dpi_scale).round() as i32,
        );
        self.target_surface = DibSurface::new(
            (TARGET_SIZE_PT * self.dpi_scale).round() as i32,
            (TARGET_SIZE_PT * self.dpi_scale).round() as i32,
        );
        self.center_px = clamp_to_monitor(self.center_px, self.dpi_scale);
        self.render_and_commit();
    }
}

unsafe extern "system" fn target_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe extern "system" fn widget_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA)
    };
    if ptr == 0 {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let ctx = unsafe { &mut *(ptr as *mut WidgetCtx) };

    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),

        WM_NCHITTEST => {
            if ctx.dragging {
                return LRESULT(HTCLIENT as isize);
            }
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (lx, ly) = ctx.cursor_to_local_pt(x, y);
            if ctx.is_over_hitbox(lx, ly) {
                LRESULT(HTCLIENT as isize)
            } else {
                LRESULT(HTTRANSPARENT as isize)
            }
        }

        WM_MOUSEMOVE => {
            if !ctx.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if unsafe { TrackMouseEvent(&mut tme) }.is_ok() {
                    ctx.tracking_leave = true;
                }
            }
            let mut pt = POINT::default();
            let _ = unsafe { GetCursorPos(&mut pt) };

            if ctx.pointer_down {
                let dx = pt.x - ctx.drag_start_cursor[0];
                let dy = pt.y - ctx.drag_start_cursor[1];
                if !ctx.dragging && (dx * dx + dy * dy) >= 25 {
                    ctx.dragging = true;
                    ctx.hovered = false;
                }
                if ctx.dragging {
                    ctx.center_px = [
                        ctx.drag_start_center[0] + dx,
                        ctx.drag_start_center[1] + dy,
                    ];
                    let w_px = ctx.surface.as_ref().map(|s| s.width).unwrap_or(0);
                    let h_px = ctx.surface.as_ref().map(|s| s.height).unwrap_or(0);
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            None,
                            ctx.center_px[0] - w_px / 2,
                            ctx.center_px[1] - h_px / 2,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                        if let Ok(c) = LoadCursorW(None, IDC_SIZEALL) {
                            SetCursor(Some(c));
                        }
                    }
                    ctx.ensure_timer();
                    return LRESULT(0);
                }
            }

            let (lx, ly) = ctx.cursor_to_local_pt(pt.x, pt.y);
            let was = ctx.hovered;
            ctx.hovered = true;
            ctx.update_hover_buttons(lx, ly);
            if !was {
                ctx.ensure_timer();
            }
            let cursor = if ctx.hover_cancel || ctx.hover_confirm || ctx.is_over_hitbox(lx, ly) {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            unsafe {
                if let Ok(c) = LoadCursorW(None, cursor) {
                    SetCursor(Some(c));
                }
            }
            LRESULT(0)
        }

        WM_MOUSELEAVE => {
            ctx.tracking_leave = false;
            if !ctx.dragging {
                ctx.hovered = false;
                ctx.hover_cancel = false;
                ctx.hover_confirm = false;
                ctx.ensure_timer();
            }
            LRESULT(0)
        }

        WM_LBUTTONDOWN => {
            let mut pt = POINT::default();
            let _ = unsafe { GetCursorPos(&mut pt) };
            let (lx, ly) = ctx.cursor_to_local_pt(pt.x, pt.y);
            ctx.pointer_down = true;
            ctx.dragging = false;
            ctx.drag_start_cursor = [pt.x, pt.y];
            ctx.drag_start_center = ctx.center_px;
            ctx.down_button = ctx.button_at(lx, ly);
            unsafe {
                SetCapture(hwnd);
            }
            LRESULT(0)
        }

        WM_LBUTTONUP => {
            let was_dragging = ctx.dragging;
            let down_btn = ctx.down_button;
            ctx.pointer_down = false;
            ctx.dragging = false;
            ctx.down_button = DownTarget::None;
            unsafe {
                let _ = ReleaseCapture();
            }

            if was_dragging {
                let tc = close_target_center(ctx.center_px, ctx.dpi_scale);
                let dist = (((ctx.center_px[0] - tc[0]) as f32).powi(2)
                    + ((ctx.center_px[1] - tc[1]) as f32).powi(2))
                .sqrt();
                if dist <= 48.0 * ctx.dpi_scale {
                    let _ = ctx.events.send(WidgetEvent::Quit);
                    (ctx.on_wake_ui)();
                } else {
                    ctx.center_px = clamp_to_monitor(ctx.center_px, ctx.dpi_scale);
                    let _ = ctx.events.send(WidgetEvent::Moved(ctx.center_px));
                }
                ctx.ensure_timer();
            } else {
                let phase = ctx.shared.lock().unwrap().phase;
                let ev = match (phase, down_btn) {
                    (WidgetPhase::Recording, DownTarget::Cancel) => Some(WidgetEvent::Cancel),
                    (WidgetPhase::Recording, DownTarget::Confirm | DownTarget::Body) => {
                        Some(WidgetEvent::Toggle)
                    }
                    (WidgetPhase::Idle, DownTarget::Body) => Some(WidgetEvent::Toggle),
                    _ => None,
                };
                if let Some(ev) = ev {
                    let _ = ctx.events.send(ev);
                    (ctx.on_wake_ui)();
                }
                ctx.ensure_timer();
            }
            LRESULT(0)
        }

        WM_RBUTTONUP | WM_CONTEXTMENU => {
            let mut pt = POINT::default();
            let _ = unsafe { GetCursorPos(&mut pt) };
            ctx.show_context_menu(pt.x, pt.y);
            LRESULT(0)
        }

        WM_TIMER => {
            if wparam.0 == TIMER_ANIM {
                ctx.tick();
            }
            LRESULT(0)
        }

        WM_WISPR_WAKE => {
            let visible = ctx.shared.lock().unwrap().visible;
            unsafe {
                if visible {
                    let _ = ShowWindow(hwnd, SW_SHOWNA);
                } else {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    if !ctx.target_hwnd.is_invalid() {
                        let _ = ShowWindow(ctx.target_hwnd, SW_HIDE);
                    }
                }
            }
            ctx.render_and_commit();
            ctx.ensure_timer();
            LRESULT(0)
        }

        WM_WISPR_RESET_POS => {
            ctx.center_px = default_center_px(ctx.dpi_scale);
            ctx.render_and_commit();
            let _ = ctx.events.send(WidgetEvent::Moved(ctx.center_px));
            ctx.ensure_timer();
            LRESULT(0)
        }

        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as u32;
            ctx.handle_dpi_change(new_dpi);
            LRESULT(0)
        }

        WM_WISPR_QUIT => {
            ctx.stop_timer();
            unsafe {
                let _ = DestroyWindow(hwnd);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }

        WM_DESTROY => {
            ctx.stop_timer();
            unsafe {
                PostQuitMessage(0);
            }
            LRESULT(0)
        }

        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

// ---------------------------------------------------------------------------
// Unused import guard for GetWindowRect (kept in case diagnostics query rect)
// ---------------------------------------------------------------------------
#[allow(dead_code)]
fn _unused_rect_check(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r).ok().map(|_| r) }
}

// ---------------------------------------------------------------------------
// Analytical SDF anti-aliased vector rasterizer (pure Rust, premultiplied BGRA)
// ---------------------------------------------------------------------------

struct PillGeom {
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    cancel_cx: f32,
    confirm_cx: f32,
    btn_r: f32,
    eh: f32,
    er: f32,
    ep: f32,
    ed: f32,
    ee: f32,
}

#[derive(Clone, Copy)]
struct Rgba {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

impl Rgba {
    const fn new(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a,
        }
    }

    fn with_alpha(self, mul: f32) -> Self {
        Self {
            a: (self.a * mul).clamp(0.0, 1.0),
            ..self
        }
    }

    fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[inline]
fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

#[inline]
fn move_toward(current: f32, target: f32, max_delta: f32) -> f32 {
    if (target - current).abs() <= max_delta {
        target
    } else if target > current {
        current + max_delta
    } else {
        current - max_delta
    }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn sd_rounded_box(px: f32, py: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = px.abs() - hw + r;
    let qy = py.abs() - hh + r;
    let out = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    out + qx.max(qy).min(0.0) - r
}

#[inline]
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = bax * bax + bay * bay;
    let h = if denom > 1e-6 {
        ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ((pax - bax * h).powi(2) + (pay - bay * h).powi(2)).sqrt()
}

#[inline]
fn blend_over(dst: &mut Rgba, src: Rgba, coverage: f32) {
    let sa = (src.a * coverage).clamp(0.0, 1.0);
    if sa <= 0.0005 {
        return;
    }
    let inv = 1.0 - sa;
    // Standard premultiplied alpha-over accumulation stored in Rgba where RGB are premultiplied.
    dst.r = src.r * sa + dst.r * inv;
    dst.g = src.g * sa + dst.g * inv;
    dst.b = src.b * sa + dst.b * inv;
    dst.a = sa + dst.a * inv;
}

#[inline]
fn pack_bgra(c: Rgba) -> u32 {
    let a = (c.a.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let r = (c.r.clamp(0.0, c.a.clamp(0.0, 1.0)) * 255.0 + 0.5) as u32;
    let g = (c.g.clamp(0.0, c.a.clamp(0.0, 1.0)) * 255.0 + 0.5) as u32;
    let b = (c.b.clamp(0.0, c.a.clamp(0.0, 1.0)) * 255.0 + 0.5) as u32;
    (a << 24) | (r << 16) | (g << 8) | b
}

#[allow(clippy::too_many_arguments)]
fn render_pill(
    pixels: &mut [u32],
    w_px: i32,
    h_px: i32,
    scale: f32,
    g: &PillGeom,
    dark: bool,
    phase: WidgetPhase,
    time: f32,
    wave: &[f32; 9],
    hover_cancel: bool,
    hover_confirm: bool,
    dragging: bool,
) {
    let aa = 1.0 / scale; // crisp 1px edge in logical points
    let hw = g.w * 0.5;
    let hh = g.h * 0.5;
    let radius = hh;

    // Palette tokens matching dashboard theme.
    let base_fill = if dark {
        Rgba::new(20, 23, 30, 0.94)
    } else {
        Rgba::new(252, 253, 255, 0.96)
    };
    let idle_rim = if dark {
        Rgba::new(255, 255, 255, 0.16)
    } else {
        Rgba::new(15, 23, 42, 0.16)
    };
    let cobalt = Rgba::new(79, 140, 255, 1.0);
    let coral = Rgba::new(255, 90, 95, 1.0);
    let amber = Rgba::new(245, 183, 66, 1.0);
    let emerald = Rgba::new(56, 201, 138, 1.0);
    let fg = if dark {
        Rgba::new(242, 244, 248, 1.0)
    } else {
        Rgba::new(18, 22, 30, 1.0)
    };
    let muted_fg = if dark {
        Rgba::new(154, 163, 178, 1.0)
    } else {
        Rgba::new(92, 102, 120, 1.0)
    };

    let mut rim_color = idle_rim;
    if g.eh > 0.01 {
        rim_color = rim_color.lerp(cobalt.with_alpha(0.75), g.eh * (1.0 - g.er));
    }
    if g.er > 0.01 {
        let pulse = 0.7 + 0.3 * (time * 4.5).sin();
        rim_color = rim_color.lerp(coral.with_alpha(0.65 + 0.25 * pulse), g.er);
    }
    if g.ep > 0.01 {
        rim_color = rim_color.lerp(amber.with_alpha(0.75), g.ep);
    }
    if g.ed > 0.01 {
        rim_color = rim_color.lerp(emerald.with_alpha(0.85), g.ed);
    }
    if g.ee > 0.01 {
        rim_color = rim_color.lerp(coral.with_alpha(0.85), g.ee);
    }
    if dragging {
        rim_color = cobalt.with_alpha(0.90);
    }

    let mic_alpha = (g.eh * (1.0 - g.er) * (1.0 - g.ep) * (1.0 - g.ed) * (1.0 - g.ee)).clamp(0.0, 1.0);
    let idle_alpha = ((1.0 - g.eh) * (1.0 - g.er) * (1.0 - g.ep) * (1.0 - g.ed) * (1.0 - g.ee)).clamp(0.0, 1.0);
    let rec_alpha = g.er;
    let proc_alpha = g.ep * (1.0 - g.er);
    let done_alpha = g.ed * (1.0 - g.er) * (1.0 - g.ep);
    let err_alpha = g.ee * (1.0 - g.er) * (1.0 - g.ep);

    for py_i in 0..h_px {
        let ly = (py_i as f32 + 0.5) / scale;
        let row_off = (py_i * w_px) as usize;
        for px_i in 0..w_px {
            let lx = (px_i as f32 + 0.5) / scale;
            let dx = lx - g.cx;
            let dy = ly - g.cy;

            let mut out = Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            };

            // Soft tight drop shadow (strictly <= 7pt around pill).
            let sd_shadow = sd_rounded_box(dx, dy - 1.5, hw, hh, radius);
            if sd_shadow < 8.0 {
                let s_alpha = (1.0 - smoothstep(-1.0, 7.5, sd_shadow)) * 0.28;
                blend_over(&mut out, Rgba::new(0, 0, 0, s_alpha), 1.0);
            }

            // Subtle outer glow when recording.
            if rec_alpha > 0.01 && sd_shadow < 9.0 {
                let glow_pulse = 0.65 + 0.35 * (time * 4.2).sin();
                let glow = (1.0 - smoothstep(0.0, 8.5, sd_shadow)) * 0.22 * rec_alpha * glow_pulse;
                blend_over(&mut out, coral.with_alpha(glow), 1.0);
            }

            // Main pill body.
            let sd = sd_rounded_box(dx, dy, hw, hh, radius);
            let body_cov = 1.0 - smoothstep(-aa * 0.6, aa * 0.6, sd);
            if body_cov > 0.001 {
                // Subtle top-to-bottom sheen inside the capsule.
                let sheen_t = ((dy / hh) * 0.5 + 0.5).clamp(0.0, 1.0);
                let fill = if dark {
                    base_fill.lerp(Rgba::new(14, 16, 22, 0.96), sheen_t * 0.65)
                } else {
                    base_fill.lerp(Rgba::new(238, 241, 246, 0.96), sheen_t * 0.45)
                };
                blend_over(&mut out, fill, body_cov);

                // Crisp 1px inner border.
                let stroke_cov = (1.0 - smoothstep(0.0, 1.15, (sd + 0.55).abs())) * body_cov;
                if stroke_cov > 0.001 {
                    blend_over(&mut out, rim_color, stroke_cov);
                }
            }

            // --- Idle minimal indicator bar ---
            if idle_alpha > 0.01 && sd < 0.0 {
                let d_bar = sd_rounded_box(dx, dy, 12.5, 1.7, 1.7);
                let bar_cov = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d_bar);
                if bar_cov > 0.001 {
                    let bar_col = if dark {
                        Rgba::new(235, 240, 250, 0.70)
                    } else {
                        Rgba::new(40, 50, 68, 0.55)
                    };
                    blend_over(&mut out, bar_col.with_alpha(idle_alpha), bar_cov);
                }
            }

            // --- Hover state: optically centered mic icon + 4 cobalt wave bars ---
            if mic_alpha > 0.01 && sd < 0.0 {
                let mx = dx + 17.5;
                // Capsule body.
                let d_cap = sd_rounded_box(mx, dy + 1.8, 3.0, 5.2, 3.0);
                let cov_cap = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d_cap);
                blend_over(&mut out, fg.with_alpha(mic_alpha), cov_cap);
                // Cradle arc.
                let r_cradle = 5.8;
                let dist_c = (mx * mx + (dy - 0.8).powi(2)).sqrt();
                if dy >= 0.4 {
                    let cov_arc = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, (dist_c - r_cradle).abs() - 0.75);
                    blend_over(&mut out, fg.with_alpha(mic_alpha), cov_arc);
                }
                // Stem.
                let d_stem = sd_segment(mx, dy, 0.0, 6.6, 0.0, 8.8);
                let cov_stem = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d_stem - 0.75);
                blend_over(&mut out, fg.with_alpha(mic_alpha), cov_stem);

                // Right rhythmic bars.
                for (ox, bh) in [(2.5f32, 2.8f32), (9.5, 5.4), (16.5, 6.8), (23.5, 4.0)] {
                    let d_b = sd_rounded_box(dx - ox, dy, 1.35, bh, 1.35);
                    let cov_b = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d_b);
                    blend_over(&mut out, cobalt.with_alpha(mic_alpha * 0.92), cov_b);
                }
            }

            // --- Recording state: [✕] [live waveform] [✓] ---
            if rec_alpha > 0.01 && sd < 0.0 {
                // Cancel button (left).
                let cdx = lx - g.cancel_cx;
                let d_cancel = (cdx * cdx + dy * dy).sqrt() - g.btn_r;
                let cov_c = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d_cancel);
                if cov_c > 0.001 {
                    let fill_c = if hover_cancel {
                        coral.with_alpha(0.28)
                    } else if dark {
                        Rgba::new(255, 255, 255, 0.08)
                    } else {
                        Rgba::new(15, 23, 42, 0.07)
                    };
                    blend_over(&mut out, fill_c.with_alpha(rec_alpha), cov_c);
                }
                let x_arm = 4.2;
                let d_x1 = sd_segment(cdx, dy, -x_arm, -x_arm, x_arm, x_arm);
                let d_x2 = sd_segment(cdx, dy, x_arm, -x_arm, -x_arm, x_arm);
                let cov_x = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d_x1.min(d_x2) - 0.95);
                let x_col = if hover_cancel { coral } else { muted_fg };
                blend_over(&mut out, x_col.with_alpha(rec_alpha), cov_x);

                // Confirm button (right).
                let kdx = lx - g.confirm_cx;
                let d_conf = (kdx * kdx + dy * dy).sqrt() - g.btn_r;
                let cov_k = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d_conf);
                if cov_k > 0.001 {
                    let fill_k = if hover_confirm {
                        Rgba::new(255, 112, 116, 1.0)
                    } else {
                        coral
                    };
                    blend_over(&mut out, fill_k.with_alpha(rec_alpha), cov_k);
                }
                let d_ck1 = sd_segment(kdx, dy, -4.6, 0.2, -1.3, 3.6);
                let d_ck2 = sd_segment(kdx, dy, -1.3, 3.6, 4.8, -3.4);
                let cov_ck = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d_ck1.min(d_ck2) - 1.05);
                blend_over(
                    &mut out,
                    Rgba::new(255, 255, 255, 1.0).with_alpha(rec_alpha),
                    cov_ck,
                );

                // 9 silky audio-reactive waveform bars centered between buttons.
                let bar_spacing = 10.2;
                let bar_hw = 1.75;
                for (i, &lvl) in wave.iter().enumerate() {
                    let bx = dx - (i as f32 - 4.0) * bar_spacing;
                    if bx.abs() <= bar_hw + 1.5 {
                        let wobble = 0.72 + 0.28 * (time * 6.5 + i as f32 * 0.85).sin();
                        let center_bias = 1.0 - ((i as f32 - 4.0).abs() / 4.5) * 0.35;
                        let bh = (3.0 + lvl * 13.5 * wobble * center_bias).clamp(2.8, 14.5);
                        let d_bar = sd_rounded_box(bx, dy, bar_hw, bh, bar_hw);
                        let cov_b = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d_bar);
                        let bar_col = fg.lerp(coral, (lvl * 0.9).clamp(0.0, 0.75));
                        blend_over(&mut out, bar_col.with_alpha(rec_alpha), cov_b);
                    }
                }
            }

            // --- Processing state: smooth rotating arc + 3 dots ---
            if proc_alpha > 0.01 && sd < 0.0 {
                let sx = dx + 26.0;
                let dist = (sx * sx + dy * dy).sqrt();
                let ring = (dist - 7.5).abs() - 1.3;
                if ring < aa {
                    let angle = dy.atan2(sx);
                    let mut rel = (angle - time * 5.2).rem_euclid(std::f32::consts::TAU);
                    if rel > std::f32::consts::TAU * 0.72 {
                        rel = 0.0;
                    }
                    let arc_fade = (rel / (std::f32::consts::TAU * 0.72)).clamp(0.0, 1.0);
                    if arc_fade > 0.01 {
                        let cov_r = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, ring);
                        blend_over(&mut out, amber.with_alpha(proc_alpha * arc_fade), cov_r);
                    }
                }
                for (i, ox) in [4.0f32, 18.0, 32.0].iter().enumerate() {
                    let phase_d = ((time * 4.5 - i as f32 * 0.75).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                    let r = 2.1 + 1.1 * phase_d;
                    let d_dot = ((dx - ox).powi(2) + dy * dy).sqrt() - r;
                    let cov_d = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d_dot);
                    blend_over(
                        &mut out,
                        muted_fg.lerp(fg, phase_d).with_alpha(proc_alpha),
                        cov_d,
                    );
                }
            }

            // --- Done state: crisp emerald checkmark ---
            if done_alpha > 0.01 && sd < 0.0 {
                let d1 = sd_segment(dx, dy, -9.0, 0.5, -2.5, 7.0);
                let d2 = sd_segment(dx, dy, -2.5, 7.0, 9.5, -6.5);
                let cov = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d1.min(d2) - 1.7);
                blend_over(&mut out, emerald.with_alpha(done_alpha), cov);
            }

            // --- Error state: crisp coral cross ---
            if err_alpha > 0.01 && sd < 0.0 {
                let a = 6.5;
                let d1 = sd_segment(dx, dy, -a, -a, a, a);
                let d2 = sd_segment(dx, dy, a, -a, -a, a);
                let cov = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d1.min(d2) - 1.6);
                blend_over(&mut out, coral.with_alpha(err_alpha), cov);
            }

            // Subtle unused-parameter silence for phase (drives future tweaks).
            let _ = phase;

            pixels[row_off + px_i as usize] = pack_bgra(out);
        }
    }
}

fn render_close_target(
    pixels: &mut [u32],
    w_px: i32,
    h_px: i32,
    scale: f32,
    alpha: f32,
    hot_t: f32,
) {
    let cx = TARGET_SIZE_PT * 0.5;
    let cy = TARGET_SIZE_PT * 0.5;
    let aa = 1.0 / scale;
    let r = lerp(24.0, 29.0, ease_out(hot_t));
    let coral = Rgba::new(255, 90, 95, 1.0);
    let base = Rgba::new(22, 25, 34, 0.88).lerp(Rgba::new(72, 28, 32, 0.94), hot_t);
    let stroke_col = Rgba::new(255, 255, 255, 0.22).lerp(coral.with_alpha(0.95), hot_t);

    for py_i in 0..h_px {
        let ly = (py_i as f32 + 0.5) / scale;
        let row_off = (py_i * w_px) as usize;
        for px_i in 0..w_px {
            let lx = (px_i as f32 + 0.5) / scale;
            let dx = lx - cx;
            let dy = ly - cy;
            let dist = (dx * dx + dy * dy).sqrt();

            let mut out = Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            };

            let d_glow = dist - r;
            if d_glow < 14.0 {
                let g = (1.0 - smoothstep(-2.0, 14.0, d_glow)) * (0.20 + 0.25 * hot_t) * alpha;
                blend_over(&mut out, coral.with_alpha(g), 1.0);
            }

            let d_circle = dist - r;
            let cov = 1.0 - smoothstep(-aa * 0.6, aa * 0.6, d_circle);
            if cov > 0.001 {
                blend_over(&mut out, base.with_alpha(alpha), cov);
                let rim_cov = (1.0 - smoothstep(0.0, 1.2, (d_circle + 0.6).abs())) * cov;
                blend_over(&mut out, stroke_col.with_alpha(alpha), rim_cov);
            }

            // Crisp expanding halo when hot.
            if hot_t > 0.02 {
                let d_ring = (dist - (r + 6.0)).abs() - 0.8;
                let cov_r = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d_ring);
                blend_over(&mut out, coral.with_alpha(alpha * hot_t * 0.65), cov_r);
            }

            // Crisp centered × glyph.
            let arm = lerp(6.5, 8.0, hot_t);
            let d1 = sd_segment(dx, dy, -arm, -arm, arm, arm);
            let d2 = sd_segment(dx, dy, arm, -arm, -arm, arm);
            let cov_x = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d1.min(d2) - 1.35);
            let x_col = Rgba::new(225, 230, 240, 0.90).lerp(Rgba::new(255, 255, 255, 1.0), hot_t);
            blend_over(&mut out, x_col.with_alpha(alpha), cov_x);

            pixels[row_off + px_i as usize] = pack_bgra(out);
        }
    }
}

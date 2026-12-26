//! The floating glass pill, drawn with Windows.UI.Composition so that the blur,
//! rounded corners and animations are done by the desktop compositor.
use crate::audio::{Meter, BARS};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, Result, BOOL};
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::WinRT::Composition::*;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Color;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub enum Cmd {
    /// Nothing is being dictated.
    Idle,
    /// Bars follow the microphone. `locked` shows the cancel and stop buttons,
    /// `prompt` tints the bars because the dictation will become a prompt.
    Listening { meter: Meter, locked: bool, prompt: bool },
    Working,
    /// Short message above the pill.
    Notice(String),
    /// Whether the small idle bar is visible, and the hover hint.
    Config { show_idle: bool, hint: String },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Click {
    Start,
    Cancel,
    Stop,
}

static THREAD: AtomicU32 = AtomicU32::new(0);

#[derive(Clone)]
pub struct Overlay(Sender<Cmd>);

impl Overlay {
    pub fn send(&self, c: Cmd) {
        let _ = self.0.send(c);
        unsafe {
            let _ = PostThreadMessageW(THREAD.load(Ordering::Relaxed), WM_APP, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn start(on_click: impl Fn(Click) + Send + 'static) -> Overlay {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("overlay".into())
        .spawn(move || {
            if let Err(e) = unsafe { run(rx, on_click) } {
                crate::log(&format!("overlay failed: {e}"));
            }
        })
        .unwrap();
    Overlay(tx)
}

// Window size in DIPs. The pill sits at the bottom centre, notices above it.
const WIN: (f32, f32) = (460.0, 170.0);
const PILL_BOTTOM: f32 = 18.0;
const CARD_BOTTOM: f32 = 66.0;

fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color { A: (a * 255.0).round() as u8, R: r, G: g, B: b }
}

fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

/// Damped spring; feels like the system's own fluent motion.
struct Spring {
    x: f32,
    v: f32,
    to: f32,
}

impl Spring {
    fn new(x: f32) -> Self {
        Self { x, v: 0.0, to: x }
    }

    fn step(&mut self, dt: f32, stiffness: f32, damping: f32) -> f32 {
        // small fixed steps keep it stable after a hitch
        let n = (dt / 0.004).ceil().max(1.0) as i32;
        let h = dt / n as f32;
        for _ in 0..n {
            self.v += (stiffness * (self.to - self.x) - damping * self.v) * h;
            self.x += self.v * h;
        }
        self.x
    }

    fn resting(&self) -> bool {
        (self.x - self.to).abs() < 0.004 && self.v.abs() < 0.02
    }
}

/// Rounded sheet of dark glass: blurred backdrop, tint, light edge, soft shadow.
struct Glass {
    root: ContainerVisual,
    backdrop: SpriteVisual,
    clip: RectangleClip,
    fill: CompositionRoundedRectangleGeometry,
    edge: CompositionRoundedRectangleGeometry,
    shadow: Vec<CompositionRoundedRectangleGeometry>,
}

impl Glass {
    fn new(c: &Compositor) -> Result<Self> {
        let root = c.CreateContainerVisual()?;
        let kids = root.Children()?;
        let area = v2(WIN.0, WIN.1);

        let sh = c.CreateShapeVisual()?;
        sh.SetSize(area)?;
        let mut shadow = vec![];
        for _ in 0..10 {
            let g = c.CreateRoundedRectangleGeometry()?;
            let s = c.CreateSpriteShapeWithGeometry(&g)?;
            s.SetFillBrush(&c.CreateColorBrushWithColor(rgba(0, 0, 0, 0.020))?)?;
            sh.Shapes()?.Append(&s)?;
            shadow.push(g);
        }
        kids.InsertAtTop(&sh)?;

        let backdrop = c.CreateSpriteVisual()?;
        backdrop.SetBrush(&c.CreateHostBackdropBrush()?)?;
        let clip = c.CreateRectangleClip()?;
        backdrop.SetClip(&clip)?;
        kids.InsertAtTop(&backdrop)?;

        let top = c.CreateShapeVisual()?;
        top.SetSize(area)?;
        let fill = c.CreateRoundedRectangleGeometry()?;
        let s = c.CreateSpriteShapeWithGeometry(&fill)?;
        s.SetFillBrush(&gradient(c, &[(0.0, rgba(38, 36, 44, 0.66)), (0.5, rgba(16, 15, 20, 0.74)), (1.0, rgba(10, 9, 13, 0.80))])?)?;
        top.Shapes()?.Append(&s)?;
        let edge = c.CreateRoundedRectangleGeometry()?;
        let s = c.CreateSpriteShapeWithGeometry(&edge)?;
        s.SetStrokeThickness(1.0)?;
        s.SetStrokeBrush(&gradient(c, &[(0.0, rgba(255, 255, 255, 0.46)), (0.45, rgba(255, 255, 255, 0.16)), (1.0, rgba(255, 255, 255, 0.24))])?)?;
        top.Shapes()?.Append(&s)?;
        kids.InsertAtTop(&top)?;

        Ok(Self { root, backdrop, clip, fill, edge, shadow })
    }

    fn place(&self, x: f32, y: f32, w: f32, h: f32, r: f32) -> Result<()> {
        let r = r.min(h / 2.0).min(w / 2.0);
        self.backdrop.SetOffset(Vector3 { X: x, Y: y, Z: 0.0 })?;
        self.backdrop.SetSize(v2(w, h))?;
        // half a pixel inside the edge line, so the clip never peeks out
        self.clip.SetLeft(0.5)?;
        self.clip.SetTop(0.5)?;
        self.clip.SetRight(w - 0.5)?;
        self.clip.SetBottom(h - 0.5)?;
        for f in [RectangleClip::SetTopLeftRadius, RectangleClip::SetTopRightRadius, RectangleClip::SetBottomLeftRadius, RectangleClip::SetBottomRightRadius] {
            f(&self.clip, v2(r, r))?;
        }
        rounded(&self.fill, x, y, w, h, r)?;
        rounded(&self.edge, x + 0.5, y + 0.5, w - 1.0, h - 1.0, r - 0.5)?;
        for (i, g) in self.shadow.iter().enumerate() {
            let d = (i as f32 + 1.0) * (h / 34.0).clamp(0.35, 1.0) * 1.1;
            rounded(g, x - d, y - d + 2.0, w + 2.0 * d, h + 2.0 * d, r + d)?;
        }
        Ok(())
    }
}

fn rounded(g: &CompositionRoundedRectangleGeometry, x: f32, y: f32, w: f32, h: f32, r: f32) -> Result<()> {
    g.SetOffset(v2(x, y))?;
    g.SetSize(v2(w.max(0.0), h.max(0.0)))?;
    g.SetCornerRadius(v2(r.max(0.0), r.max(0.0)))
}

fn gradient(c: &Compositor, stops: &[(f32, Color)]) -> Result<CompositionLinearGradientBrush> {
    let b = c.CreateLinearGradientBrush()?;
    b.SetStartPoint(v2(0.0, 0.0))?;
    b.SetEndPoint(v2(0.0, 1.0))?;
    for (o, col) in stops {
        b.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(*o, *col)?)?;
    }
    Ok(b)
}

/// Round button with a centre point relative to its own visual.
struct Button {
    visual: ShapeVisual,
    disc: CompositionColorBrush,
}

impl Button {
    const R: f32 = 12.5;

    fn new(c: &Compositor, stop: bool) -> Result<Self> {
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(2.0 * Self::R, 2.0 * Self::R))?;
        visual.SetCenterPoint(Vector3 { X: Self::R, Y: Self::R, Z: 0.0 })?;
        let g = c.CreateEllipseGeometry()?;
        g.SetCenter(v2(Self::R, Self::R))?;
        g.SetRadius(v2(Self::R, Self::R))?;
        let disc = c.CreateColorBrush()?;
        let s = c.CreateSpriteShapeWithGeometry(&g)?;
        s.SetFillBrush(&disc)?;
        visual.Shapes()?.Append(&s)?;
        let white = c.CreateColorBrushWithColor(rgba(255, 255, 255, 1.0))?;
        if stop {
            let q = c.CreateRoundedRectangleGeometry()?;
            rounded(&q, Self::R - 4.0, Self::R - 4.0, 8.0, 8.0, 2.0)?;
            let s = c.CreateSpriteShapeWithGeometry(&q)?;
            s.SetFillBrush(&white)?;
            visual.Shapes()?.Append(&s)?;
        } else {
            for (a, b) in [((-3.6, -3.6), (3.6, 3.6)), ((3.6, -3.6), (-3.6, 3.6))] {
                let l = c.CreateLineGeometry()?;
                l.SetStart(v2(Self::R + a.0, Self::R + a.1))?;
                l.SetEnd(v2(Self::R + b.0, Self::R + b.1))?;
                let s = c.CreateSpriteShapeWithGeometry(&l)?;
                s.SetStrokeBrush(&white)?;
                s.SetStrokeThickness(1.7)?;
                s.SetStrokeStartCap(CompositionStrokeCap::Round)?;
                s.SetStrokeEndCap(CompositionStrokeCap::Round)?;
                visual.Shapes()?.Append(&s)?;
            }
        }
        Ok(Self { visual, disc })
    }

    fn update(&self, cx: f32, cy: f32, show: f32, color: Color) -> Result<()> {
        self.visual.SetOffset(Vector3 { X: cx - Self::R, Y: cy - Self::R, Z: 0.0 })?;
        self.visual.SetOpacity(show)?;
        let s = 0.5 + 0.5 * show;
        self.visual.SetScale(Vector3 { X: s, Y: s, Z: 1.0 })?;
        self.disc.SetColor(color)
    }
}

/// DirectWrite text on composition surfaces.
struct Text {
    write: IDWriteFactory,
    format: IDWriteTextFormat,
    graphics: Option<CompositionGraphicsDevice>,
}

impl Text {
    const MAX_W: f32 = 380.0;

    unsafe fn new() -> Result<Self> {
        let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let format = write.CreateTextFormat(
            w!("Segoe UI Variable Text"),
            None,
            DWRITE_FONT_WEIGHT_MEDIUM,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            13.0,
            w!("de"),
        )?;
        format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        Ok(Self { write, format, graphics: None })
    }

    unsafe fn device(c: &Compositor) -> Result<CompositionGraphicsDevice> {
        let mut d3d = None;
        let make = |kind, out: &mut Option<ID3D11Device>| {
            D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(out), None, None)
        };
        make(D3D_DRIVER_TYPE_HARDWARE, &mut d3d).or_else(|_| make(D3D_DRIVER_TYPE_WARP, &mut d3d))?;
        let dxgi: IDXGIDevice = d3d.unwrap().cast()?;
        let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dev = d2d.CreateDevice(&dxgi)?;
        c.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&dev)
    }

    /// Returns a visual with the text and its size in DIPs.
    unsafe fn render(&mut self, c: &Compositor, text: &str, scale: f32) -> Result<(SpriteVisual, f32, f32)> {
        self.try_render(c, text, scale).or_else(|_| {
            self.graphics = None; // device lost (driver update, GPU reset)
            self.try_render(c, text, scale)
        })
    }

    unsafe fn try_render(&mut self, c: &Compositor, text: &str, scale: f32) -> Result<(SpriteVisual, f32, f32)> {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let layout = self.write.CreateTextLayout(&utf16, &self.format, Self::MAX_W, 80.0)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut m)?;
        let (w, h) = (m.width.ceil() + 2.0, m.height.ceil());
        layout.SetMaxWidth(w)?;

        if self.graphics.is_none() {
            self.graphics = Some(Self::device(c)?);
        }
        let surface = self.graphics.as_ref().unwrap().CreateDrawingSurface(
            Size { Width: (w * scale).ceil(), Height: (h * scale).ceil() },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
        let mut off = POINT::default();
        let ctx: ID2D1DeviceContext = interop.BeginDraw(None, &mut off)?;
        ctx.SetDpi(96.0 * scale, 96.0 * scale);
        ctx.Clear(None);
        ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let brush = ctx.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.94 }, None)?;
        ctx.DrawTextLayout(Vector2 { X: off.x as f32 / scale, Y: off.y as f32 / scale }, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
        interop.EndDraw()?;

        let v = c.CreateSpriteVisual()?;
        v.SetSize(v2((w * scale).ceil() / scale, (h * scale).ceil() / scale))?;
        v.SetBrush(&c.CreateSurfaceBrushWithSurface(&surface)?)?;
        Ok((v, w, h))
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Idle,
    Listening,
    Working,
}

thread_local! {
    static CLICKS: RefCell<Vec<(i32, i32)>> = const { RefCell::new(vec![]) };
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP => {
            CLICKS.with(|c| c.borrow_mut().push(((lp.0 & 0xFFFF) as i16 as i32, (lp.0 >> 16) as i16 as i32)));
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if let Ok(c) = LoadCursorW(None, IDC_HAND) {
                SetCursor(Some(c));
            }
            LRESULT(1)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Monitor of the focused window, its scale and work area.
unsafe fn placement() -> (f32, RECT, bool) {
    let fg = GetForegroundWindow();
    let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(mon, &mut mi);
    let (mut dx, mut dy) = (96, 96);
    let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    let mut r = RECT::default();
    let _ = GetWindowRect(fg, &mut r);
    let mut class = [0u16; 64];
    let n = GetClassNameW(fg, &mut class);
    let class = String::from_utf16_lossy(&class[..n as usize]);
    let desktop = matches!(class.as_str(), "Progman" | "WorkerW" | "XamlExplorerHostIslandWindow" | "Windows.UI.Core.CoreWindow");
    let fullscreen = !fg.is_invalid() && !desktop && r == mi.rcMonitor;
    (dx as f32 / 96.0, mi.rcWork, fullscreen)
}

unsafe fn run(rx: Receiver<Cmd>, on_click: impl Fn(Click)) -> Result<()> {
    THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
    let _queue = CreateDispatcherQueueController(DispatcherQueueOptions {
        dwSize: size_of::<DispatcherQueueOptions>() as u32,
        threadType: DQTYPE_THREAD_CURRENT,
        apartmentType: DQTAT_COM_STA,
    })?;

    let inst = GetModuleHandleW(None)?;
    let class = w!("WhispreplyOverlay");
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: class, ..Default::default() });
    let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
    let hwnd = CreateWindowExW(ex, class, w!("Whispreply"), WS_POPUP, 0, 0, 10, 10, None, None, Some(inst.into()), None)?;
    SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
    let on = BOOL(1);
    let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4);

    let c = Compositor::new()?;
    let target: DesktopWindowTarget = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, true)?;
    let root = c.CreateContainerVisual()?;
    target.SetRoot(&root)?;

    let pill = Glass::new(&c)?;
    root.Children()?.InsertAtTop(&pill.root)?;
    let bars_visual = c.CreateShapeVisual()?;
    bars_visual.SetSize(v2(WIN.0, WIN.1))?;
    let bar_color = c.CreateColorBrushWithColor(rgba(255, 255, 255, 1.0))?;
    let bars: Vec<CompositionRoundedRectangleGeometry> = (0..BARS)
        .map(|_| {
            let g = c.CreateRoundedRectangleGeometry()?;
            let s = c.CreateSpriteShapeWithGeometry(&g)?;
            s.SetFillBrush(&bar_color)?;
            bars_visual.Shapes()?.Append(&s)?;
            Ok(g)
        })
        .collect::<Result<_>>()?;
    pill.root.Children()?.InsertAtTop(&bars_visual)?;
    let cancel = Button::new(&c, false)?;
    let stop = Button::new(&c, true)?;
    pill.root.Children()?.InsertAtTop(&cancel.visual)?;
    pill.root.Children()?.InsertAtTop(&stop.visual)?;

    let card = Glass::new(&c)?;
    card.root.SetOpacity(0.0)?;
    root.Children()?.InsertAtTop(&card.root)?;
    let mut text = Text::new()?;
    let mut card_text: Option<(SpriteVisual, f32, f32)> = None;

    let (mut mode, mut locked, mut meter) = (Mode::Idle, false, None::<Meter>);
    let (mut show_idle, mut hint) = (true, String::new());
    let mut notice: Option<(String, Instant)> = None;
    let mut shown_text = String::new();
    let (mut pw, mut ph, mut vis, mut btn, mut bar_op, mut card_op) =
        (Spring::new(30.0), Spring::new(6.0), Spring::new(0.0), Spring::new(0.0), Spring::new(0.0), Spring::new(0.0));
    let mut levels = [0.0f32; BARS];
    let (mut place, mut placed_at) = (placement(), Instant::now());
    let mut current_rect = RECT::default();
    let (mut hover, mut hover_since) = (false, Instant::now());
    let (mut visible, mut interactive) = (false, false);
    let started = Instant::now();
    let mut last = Instant::now();

    loop {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if msg.message == WM_QUIT {
                return Ok(());
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let mut moved = false;
        for cmd in rx.try_iter() {
            match cmd {
                Cmd::Idle => {
                    mode = Mode::Idle;
                    meter = None;
                }
                Cmd::Listening { meter: m, locked: l, prompt } => {
                    bar_color.SetColor(if prompt { rgba(196, 170, 255, 1.0) } else { rgba(255, 255, 255, 1.0) })?;
                    moved |= mode != Mode::Listening;
                    mode = Mode::Listening;
                    locked = l;
                    meter = Some(m);
                    notice = None;
                }
                Cmd::Working => mode = Mode::Working,
                Cmd::Notice(t) => {
                    moved = true;
                    let secs = 2.2 + t.chars().count() as f32 * 0.045;
                    notice = Some((t, Instant::now() + Duration::from_secs_f32(secs)));
                }
                Cmd::Config { show_idle: s, hint: h } => {
                    show_idle = s;
                    hint = h;
                }
            }
        }
        let now = Instant::now();
        let dt = (now - last).as_secs_f32().min(0.05);
        last = now;
        if notice.as_ref().is_some_and(|n| n.1 < now) {
            notice = None;
        }

        // Follow the focused monitor, but do not jump while dictating.
        if moved || (mode == Mode::Idle && notice.is_none() && placed_at.elapsed() > Duration::from_millis(400)) {
            place = placement();
            placed_at = now;
        }
        let (scale, work, fullscreen) = place;
        let size = ((WIN.0 * scale).round() as i32, (WIN.1 * scale).round() as i32);
        let rect = RECT {
            left: (work.left + work.right - size.0) / 2,
            top: work.bottom - size.1,
            right: (work.left + work.right - size.0) / 2 + size.0,
            bottom: work.bottom,
        };

        let want = mode != Mode::Idle || notice.is_some() || (show_idle && !fullscreen);
        vis.to = want as u8 as f32;
        let (cx, base) = (WIN.0 / 2.0, WIN.1 - PILL_BOTTOM);

        // Hit testing by hand: the window only takes the mouse while it is over the pill.
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let (mx, my) = ((pt.x - rect.left) as f32 / scale, (pt.y - rect.top) as f32 / scale);
        let pad = if mode == Mode::Idle { 7.0 } else { 0.0 };
        let over = want && (mx - cx).abs() <= pw.x / 2.0 + pad && my >= base - ph.x - pad && my <= base + pad;
        if over != hover {
            hover = over;
            hover_since = now;
        }
        let takes_mouse = over && (mode == Mode::Idle || (mode == Mode::Listening && locked));
        if takes_mouse != interactive {
            interactive = takes_mouse;
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let t = WS_EX_TRANSPARENT.0 as isize;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, if takes_mouse { style & !t } else { style | t });
        }

        let half = pw.x / 2.0;
        let (cancel_x, stop_x) = (cx - half + 19.0, cx + half - 19.0);
        let mid = base - ph.x / 2.0;
        for (x, _) in CLICKS.with(|c| std::mem::take(&mut *c.borrow_mut())) {
            let x = x as f32 / scale;
            match mode {
                Mode::Idle => on_click(Click::Start),
                Mode::Listening if locked && x < cancel_x + 15.0 => on_click(Click::Cancel),
                Mode::Listening if locked && x > stop_x - 15.0 => on_click(Click::Stop),
                _ => {}
            }
        }

        let hovered_idle = mode == Mode::Idle && hover;
        (pw.to, ph.to) = match mode {
            Mode::Idle if hovered_idle => (92.0, 30.0),
            Mode::Idle => (44.0, 9.0),
            Mode::Listening if locked => (166.0, 40.0),
            _ => (104.0, 36.0),
        };
        btn.to = (mode == Mode::Listening && locked) as u8 as f32;
        bar_op.to = (mode != Mode::Idle || hovered_idle) as u8 as f32;

        let card_wanted = match &notice {
            Some((t, _)) => Some(t.clone()),
            None if hovered_idle && hover_since.elapsed() > Duration::from_millis(250) => Some(hint.clone()),
            None => None,
        }
        .filter(|t| !t.is_empty());
        card_op.to = card_wanted.is_some() as u8 as f32;
        if let Some(t) = card_wanted.filter(|t| *t != shown_text) {
            if let Some((old, ..)) = card_text.take() {
                card.root.Children()?.Remove(&old)?;
            }
            match text.render(&c, &t, scale) {
                Ok((v, w, h)) => {
                    let (cw, ch) = (w + 30.0, h + 20.0);
                    let (x, y) = (cx - cw / 2.0, WIN.1 - CARD_BOTTOM - ch);
                    card.place(x, y, cw, ch, 13.0)?;
                    v.SetOffset(Vector3 { X: x + 15.0, Y: y + 10.0, Z: 0.0 })?;
                    card.root.Children()?.InsertAtTop(&v)?;
                    card_text = Some((v, w, h));
                }
                Err(e) => crate::log(&format!("overlay text: {e}")),
            }
            shown_text = t;
        }

        // Bars
        let t = started.elapsed().as_secs_f32();
        let target: [f32; BARS] = match (mode, &meter) {
            (Mode::Listening, Some(m)) => {
                let raw = m.bars();
                // a slight ripple so that neighbouring bars never move in lockstep
                std::array::from_fn(|i| raw[i] * (0.82 + 0.18 * (t * 9.0 + i as f32 * 1.9).sin()))
            }
            (Mode::Working, _) => std::array::from_fn(|i| 0.10 + 0.26 * (0.5 + 0.5 * (t * 7.0 - i as f32 * 0.62).sin()).powi(3)),
            _ => [0.0; BARS],
        };
        for (l, to) in levels.iter_mut().zip(target) {
            let k = if to > *l { 26.0 } else { 11.0 };
            *l += (to - *l) * (1.0 - (-k * dt).exp());
        }

        // Spring towards the new shape
        pw.step(dt, 420.0, 33.0);
        ph.step(dt, 420.0, 33.0);
        vis.step(dt, 300.0, 34.0);
        btn.step(dt, 380.0, 36.0);
        bar_op.step(dt, 420.0, 40.0);
        card_op.step(dt, 340.0, 36.0);

        if rect != current_rect || (want && !visible) {
            SetWindowPos(hwnd, Some(HWND_TOPMOST), rect.left, rect.top, size.0, size.1, SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
            root.SetScale(Vector3 { X: scale, Y: scale, Z: 1.0 })?;
            current_rect = rect;
            visible = true;
        } else if moved {
            // the taskbar and other topmost windows may have been raised since
            SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE)?;
        }
        if !want && visible && vis.x < 0.01 {
            let _ = ShowWindow(hwnd, SW_HIDE);
            visible = false;
        }

        let half = pw.x / 2.0;
        pill.root.SetOpacity(vis.x.clamp(0.0, 1.0))?;
        pill.place(cx - half, base - ph.x, pw.x, ph.x, ph.x)?;
        bars_visual.SetOpacity(bar_op.x.clamp(0.0, 1.0) * if hovered_idle { 0.75 } else { 1.0 })?;
        let (bw, pitch) = (3.0, 6.0);
        let max = (ph.x - 14.0).max(2.0);
        for (i, g) in bars.iter().enumerate() {
            let bh = (3.0 + levels[i] * (max - 3.0)).min(ph.x);
            let x = cx + (i as f32 - (BARS as f32 - 1.0) / 2.0) * pitch - bw / 2.0;
            rounded(g, x, mid - bh / 2.0, bw, bh, bw / 2.0)?;
        }
        let near = |x: f32| over && (mx - x).abs() < 14.0;
        let show = btn.x.clamp(0.0, 1.0);
        cancel.update(cx - half + 19.0, mid, show, rgba(255, 255, 255, if near(cancel_x) { 0.32 } else { 0.18 }))?;
        stop.update(cx + half - 19.0, mid, show, if near(stop_x) { rgba(255, 92, 84, 1.0) } else { rgba(240, 68, 62, 1.0) })?;
        let co = card_op.x.clamp(0.0, 1.0);
        card.root.SetOpacity(co)?;
        card.root.SetOffset(Vector3 { X: 0.0, Y: (1.0 - co) * 6.0, Z: 0.0 })?;

        let busy = mode != Mode::Idle || ![&pw, &ph, &vis, &btn, &bar_op, &card_op].iter().all(|s| s.resting());
        if busy {
            let _ = DwmFlush(); // one step per displayed frame
        } else {
            let wait = if !visible { 400 } else if hover { 16 } else { 60 };
            MsgWaitForMultipleObjects(None, false, wait, QS_ALLINPUT);
            last = Instant::now();
        }
    }
}

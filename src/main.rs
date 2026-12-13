#![windows_subsystem = "windows"]
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    os::windows::ffi::OsStringExt,
    ptr::{null, null_mut},
};
use windows_sys::{
    w,
    Win32::{
        Foundation::*,
        Graphics::{Gdi::*, GdiPlus as gp},
        System::{DataExchange::*, LibraryLoader::*},
        UI::{
            Controls::Dialogs::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*,
            WindowsAndMessaging::*,
        },
    },
};

const MINT: u32 = 0xd1e969;
const DARK: u32 = 0x281d16;
const RED: u32 = 0x3d47ff;
const TRAY: u32 = WM_APP + 1;
const SNAP: u32 = WM_APP + 2;
const CLASS: *const u16 = w!("Jason.ScreenShot.Overlay");
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn alert(h: HWND, s: &str) {
    MessageBoxW(h, wide(s).as_ptr(), w!("ScreenShot"), MB_ICONWARNING);
}
fn pt(x: i32, y: i32) -> POINT {
    POINT { x, y }
}
fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
fn bounds(a: POINT, b: POINT) -> RECT {
    rect(
        a.x.min(b.x),
        a.y.min(b.y),
        (a.x - b.x).abs(),
        (a.y - b.y).abs(),
    )
}
fn width(r: RECT) -> i32 {
    r.right - r.left
}
fn height(r: RECT) -> i32 {
    r.bottom - r.top
}
fn inside(r: RECT, p: POINT) -> bool {
    p.x >= r.left && p.y >= r.top && p.x < r.right && p.y < r.bottom
}
fn limit(r: RECT, p: POINT) -> POINT {
    pt(
        p.x.clamp(r.left, r.right - 1),
        p.y.clamp(r.top, r.bottom - 1),
    )
}
struct Surface {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    data: *mut u8,
    w: i32,
    h: i32,
}
impl Surface {
    unsafe fn new(w: i32, h: i32) -> Result<Self, String> {
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..zeroed()
        };
        let dc = CreateCompatibleDC(null_mut());
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let old = SelectObject(dc, bmp);
        let s = Self {
            dc,
            bmp,
            old,
            data: bits.cast(),
            w,
            h,
        };
        if old.is_null() || bits.is_null() {
            return Err("无法创建截图缓冲区".into());
        }
        Ok(s)
    }
    unsafe fn pixels(&mut self) -> &mut [u8] {
        GdiFlush();
        std::slice::from_raw_parts_mut(self.data, self.w as usize * self.h as usize * 4)
    }
    unsafe fn copy_from(&self, src: HDC, x: i32, y: i32) -> bool {
        BitBlt(self.dc, 0, 0, self.w, self.h, src, x, y, SRCCOPY) != 0
    }
    unsafe fn png(&mut self, path: std::ffi::OsString) -> Result<(), String> {
        let (w, h) = (self.w as u32, self.h as u32);
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, w, h);
            enc.set_color(png::ColorType::Rgba);
            let mut writer = enc.write_header().map_err(|e| e.to_string())?;
            let data = self.pixels();
            for p in data.chunks_exact_mut(4) {
                p.swap(0, 2);
                p[3] = 255
            }
            writer.write_image_data(data).map_err(|e| e.to_string())?;
            writer.finish().map_err(|e| e.to_string())?;
        }
        std::fs::write(path, bytes).map_err(|e| e.to_string())
    }
    unsafe fn clipboard_bitmap(&self) -> Result<HBITMAP, String> {
        let screen = GetDC(null_mut());
        let bmp = CreateCompatibleBitmap(screen, self.w, self.h);
        ReleaseDC(null_mut(), screen);
        let dc = CreateCompatibleDC(null_mut());
        let old = SelectObject(dc, bmp);
        let copied =
            !old.is_null() && BitBlt(dc, 0, 0, self.w, self.h, self.dc, 0, 0, SRCCOPY) != 0;
        SelectObject(dc, old);
        DeleteDC(dc);
        if copied {
            Ok(bmp)
        } else {
            DeleteObject(bmp);
            Err("创建剪贴板位图失败".into())
        }
    }
    unsafe fn clipboard(&self, h: HWND) -> Result<(), String> {
        let bmp = self.clipboard_bitmap()?;
        {
            for _ in 0..10 {
                if OpenClipboard(h) != 0 {
                    let ok = EmptyClipboard() != 0 && !SetClipboardData(2, bmp).is_null();
                    CloseClipboard();
                    if ok {
                        return Ok(());
                    }
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        DeleteObject(bmp);
        Err("复制失败，请重试".into())
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

unsafe fn shape(dc: HDC, color: u32, draw: impl FnOnce()) {
    let b = CreateSolidBrush(color);
    let old = SelectObject(dc, b);
    let pen = SelectObject(dc, GetStockObject(NULL_PEN));
    draw();
    SelectObject(dc, pen);
    SelectObject(dc, old);
    DeleteObject(b);
}
unsafe fn rounded(dc: HDC, r: RECT, c: u32, d: i32) {
    shape(dc, c, || {
        RoundRect(dc, r.left, r.top, r.right, r.bottom, d, d);
    })
}
unsafe fn line(dc: HDC, points: &[POINT], c: u32, n: i32) {
    let pen = CreatePen(PS_SOLID, n, c);
    let old = SelectObject(dc, pen);
    Polyline(dc, points.as_ptr(), points.len() as _);
    SelectObject(dc, old);
    DeleteObject(pen);
}
struct GraphicsRuntime(usize);
impl GraphicsRuntime {
    unsafe fn start() -> Result<Self, String> {
        let mut token = 0;
        let input = gp::GdiplusStartupInput {
            GdiplusVersion: 1,
            ..zeroed()
        };
        if gp::GdiplusStartup(&mut token, &input, null_mut()) != 0 {
            return Err("无法初始化 GDI+ 绘图".into());
        }
        Ok(Self(token))
    }
}
impl Drop for GraphicsRuntime {
    fn drop(&mut self) {
        unsafe { gp::GdiplusShutdown(self.0) }
    }
}

// Only antialias the annotation geometry. Keep the underlying capture at native resolution.
unsafe fn smooth(dc: HDC, color: u32, paint: impl FnOnce(*mut gp::GpGraphics, *mut gp::GpBrush)) {
    let mut g = null_mut();
    if gp::GdipCreateFromHDC(dc, &mut g) != 0 {
        return;
    }
    let mut brush = null_mut();
    let argb = 0xff000000 | (color & 255) << 16 | (color & 0xff00) | color >> 16;
    if gp::GdipCreateSolidFill(argb, &mut brush) == 0 {
        gp::GdipSetSmoothingMode(g, gp::SmoothingModeAntiAlias8x8);
        paint(g, brush.cast());
        gp::GdipDeleteBrush(brush.cast());
    }
    gp::GdipDeleteGraphics(g);
}
unsafe fn arrow(dc: HDC, a: POINT, b: POINT, c: u32, n: i32) {
    let (x, y) = ((b.x - a.x) as f32, (b.y - a.y) as f32);
    let len = x.hypot(y);
    if len < 1. {
        return;
    }
    let head = (n as f32 * 5.).min(len * 0.6);
    let half = (n as f32 / 2.).min(head * 0.35);
    let at = |along: f32, side: f32| gp::PointF {
        X: a.x as f32 + (along * x - side * y) / len,
        Y: a.y as f32 + (along * y + side * x) / len,
    };
    let base = len - head;
    let points = [
        at(0., half),
        at(base, half),
        at(base, head * 0.4),
        at(len, 0.),
        at(base, -head * 0.4),
        at(base, -half),
        at(0., -half),
    ];
    smooth(dc, c, |g, brush| {
        gp::GdipFillPolygon(
            g,
            brush,
            points.as_ptr(),
            points.len() as _,
            gp::FillModeWinding,
        );
    });
}
unsafe fn dashed_border(dc: HDC, r: RECT) {
    let pen = CreatePen(PS_DASH, 1, MINT);
    let prev = SelectObject(dc, pen);
    let mode = SetBkMode(dc, TRANSPARENT as _);
    let (x, y, u, v) = (r.left - 1, r.top - 1, r.right, r.bottom);
    let corners = [pt(x, y), pt(u, y), pt(u, v), pt(x, v), pt(x, y)];
    Polyline(dc, corners.as_ptr(), 5);
    SetBkMode(dc, mode);
    SelectObject(dc, prev);
    DeleteObject(pen);
}
unsafe fn font(n: i32) -> HFONT {
    CreateFontW(
        -n,
        0,
        0,
        0,
        500,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        w!("Microsoft YaHei UI"),
    )
}
#[derive(Clone, Copy)]
struct Callout {
    color: u32,
    tip: POINT,
    body: RECT,
}
impl Callout {
    fn place(area: RECT, tip: POINT, end: POINT, k: i32) -> Self {
        // The pointer is the far corner. The tail grows from the fixed first point.
        let dx = end.x - tip.x;
        let dy = end.y - tip.y;
        let length = dx.abs().max(dy.abs()).max(1);
        let gap = (length / 4).min(36 * k / 100);
        let mut near = pt(tip.x + gap * dx / length, tip.y + gap * dy / length);
        // Keep the actual mouse coordinate as the far corner even on shallow drags.
        if near.x == end.x {
            near.x += if end.x > area.left { -1 } else { 1 }
        }
        if near.y == end.y {
            near.y += if end.y > area.top { -1 } else { 1 }
        }
        let body = bounds(near, end);
        Self {
            color: RED,
            tip,
            body,
        }
    }
    fn moved(self, area: RECT, dx: i32, dy: i32) -> Self {
        let x = dx.clamp(
            area.left - self.body.left.min(self.tip.x),
            area.right - self.body.right.max(self.tip.x + 1),
        );
        let y = dy.clamp(
            area.top - self.body.top.min(self.tip.y),
            area.bottom - self.body.bottom.max(self.tip.y + 1),
        );
        Self {
            body: offset(self.body, x, y),
            tip: shift(self.tip, x, y),
            ..self
        }
    }
    fn inner(self, k: i32) -> RECT {
        let r = self.body;
        let pad = (12 * k / 100).min(width(r) / 4).min(height(r) / 4);
        rect(
            r.left + pad,
            r.top + pad,
            width(r) - 2 * pad,
            height(r) - 2 * pad,
        )
    }
    fn edges(self, p: POINT, k: i32) -> u8 {
        let r = self.body;
        let t = 8 * k / 100;
        if !inside(
            rect(
                r.left - t,
                r.top - t,
                width(r) + 2 * t + 1,
                height(r) + 2 * t + 1,
            ),
            p,
        ) {
            return 0;
        }
        u8::from((p.x - r.left).abs() <= t)
            | (u8::from((p.x - r.right).abs() <= t) << 1)
            | (u8::from((p.y - r.top).abs() <= t) << 2)
            | (u8::from((p.y - r.bottom).abs() <= t) << 3)
    }
    fn resize(self, area: RECT, edge: u8, dx: i32, dy: i32, k: i32) -> Self {
        let mut b = resize_rect(self.body, area, edge, dx, dy, 84 * k / 100, 54 * k / 100);
        let p = self.tip;
        if inside(b, p) && !inside(self.body, p) {
            let gap = 10 * k / 100;
            let r = self.body;
            // Preserve the direction of the original tail, leaving the other axis free.
            let q = limit(r, p);
            if (p.y - q.y).abs() >= (p.x - q.x).abs() && (p.y < r.top || p.y >= r.bottom) {
                if p.y < r.top {
                    b.top = r.top.min(p.y + gap)
                } else {
                    b.bottom = r.bottom.max(p.y - gap)
                }
            } else if p.x < r.left {
                b.left = r.left.min(p.x + gap)
            } else {
                b.right = r.right.max(p.x - gap)
            }
        }
        Self { body: b, ..self }
    }
    fn tail(self, k: i32) -> [POINT; 3] {
        let p = self.tip;
        let r = self.body;

        let a = (10 * k / 100).min(width(r) / 4).min(height(r) / 4);
        let nearest = limit(r, p);
        if (p.x - nearest.x).abs() > (p.y - nearest.y).abs() {
            let mid = p.y.clamp(r.top + 2 * a, r.bottom - 2 * a);
            let x = if p.x < r.left {
                r.left + a
            } else {
                r.right - a
            };
            [p, pt(x, mid - a), pt(x, mid + a)]
        } else {
            let mid = p.x.clamp(r.left + 2 * a, r.right - 2 * a);
            let y = if p.y < r.top { r.top + a } else { r.bottom - a };
            [p, pt(mid - a, y), pt(mid + a, y)]
        }
    }
    fn hits_tip(self, p: POINT, k: i32) -> bool {
        if near(p, self.tip, k) {
            return true;
        }
        if inside(self.body, p) || self.edges(p, k) != 0 {
            return false;
        }
        let [tip, a, b] = self.tail(k);
        on_line(tip, pt((a.x + b.x) / 2, (a.y + b.y) / 2), p, k * 3 / 2)
    }
    unsafe fn draw(self, dc: HDC, s: &str, k: i32, active: bool) {
        let tri = self.tail(k);
        let p = self.tip;
        let r = self.body;
        let t = self.inner(k);
        let a = (10 * k / 100).min(width(r) / 4).min(height(r) / 4);
        smooth(dc, self.color, |g, brush| {
            let points = tri.map(|v| gp::PointF {
                X: v.x as f32,
                Y: v.y as f32,
            });
            gp::GdipFillPolygon(g, brush, points.as_ptr(), 3, gp::FillModeWinding);
            let mut path = null_mut();
            if gp::GdipCreatePath(gp::FillModeWinding, &mut path) == 0 {
                let d = (2 * a).max(1);
                for (x, y, angle) in [
                    (r.left, r.top, 180.),
                    (r.right - d, r.top, 270.),
                    (r.right - d, r.bottom - d, 0.),
                    (r.left, r.bottom - d, 90.),
                ] {
                    gp::GdipAddPathArc(path, x as f32, y as f32, d as f32, d as f32, angle, 90.);
                }
                gp::GdipClosePathFigure(path);
                gp::GdipFillPath(g, brush, path);
                gp::GdipDeletePath(path);
            }
        });
        if active {
            handles(dc, r, k);
            handle(dc, p, k);
        } else if !s.is_empty() {
            let f = font(20 * k / 100);
            let old = SelectObject(dc, f);
            SetBkMode(dc, TRANSPARENT as _);
            SetTextColor(dc, 0xffffff);
            let mut txt = wide(s);
            let mut t = t;
            DrawTextW(
                dc,
                txt.as_mut_ptr(),
                -1,
                &mut t,
                DT_NOPREFIX | DT_WORDBREAK | DT_EDITCONTROL,
            );
            SelectObject(dc, old);
            DeleteObject(f);
        }
    }
}
#[derive(Clone)]
enum Mark {
    Arrow(POINT, POINT, u32),
    Bubble(Callout, String),
}
struct Draft {
    index: Option<usize>,
    callout: Callout,
    resizing: Option<(Callout, u8, POINT)>,
}
#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Select,
    Arrow,
    Note,
}
#[derive(Clone, Copy)]
enum Hit {
    Crop(u8),
    Object(usize, Part),
}
#[derive(Clone, Copy)]
enum Part {
    Body,
    Start,
    End,
    Tip,
    Resize(u8),
}
type Scene = (RECT, Vec<Mark>);
struct Transform {
    before: Scene,
    start: POINT,
    hit: Hit,
}
fn shift(p: POINT, x: i32, y: i32) -> POINT {
    pt(p.x + x, p.y + y)
}
fn offset(r: RECT, x: i32, y: i32) -> RECT {
    rect(r.left + x, r.top + y, width(r), height(r))
}
fn resize_rect(mut b: RECT, area: RECT, edge: u8, dx: i32, dy: i32, w: i32, h: i32) -> RECT {
    let w = width(b).min(w);
    let h = height(b).min(h);
    if edge & 1 != 0 {
        b.left = (b.left + dx).clamp(area.left, b.right - w)
    } else if edge & 2 != 0 {
        b.right = (b.right + dx).clamp(b.left + w, area.right)
    }
    if edge & 4 != 0 {
        b.top = (b.top + dy).clamp(area.top, b.bottom - h)
    } else if edge & 8 != 0 {
        b.bottom = (b.bottom + dy).clamp(b.top + h, area.bottom)
    }
    b
}
fn near(a: POINT, b: POINT, k: i32) -> bool {
    (a.x - b.x).abs().max((a.y - b.y).abs()) <= 9 * k / 100
}
fn on_line(a: POINT, b: POINT, p: POINT, k: i32) -> bool {
    let x = (b.x - a.x) as f64;
    let y = (b.y - a.y) as f64;
    let t =
        (((p.x - a.x) as f64 * x + (p.y - a.y) as f64 * y) / (x * x + y * y).max(1.)).clamp(0., 1.);
    near(
        p,
        shift(a, (t * x).round() as i32, (t * y).round() as i32),
        k,
    )
}
unsafe fn handle(dc: HDC, p: POINT, k: i32) {
    let d = (5 * k / 100).max(4);
    rounded(
        dc,
        rect(p.x - d - 1, p.y - d - 1, 2 * d + 3, 2 * d + 3),
        DARK,
        5,
    );
    rounded(dc, rect(p.x - d, p.y - d, 2 * d + 1, 2 * d + 1), MINT, 4);
}
unsafe fn handles(dc: HDC, r: RECT, k: i32) {
    for x in [r.left, r.right] {
        for y in [r.top, r.bottom] {
            handle(dc, pt(x, y), k)
        }
    }
}
impl Mark {
    fn hit(&self, p: POINT, k: i32) -> Option<Part> {
        match self {
            Self::Arrow(a, _, _) if near(p, *a, k) => Some(Part::Start),
            Self::Arrow(_, b, _) if near(p, *b, k) => Some(Part::End),
            Self::Arrow(a, b, _) if on_line(*a, *b, p, k) => Some(Part::Body),
            Self::Bubble(b, _) if b.hits_tip(p, k) => Some(Part::Tip),
            Self::Bubble(b, _) if b.edges(p, k) != 0 => Some(Part::Resize(b.edges(p, k))),
            Self::Bubble(b, _) if inside(b.body, p) => Some(Part::Body),
            _ => None,
        }
    }
    fn translate(&mut self, x: i32, y: i32) {
        match self {
            Self::Arrow(a, b, _) => {
                *a = shift(*a, x, y);
                *b = shift(*b, x, y)
            }
            Self::Bubble(b, _) => {
                b.body = offset(b.body, x, y);
                b.tip = shift(b.tip, x, y)
            }
        }
    }
    fn extent(&self) -> RECT {
        match self {
            Self::Arrow(a, b, _) => {
                let mut r = bounds(*a, *b);
                r.right += 1;
                r.bottom += 1;
                r
            }
            Self::Bubble(b, _) => {
                let mut r = b.body;
                r.left = r.left.min(b.tip.x);
                r.top = r.top.min(b.tip.y);
                r.right = r.right.max(b.tip.x + 1);
                r.bottom = r.bottom.max(b.tip.y + 1);
                r
            }
        }
    }
}
struct Shot {
    _graphics: GraphicsRuntime,
    raw: Surface,
    dim: Surface,
    frame: Surface,
    area: Option<RECT>,
    drag: Option<(POINT, POINT)>,
    marks: Vec<Mark>,
    undo: Vec<Scene>,
    redo: Vec<Scene>,
    tool: Tool,
    selected: Option<usize>,
    motion: Option<Transform>,
    arrow_color: u32,
    bubble_color: u32,
    draft: Option<Draft>,
    k: i32,
}
impl Shot {
    unsafe fn capture(x: i32, y: i32, w: i32, h: i32) -> Result<Self, String> {
        let raw = Surface::new(w, h)?;
        let mut dim = Surface::new(w, h)?;
        let frame = Surface::new(w, h)?;
        let screen = GetDC(null_mut());
        let ok = BitBlt(raw.dc, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT);
        ReleaseDC(null_mut(), screen);
        if ok == 0 || !dim.copy_from(raw.dc, 0, 0) {
            return Err("桌面捕获失败".into());
        }
        for p in dim.pixels().chunks_exact_mut(4) {
            p[0] = p[0] / 3 + 20;
            p[1] = p[1] / 3 + 12;
            p[2] = p[2] / 3 + 6
        }
        Ok(Self {
            _graphics: GraphicsRuntime::start()?,
            raw,
            dim,
            frame,
            area: None,
            drag: None,
            marks: vec![],
            redo: vec![],
            tool: Tool::Select,
            selected: None,
            motion: None,
            arrow_color: RED,
            bubble_color: RED,
            draft: None,
            undo: vec![],
            k: GetDpiForSystem() as i32 * 100 / 96,
        })
    }
    fn callout(&self, area: RECT, a: POINT, b: POINT) -> Callout {
        Callout {
            color: self.bubble_color,
            ..Callout::place(area, a, b, self.k)
        }
    }
    fn current_bubble_color(&self) -> u32 {
        self.draft
            .as_ref()
            .map_or(self.bubble_color, |d| d.callout.color)
    }
    fn highlighted_tool(&self) -> Tool {
        if self.tool != Tool::Select {
            return self.tool;
        }
        if self.draft.is_some() {
            return Tool::Note;
        }
        match self.selected.and_then(|i| self.marks.get(i)) {
            Some(Mark::Arrow(..)) => Tool::Arrow,
            Some(Mark::Bubble(..)) => Tool::Note,
            None => Tool::Select,
        }
    }
    fn toolbar(&self, r: RECT) -> RECT {
        let h = 52 * self.k / 100;
        let w = h * 3;
        let x = ((r.left + r.right - w) / 2).clamp(0, (self.raw.w - w).max(0));
        let y = if r.top >= h + 10 {
            r.top - h - 10
        } else if r.bottom + h + 10 <= self.raw.h {
            r.bottom + 10
        } else {
            r.top + 6
        };
        rect(x, y, w, h)
    }
    unsafe fn redraw(&self, h: HWND) {
        if let Some(r) = self.area {
            let margin = 10 * self.k / 100;
            let dirty = rect(
                r.left - margin,
                r.top - margin,
                width(r) + 2 * margin,
                height(r) + 2 * margin,
            );
            InvalidateRect(h, &dirty, 0);
        } else {
            InvalidateRect(h, null(), 0);
        }
    }
    fn scene(&self) -> Scene {
        (self.area.unwrap(), self.marks.clone())
    }
    fn restore(&mut self, (area, marks): Scene) {
        self.area = Some(area);
        self.marks = marks;
        self.selected = None;
    }
    unsafe fn invalidate_crop(&self, h: HWND) {
        if let Some(r) = self.area {
            let m = 100 * self.k / 100;
            let dirty = rect(r.left - m, r.top - m, width(r) + 3 * m, height(r) + 2 * m);
            InvalidateRect(h, &dirty, 0);
        }
    }
    fn hit(&self, p: POINT) -> Option<Hit> {
        let area = self.area?;
        if let Some(i) = self.selected {
            if let Some(part) = self.marks.get(i)?.hit(p, self.k) {
                return Some(Hit::Object(i, part));
            }
        }
        let x = if (p.x - area.left).abs() <= (p.x - area.right).abs() {
            1
        } else {
            2
        };
        let y = if (p.y - area.top).abs() <= (p.y - area.bottom).abs() {
            4
        } else {
            8
        };
        let corner = pt(
            if x == 1 { area.left } else { area.right },
            if y == 4 { area.top } else { area.bottom },
        );
        if near(p, corner, self.k) {
            return Some(Hit::Crop(x | y));
        }
        if !inside(area, p) {
            return None;
        }
        self.marks
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, m)| m.hit(p, self.k).map(|part| Hit::Object(i, part)))
    }
    fn transform(&mut self, p: POINT) {
        let Some(m) = &self.motion else { return };
        let (r, marks) = &m.before;
        let r = *r;
        let dx = p.x - m.start.x;
        let dy = p.y - m.start.y;
        match m.hit {
            Hit::Crop(edge) => {
                let mut b = resize_rect(r, rect(0, 0, self.raw.w, self.raw.h), edge, dx, dy, 2, 2);
                for mark in marks {
                    let a = mark.extent();
                    b.left = b.left.min(a.left);
                    b.right = b.right.max(a.right);
                    b.top = b.top.min(a.top);
                    b.bottom = b.bottom.max(a.bottom)
                }
                self.area = Some(b)
            }
            Hit::Object(i, part) => {
                let mut mark = marks[i].clone();
                match (&mut mark, part) {
                    (Mark::Arrow(a, _, _), Part::Start) => *a = limit(r, shift(*a, dx, dy)),
                    (Mark::Arrow(_, b, _), Part::End) => *b = limit(r, shift(*b, dx, dy)),
                    (Mark::Arrow(..), Part::Body) => {
                        let a = mark.extent();
                        mark.translate(
                            dx.clamp(r.left - a.left, r.right - a.right),
                            dy.clamp(r.top - a.top, r.bottom - a.bottom),
                        )
                    }
                    (Mark::Bubble(b, _), Part::Resize(edge)) => {
                        *b = b.resize(r, edge, dx, dy, self.k)
                    }
                    (Mark::Bubble(b, _), Part::Tip) => {
                        let q = limit(r, shift(b.tip, dx, dy));
                        if !inside(b.body, q) {
                            b.tip = q
                        }
                    }
                    (Mark::Bubble(b, _), Part::Body) => *b = b.moved(r, dx, dy),
                    _ => {}
                }
                self.marks[i] = mark;
            }
        }
    }
    fn cursor(&self, p: POINT) -> *const u16 {
        if self.area.is_none() {
            return IDC_CROSS;
        }
        if inside(self.toolbar(self.area.unwrap()), p) {
            return IDC_HAND;
        }
        let hit = self.motion.as_ref().map(|m| m.hit).or_else(|| self.hit(p));
        if self.tool != Tool::Select && !matches!(hit, Some(Hit::Crop(_))) {
            return IDC_CROSS;
        }
        match hit {
            Some(Hit::Object(_, Part::Body)) => IDC_SIZEALL,
            Some(Hit::Object(_, Part::Resize(e)) | Hit::Crop(e)) => match e {
                1 | 2 => IDC_SIZEWE,
                4 | 8 => IDC_SIZENS,
                5 | 10 => IDC_SIZENWSE,
                _ => IDC_SIZENESW,
            },
            Some(_) => IDC_HAND,
            None => IDC_ARROW,
        }
    }
    fn push(&mut self, m: Mark) {
        self.undo.push(self.scene());
        self.selected = Some(self.marks.len());
        self.marks.push(m);
        self.redo.clear()
    }
    unsafe fn render(&self, r: RECT) {
        let dc = self.frame.dc;
        let saved = SaveDC(dc);
        IntersectClipRect(dc, r.left, r.top, r.right, r.bottom);
        BitBlt(
            dc,
            r.left,
            r.top,
            width(r),
            height(r),
            self.raw.dc,
            r.left,
            r.top,
            SRCCOPY,
        );
        for (i, m) in self.marks.iter().enumerate() {
            if self.draft.as_ref().and_then(|d| d.index) == Some(i) {
                continue;
            }
            match m {
                Mark::Arrow(a, b, color) => arrow(dc, *a, *b, *color, 5 * self.k / 100),
                Mark::Bubble(b, s) => b.draw(dc, s, self.k, false),
            }
        }
        RestoreDC(dc, saved);
    }
    unsafe fn output(&self, r: RECT) -> Result<Surface, String> {
        self.render(r);
        let out = Surface::new(width(r), height(r))?;
        if !out.copy_from(self.frame.dc, r.left, r.top) {
            return Err("导出失败".into());
        }
        Ok(out)
    }
    unsafe fn paint(&self, dest: HDC) {
        let dc = self.frame.dc;
        let mut dirty = RECT::default();
        GetClipBox(dest, &mut dirty);
        BitBlt(
            dc,
            dirty.left,
            dirty.top,
            width(dirty),
            height(dirty),
            self.dim.dc,
            dirty.left,
            dirty.top,
            SRCCOPY,
        );
        if let Some(r) = self.area.or_else(|| self.drag.map(|(a, b)| bounds(a, b))) {
            self.render(r);
            if self.area.is_some() {
                if let Some((a, b)) = self.drag {
                    let saved = SaveDC(dc);
                    IntersectClipRect(dc, r.left, r.top, r.right, r.bottom);
                    if self.tool == Tool::Note && (a.x != b.x || a.y != b.y) {
                        self.callout(r, a, b).draw(dc, "", self.k, true)
                    } else {
                        arrow(dc, a, b, self.arrow_color, 5 * self.k / 100);
                    }
                    RestoreDC(dc, saved);
                }
            }
            if let Some(d) = &self.draft {
                d.callout.draw(dc, "", self.k, true)
            }
            dashed_border(dc, r);
            let k = self.k;
            if self.area.is_none() || (r.top > 90 * k / 100 && width(r) > 380 * k / 100) {
                let mut boxr = rect(
                    r.left,
                    (r.top - 36 * k / 100).max(0),
                    132 * k / 100,
                    28 * k / 100,
                );
                rounded(dc, boxr, DARK, 12);
                let f = font(15 * k / 100);
                let old = SelectObject(dc, f);
                SetBkMode(dc, TRANSPARENT as _);
                SetTextColor(dc, MINT);
                let mut label = wide(&format!("{} × {}", width(r), height(r)));
                DrawTextW(
                    dc,
                    label.as_mut_ptr(),
                    -1,
                    &mut boxr,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                SelectObject(dc, old);
                DeleteObject(f);
            }
            if self.area.is_some() {
                handles(dc, r, k);
                if self.draft.is_none() {
                    if let Some(mark) = self.selected.and_then(|i| self.marks.get(i)) {
                        match mark {
                            Mark::Arrow(a, b, _) => {
                                handle(dc, *a, k);
                                handle(dc, *b, k)
                            }
                            Mark::Bubble(b, _) => {
                                handles(dc, b.body, k);
                                handle(dc, b.tip, k)
                            }
                        }
                    }
                }
                let bar = self.toolbar(r);
                let s = height(bar);
                rounded(dc, bar, DARK, s / 2);
                let x = bar.left + s / 2;
                let y = bar.top + s / 2;
                let a = s / 6;
                let highlighted = self.highlighted_tool();
                if highlighted != Tool::Select {
                    rounded(
                        dc,
                        rect(
                            bar.left + if highlighted == Tool::Note { s } else { 0 } + s / 8,
                            bar.top + s / 8,
                            s * 3 / 4,
                            s * 3 / 4,
                        ),
                        0x494925,
                        s / 3,
                    );
                }
                let (ac, bc) = if highlighted == Tool::Select {
                    (0xffffff, 0xffffff)
                } else if highlighted == Tool::Note {
                    (0xffffff, MINT)
                } else {
                    (MINT, 0xffffff)
                };
                let n = (2 * k / 100).max(2);
                line(
                    dc,
                    &[pt(x - a, y + a), pt(x + a, y - a), pt(x - a / 2, y - a)],
                    ac,
                    n,
                );
                line(dc, &[pt(x + a, y - a), pt(x + a, y + a / 2)], ac, n);
                let x = x + s;
                line(
                    dc,
                    &[
                        pt(x - a, y + a),
                        pt(x - a, y - a),
                        pt(x + a, y - a),
                        pt(x + a, y + a / 2),
                        pt(x - a / 3, y + a / 2),
                        pt(x - a, y + a),
                    ],
                    bc,
                    n,
                );
                let x = x + s;
                line(
                    dc,
                    &[
                        pt(x - a, y - a),
                        pt(x + a / 2, y - a),
                        pt(x + a, y - a / 2),
                        pt(x + a, y + a),
                        pt(x - a, y + a),
                        pt(x - a, y - a),
                    ],
                    0xffffff,
                    n,
                );
                line(
                    dc,
                    &[
                        pt(x - a / 2, y + a),
                        pt(x - a / 2, y + 1),
                        pt(x + a / 2, y + 1),
                        pt(x + a / 2, y + a),
                    ],
                    0xffffff,
                    n,
                );
                line(
                    dc,
                    &[
                        pt(x - a / 2, y - a),
                        pt(x - a / 2, y - a / 2),
                        pt(x + a / 4, y - a / 2),
                        pt(x + a / 4, y - a),
                    ],
                    0xffffff,
                    n,
                );
            }
        }
        BitBlt(
            dest,
            dirty.left,
            dirty.top,
            width(dirty),
            height(dirty),
            dc,
            dirty.left,
            dirty.top,
            SRCCOPY,
        );
    }
}
unsafe fn save(h: HWND, image: &mut Surface) -> Result<bool, String> {
    let mut path = [0u16; 32768];
    let filename = wide("截图.png");
    path[..filename.len()].copy_from_slice(&filename);
    let mut info = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as _,
        hwndOwner: h,
        lpstrFilter: w!("PNG 图片\0*.png\0"),
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as _,
        lpstrDefExt: w!("png"),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..zeroed()
    };
    if GetSaveFileNameW(&mut info) == 0 {
        return if CommDlgExtendedError() == 0 {
            Ok(false)
        } else {
            Err("无法打开保存窗口".into())
        };
    }
    let path = std::ffi::OsString::from_wide(&path[..path.iter().position(|&c| c == 0).unwrap()]);
    image.png(path)?;
    Ok(true)
}
#[derive(Default)]
struct App {
    shot: Option<Shot>,
    edit: HWND,
}
impl App {
    unsafe fn finish(&mut self, h: HWND) {
        ReleaseCapture();
        ShowWindow(self.edit, SW_HIDE);
        ShowWindow(h, SW_HIDE);
        self.shot = None;
    }
    unsafe fn layout(edit: HWND, b: Callout, k: i32) {
        let t = b.inner(k);
        SetWindowPos(
            edit,
            HWND_TOP,
            t.left,
            t.top,
            width(t),
            height(t),
            SWP_SHOWWINDOW,
        );
        SendMessageW(edit, 0x00d3, 3, 0); // EM_SETMARGINS, no additional inset
    }
    unsafe fn begin(edit: HWND, s: &mut Shot, b: Callout, index: Option<usize>, p: POINT) {
        let text = match index.map(|i| &s.marks[i]) {
            Some(Mark::Bubble(_, t)) => t.as_str(),
            _ => "",
        };
        EDIT_COLOR.set(b.color);
        SetWindowTextW(edit, wide(text).as_ptr());
        s.draft = Some(Draft {
            callout: b,
            index,
            resizing: None,
        });
        Self::layout(edit, b, s.k);
        SetFocus(edit);
        if index.is_some() {
            let t = b.inner(s.k);
            let pos = limit(t, p);
            let coords = (((pos.y - t.top) as isize) << 16) | (pos.x - t.left) as isize;
            let caret = SendMessageW(edit, 0x00d7, 0, coords) & 0xffff;
            SendMessageW(edit, 0xb1, caret as usize, caret);
        }
    }
    unsafe fn commit(&mut self, h: HWND, accept: bool) {
        let Some(s) = &mut self.shot else { return };
        let Some(d) = s.draft.take() else { return };
        if d.resizing.is_some() {
            ReleaseCapture();
        }
        if accept {
            let mut buf = vec![0u16; GetWindowTextLengthW(self.edit) as usize + 1];
            let len = GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as _) as usize;
            let txt = String::from_utf16_lossy(&buf[..len]);
            if let Some(i) = d.index {
                let r = d.callout.body;
                let same = matches!(&s.marks[i],Mark::Bubble(b,t) if b.tip.x==d.callout.tip.x && b.tip.y==d.callout.tip.y && *t==txt && b.color==d.callout.color && EqualRect(&r,&b.body)!=0);
                if !same {
                    s.undo.push(s.scene());
                    s.redo.clear();
                    s.marks[i] = Mark::Bubble(d.callout, txt);
                }
            } else {
                s.push(Mark::Bubble(d.callout, txt));
                if s.tool == Tool::Note {
                    s.selected = None;
                }
            }
        }
        ShowWindow(self.edit, SW_HIDE);
        SetFocus(h);
        InvalidateRect(h, null(), 0);
    }
    unsafe fn export(&mut self, h: HWND, copy: bool) {
        self.commit(h, true);
        let Some(s) = &self.shot else { return };
        let Some(r) = s.area else { return };
        let result = s.output(r).and_then(|mut image| {
            if copy {
                image.clipboard(h).map(|_| true)
            } else {
                save(h, &mut image)
            }
        });
        match result {
            Ok(true) => self.finish(h),
            Ok(false) => {}
            Err(e) => alert(h, &e),
        }
        InvalidateRect(h, null(), 0);
    }
    unsafe fn event(&mut self, h: HWND, msg: u32, key: usize, l: isize) -> Option<isize> {
        let p = pt(l as i16 as i32, (l >> 16) as i16 as i32);
        match msg {
            SNAP | WM_HOTKEY => {
                if self.shot.is_some() {
                    return Some(0);
                }
                let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
                let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
                let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
                let ht = GetSystemMetrics(SM_CYVIRTUALSCREEN);
                match Shot::capture(x, y, w, ht) {
                    Ok(s) => {
                        self.shot = Some(s);
                        SetWindowPos(h, HWND_TOPMOST, x, y, w, ht, SWP_SHOWWINDOW);
                        SetForegroundWindow(h);
                        SetFocus(h);
                        InvalidateRect(h, null(), 0);
                    }
                    Err(e) => alert(h, &e),
                }
            }
            WM_PAINT => {
                let mut ps = zeroed();
                let dc = BeginPaint(h, &mut ps);
                if let Some(s) = &self.shot {
                    s.paint(dc)
                }
                EndPaint(h, &ps);
            }
            WM_SETCURSOR if key == h as usize => {
                let s = self.shot.as_ref()?;
                let mut pos = POINT::default();
                GetCursorPos(&mut pos);
                ScreenToClient(h, &mut pos);
                let cursor = if let Some(d) = &s.draft {
                    if d.callout.hits_tip(pos, s.k) {
                        IDC_HAND
                    } else {
                        match d.callout.edges(pos, s.k) {
                            1 | 2 => IDC_SIZEWE,
                            4 | 8 => IDC_SIZENS,
                            5 | 10 => IDC_SIZENWSE,
                            6 | 9 => IDC_SIZENESW,
                            _ => IDC_ARROW,
                        }
                    }
                } else {
                    s.cursor(pos)
                };
                SetCursor(LoadCursorW(null_mut(), cursor));
                return Some(1);
            }
            WM_LBUTTONDBLCLK => {
                let s = self.shot.as_mut()?;
                if s.draft.is_none() && !inside(s.toolbar(s.area?), p) {
                    let hit = s.marks.iter().enumerate().rev().find_map(|(i, m)| match m {
                        Mark::Bubble(b, _) if inside(b.body, p) => Some((i, *b)),
                        _ => None,
                    });
                    if let Some((i, b)) = hit {
                        s.selected = None;
                        Self::begin(self.edit, s, b, Some(i), p);
                        InvalidateRect(h, null(), 0);
                        return Some(0);
                    }
                }
                return self.event(h, WM_LBUTTONDOWN, key, l);
            }
            WM_LBUTTONDOWN => {
                let s = self.shot.as_mut()?;
                if let Some(d) = &mut s.draft {
                    let e = if d.callout.hits_tip(p, s.k) {
                        16
                    } else {
                        let edge = d.callout.edges(p, s.k);
                        if edge == 0 && inside(d.callout.body, p) {
                            32
                        } else {
                            edge
                        }
                    };
                    if e != 0 {
                        d.resizing = Some((d.callout, e, p));
                        SetCapture(h);
                        return Some(0);
                    }
                    self.commit(h, true);
                }
                let s = self.shot.as_mut()?;
                if let Some(r) = s.area {
                    let bar = s.toolbar(r);
                    if inside(bar, p) {
                        if p.x >= bar.left + 2 * height(bar) {
                            self.export(h, false);
                            return Some(0);
                        }
                        s.tool = if p.x < bar.left + height(bar) {
                            Tool::Arrow
                        } else {
                            Tool::Note
                        };
                        s.selected = None;
                    } else if s.tool == Tool::Select || matches!(s.hit(p), Some(Hit::Crop(_))) {
                        if let Some(hit) = s.hit(p) {
                            s.selected = match hit {
                                Hit::Object(i, _) => Some(i),
                                _ => None,
                            };
                            s.motion = Some(Transform {
                                start: p,
                                before: s.scene(),
                                hit,
                            });
                            SetCapture(h);
                        } else {
                            s.selected = None;
                        }
                    } else if inside(r, p) {
                        s.drag = Some((p, p));
                        SetCapture(h);
                    }
                } else {
                    s.drag = Some((p, p));
                    SetCapture(h);
                }
                InvalidateRect(h, null(), 0);
            }
            WM_MOUSEMOVE | WM_LBUTTONUP => {
                let s = self.shot.as_mut()?;
                if let Some(d) = &mut s.draft {
                    if let Some((initial, edges, start)) = d.resizing {
                        if edges == 32 {
                            d.callout = initial.moved(s.area?, p.x - start.x, p.y - start.y);
                            SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL));
                        } else if edges == 16 {
                            let q =
                                limit(s.area?, shift(initial.tip, p.x - start.x, p.y - start.y));
                            if !inside(initial.body, q) {
                                d.callout.tip = q;
                            }
                        } else {
                            d.callout =
                                initial.resize(s.area?, edges, p.x - start.x, p.y - start.y, s.k);
                        }
                        Self::layout(self.edit, d.callout, s.k);
                        if msg == WM_LBUTTONUP {
                            d.resizing = None;
                            ReleaseCapture();
                            SetFocus(self.edit);
                        }
                        s.redraw(h);
                        return Some(0);
                    }
                }
                if let Some(m) = &s.motion {
                    let crop = matches!(m.hit, Hit::Crop(_));
                    let moved = (p.x - m.start.x).abs().max((p.y - m.start.y).abs()) > 2;
                    let start = m.start;
                    if crop {
                        s.invalidate_crop(h)
                    }
                    s.transform(if moved { p } else { start });
                    if msg == WM_LBUTTONUP {
                        let m = s.motion.take().unwrap();
                        ReleaseCapture();
                        if moved {
                            s.undo.push(m.before);
                            s.redo.clear()
                        }
                    }
                    if crop {
                        s.invalidate_crop(h);
                    } else {
                        s.redraw(h)
                    }
                    return Some(0);
                }
                let (a, _) = s.drag?;
                let b = if let Some(r) = s.area {
                    limit(r, p)
                } else {
                    pt(p.x.clamp(0, s.raw.w), p.y.clamp(0, s.raw.h))
                };
                if msg == WM_LBUTTONUP {
                    s.drag = None;
                    ReleaseCapture();
                    let r = bounds(a, b);
                    if s.area.is_none() {
                        if width(r) > 1 && height(r) > 1 {
                            s.area = Some(r);
                            s.tool = Tool::Arrow;
                            SetCursor(LoadCursorW(null_mut(), s.cursor(p)));
                            InvalidateRect(h, null(), 0);
                        }
                    } else if width(r) + height(r) > 3 {
                        if s.tool == Tool::Note {
                            let mut callout = s.callout(s.area?, a, b);
                            let area = s.area?;
                            let body = callout.body;
                            // Only the final text field needs room for one line.
                            let w = width(body).max(84 * s.k / 100).min(width(area));
                            let ht = height(body).max(54 * s.k / 100).min(height(area));
                            let x = if b.x < a.x { body.right - w } else { body.left };
                            let y = if b.y < a.y {
                                body.bottom - ht
                            } else {
                                body.top
                            };
                            callout.body = rect(
                                x.clamp(area.left, area.right - w),
                                y.clamp(area.top, area.bottom - ht),
                                w,
                                ht,
                            );
                            Self::begin(self.edit, s, callout, None, b)
                        } else {
                            s.push(Mark::Arrow(a, b, s.arrow_color));
                            s.selected = None;
                        }
                        InvalidateRect(h, null(), 0);
                    }
                } else {
                    s.drag = Some((a, b))
                }
                s.redraw(h);
            }
            WM_KEYDOWN => {
                if self
                    .shot
                    .as_ref()
                    .is_some_and(|s| s.motion.is_some() || s.drag.is_some())
                    && key != VK_ESCAPE as usize
                {
                    return Some(0);
                }
                if key == VK_ESCAPE as usize {
                    if l & (1 << 30) != 0 {
                        return Some(0);
                    }
                    if self
                        .shot
                        .as_ref()
                        .and_then(|s| s.draft.as_ref())
                        .is_some_and(|d| d.index.is_some())
                    {
                        self.commit(h, false);
                        return Some(0);
                    }
                    if self
                        .shot
                        .as_ref()
                        .is_some_and(|s| s.tool == Tool::Note && s.draft.is_some())
                    {
                        self.commit(h, GetWindowTextLengthW(self.edit) > 0);
                    }
                    if let Some(s) = self.shot.as_mut().filter(|s| s.tool != Tool::Select) {
                        s.tool = Tool::Select;
                        s.selected = None;
                        if s.drag.take().is_some() {
                            ReleaseCapture();
                        }
                        SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
                        InvalidateRect(h, null(), 0);
                        return Some(0);
                    }
                    if IsWindowVisible(self.edit) != 0 {
                        self.commit(h, false)
                    } else {
                        self.finish(h)
                    }
                    return Some(0);
                }
                if key == VK_RETURN as usize {
                    self.commit(h, true);
                    return Some(0);
                }
                if GetKeyState(VK_CONTROL as i32) >= 0 {
                    return None;
                }
                if matches!(key as u16, VK_S | VK_C) {
                    self.export(h, key == VK_C as usize);
                    return Some(0);
                }
                let s = self.shot.as_mut()?;
                s.area?;
                match key as u16 {
                    VK_Z => {
                        if let Some(m) = s.undo.pop() {
                            s.redo.push(s.scene());
                            s.restore(m)
                        }
                    }
                    VK_Y => {
                        if let Some(m) = s.redo.pop() {
                            s.undo.push(s.scene());
                            s.restore(m)
                        }
                    }
                    _ => return None,
                }
                InvalidateRect(h, null(), 0);
            }
            WM_DISPLAYCHANGE => {
                if self.shot.is_some() {
                    self.finish(h)
                }
            }
            WM_CLOSE => self.finish(h),
            _ => return None,
        }
        Some(0)
    }
}
thread_local! {static APP:RefCell<App>=RefCell::new(App::default());}
unsafe fn tray(h: HWND, op: u32) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as _,
        hWnd: h,
        uID: 1,
        uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
        uCallbackMessage: TRAY,
        hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
        ..zeroed()
    };
    let tip = wide("ScreenShot · 区域截图");
    data.szTip[..tip.len()].copy_from_slice(&tip);
    Shell_NotifyIconW(op, &data) != 0
}
// The edit control can request its background synchronously during layout.
thread_local! {static EDIT_COLOR:std::cell::Cell<u32>=const{std::cell::Cell::new(RED)};}
unsafe fn choose_tool_color(h: HWND, p: POINT) {
    let Some((bubble, color)) = APP.with(|app| {
        let app = app.try_borrow().ok()?;
        let s = app.shot.as_ref()?;
        let bar = s.toolbar(s.area?);
        if !inside(bar, p) || s.drag.is_some() {
            return None;
        }
        if p.x >= bar.left + 2 * height(bar) {
            return None;
        }
        let bubble = p.x >= bar.left + height(bar);
        Some((
            bubble,
            if bubble {
                s.current_bubble_color()
            } else {
                s.arrow_color
            },
        ))
    }) else {
        return;
    };
    // Release the app borrow before the dialog starts its nested message loop.
    let mut custom = [0xffffff; 16];
    custom[0] = RED;
    custom[1] = DARK;
    let mut cc = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as _,
        hwndOwner: h,
        rgbResult: color,
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..zeroed()
    };
    let accepted = ChooseColorW(&mut cc) != 0;
    APP.with(|app| {
        let mut app = app.borrow_mut();
        let edit = app.edit;
        let Some(s) = app.shot.as_mut() else { return };
        if accepted {
            if bubble {
                s.bubble_color = cc.rgbResult;
                if let Some(d) = &mut s.draft {
                    d.callout.color = cc.rgbResult;
                    EDIT_COLOR.set(cc.rgbResult);
                    InvalidateRect(edit, null(), 1);
                }
            } else {
                s.arrow_color = cc.rgbResult
            }
            InvalidateRect(h, null(), 0);
        }
        SetFocus(if s.draft.is_some() { edit } else { h });
    });
}
unsafe extern "system" fn proc(h: HWND, msg: u32, key: usize, l: isize) -> isize {
    match msg {
        WM_RBUTTONUP => {
            choose_tool_color(h, pt(l as i16 as i32, (l >> 16) as i16 as i32));
            return 0;
        }
        WM_CTLCOLOREDIT => {
            let dc = key as HDC;
            SetTextColor(dc, 0xffffff);
            SetBkColor(dc, EDIT_COLOR.get());
            SetDCBrushColor(dc, EDIT_COLOR.get());
            return GetStockObject(DC_BRUSH) as isize;
        }
        WM_ERASEBKGND => return 1,
        WM_DESTROY => {
            tray(h, NIM_DELETE);
            UnregisterHotKey(h, 1);
            PostQuitMessage(0);
            return 0;
        }
        TRAY => {
            if l as u32 == WM_LBUTTONUP {
                PostMessageW(h, SNAP, 0, 0);
            }
            if l as u32 == WM_RBUTTONUP {
                let menu = CreatePopupMenu();
                AppendMenuW(menu, MF_STRING, 1, w!("区域截图"));
                AppendMenuW(menu, MF_STRING, 2, w!("退出"));
                let mut p = zeroed();
                GetCursorPos(&mut p);
                SetForegroundWindow(h);
                let id = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    p.x,
                    p.y,
                    0,
                    h,
                    null(),
                );
                DestroyMenu(menu);
                if id == 1 {
                    PostMessageW(h, SNAP, 0, 0);
                } else if id == 2 {
                    DestroyWindow(h);
                }
            }
            return 0;
        }
        _ => {}
    }
    if let Some(v) = APP.with(|app| app.try_borrow_mut().ok()?.event(h, msg, key, l)) {
        return v;
    }
    DefWindowProcW(h, msg, key, l)
}
fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let prev = FindWindowW(CLASS, null());
        if !prev.is_null() {
            PostMessageW(prev, SNAP, 0, 0);
            return;
        }
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            hInstance: instance,
            lpfnWndProc: Some(proc),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(null_mut(), IDC_CROSS),
            ..zeroed()
        };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            CLASS,
            w!("ScreenShot"),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            alert(h, "初始化窗口失败");
            return;
        }
        let edit = CreateWindowExW(
            0,
            w!("EDIT"),
            null(),
            WS_CHILD | ES_MULTILINE as u32 | ES_WANTRETURN as u32,
            0,
            0,
            0,
            0,
            h,
            null_mut(),
            instance,
            null(),
        );
        if edit.is_null() {
            alert(h, "初始化文字输入框失败");
            return;
        }
        let f = font(20 * GetDpiForSystem() as i32 / 96);
        SendMessageW(edit, WM_SETFONT, f as usize, 1);
        let hotkey = RegisterHotKey(h, 1, MOD_CONTROL | MOD_NOREPEAT, VK_SNAPSHOT as u32) != 0;
        APP.with(|app| *app.borrow_mut() = App { edit, shot: None });
        let has_tray = tray(h, NIM_ADD);
        if !hotkey {
            alert(
                h,
                "Ctrl + PrintScreen 已被占用。请单击托盘图标截图，或释放快捷键后重新启动。",
            )
        }
        if !has_tray && !hotkey {
            return;
        }
        if !std::env::args().any(|a| a == "--tray") {
            PostMessageW(h, SNAP, 0, 0);
        }
        let mut m = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            // The native edit runs its own mouse capture loop. Start the gesture on the parent.
            if m.hwnd == edit && m.message == WM_LBUTTONDOWN {
                let index = SendMessageW(edit, 0x00d7, 0, m.lParam) & 0xffff; // EM_CHARFROMPOS
                SendMessageW(edit, 0xb1, index as usize, index);
                let mut start = pt(m.lParam as i16 as i32, (m.lParam >> 16) as i16 as i32);
                ClientToScreen(edit, &mut start);
                ScreenToClient(h, &mut start);
                let coords = ((start.y as u16 as isize) << 16) | start.x as u16 as isize;
                SendMessageW(h, WM_LBUTTONDOWN, 1, coords);
                continue;
            }
            if m.hwnd == edit
                && m.message == WM_KEYDOWN
                && (m.wParam as u16 == VK_ESCAPE
                    || (m.wParam as u16 == VK_RETURN && GetKeyState(VK_SHIFT as i32) >= 0)
                    || (matches!(m.wParam as u16, VK_S | VK_C)
                        && GetKeyState(VK_CONTROL as i32) < 0))
            {
                SendMessageW(h, WM_KEYDOWN, m.wParam, m.lParam);
                continue;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        DeleteObject(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_note_survives_tip_drag() {
        unsafe {
            let mut s = Shot::capture(0, 0, 640, 480).unwrap();
            s.k = 100;
            let r = rect(10, 100, 600, 360);
            s.area = Some(r);
            let b = s.callout(r, pt(180, 400), pt(500, 150));
            s.draft = Some(Draft {
                callout: b,
                index: None,
                resizing: None,
            });
            let mut app = App {
                shot: Some(s),
                edit: null_mut(),
            };
            let h = CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!h.is_null());
            for (msg, x, y) in [
                (WM_LBUTTONDOWN, 180, 400),
                (WM_LBUTTONUP, 180, 400),
                (WM_LBUTTONDOWN, 180, 400),
                (WM_MOUSEMOVE, 120, 410),
                (WM_LBUTTONUP, 110, 420),
            ] {
                app.event(h, msg, 0, x + (y << 16));
            }
            for (msg, x, y) in [
                (WM_LBUTTONDOWN, 350, 230),
                (WM_MOUSEMOVE, 360, 215),
                (WM_LBUTTONUP, 360, 215),
            ] {
                app.event(h, msg, 0, x + (y << 16));
            }
            let d = app.shot.as_ref().unwrap().draft.as_ref().unwrap();
            assert_eq!((d.callout.tip.x, d.callout.tip.y), (120, 405));
            assert_ne!(EqualRect(&d.callout.body, &offset(b.body, 10, -15)), 0);
            app.commit(h, true);
            assert!(matches!(
                app.shot.as_ref().unwrap().hit(pt(120, 405)),
                Some(Hit::Object(0, Part::Tip))
            ));
            DestroyWindow(h);
        }
    }
    #[test]
    fn note_grows_from_tip() {
        let area = rect(0, 0, 600, 500);
        for (x, y) in [(1, 1), (-1, 1), (1, -1), (-1, -1), (1, 0), (0, -1)] {
            let tip = pt(300, 250);
            let mut last = (0, 0);
            for n in 4..200 {
                let b = Callout::place(area, tip, shift(tip, n * x, n * y), 100);
                let end = shift(tip, n * x, n * y);
                assert!(end.x == b.body.left || end.x == b.body.right);
                assert!(end.y == b.body.top || end.y == b.body.bottom);
                assert!(!inside(b.body, tip));
                assert!(width(b.body) >= last.0 && height(b.body) >= last.1);
                last = (width(b.body), height(b.body));
            }
        }
    }
    #[test]
    fn bubble_resize() {
        let area = rect(0, 0, 640, 360);
        let b = Callout::place(area, pt(230, 300), pt(330, 110), 100);
        assert_eq!(b.edges(pt(b.body.right, b.body.bottom), 100), 10);
        let c = b.resize(area, 10, 60, 20, 100);
        assert_eq!(
            (width(c.body), height(c.body)),
            (width(b.body) + 60, height(b.body) + 20)
        );
        assert_eq!((c.tip.x, c.tip.y), (230, 300));
        assert!(!inside(c.resize(area, 8, 0, 500, 100).body, c.tip));
        assert_eq!(c.resize(area, 5, -900, -900, 100).body.left, 0);
    }
    #[test]
    fn resize_move_and_select() {
        unsafe {
            let mut s = Shot::capture(0, 0, 900, 660).unwrap();
            s.k = 100;
            s.area = Some(rect(100, 100, 600, 420));
            let drag = |s: &mut Shot, a: POINT, b: POINT| {
                s.motion = Some(Transform {
                    start: a,
                    before: s.scene(),
                    hit: s.hit(a).unwrap(),
                });
                s.transform(b);
                s.motion = None;
            };
            assert_eq!(s.cursor(pt(400, 300)), IDC_ARROW);
            drag(&mut s, pt(100, 100), pt(70, 80));
            for p in [
                pt(180, 200),
                pt(70, 300),
                pt(700, 300),
                pt(300, 80),
                pt(300, 520),
            ] {
                assert!(s.hit(p).is_none());
                assert_eq!(s.cursor(p), IDC_ARROW);
            }
            drag(&mut s, pt(700, 80), pt(780, 110));
            drag(&mut s, pt(70, 520), pt(90, 530));
            drag(&mut s, pt(780, 530), pt(780, 550));
            let r = s.area.unwrap();
            assert_eq!((r.left, r.top, r.right, r.bottom), (90, 110, 780, 550));
            s.push(Mark::Arrow(pt(140, 170), pt(320, 350), RED));
            drag(&mut s, pt(230, 260), pt(250, 270));
            assert!(matches!(s.marks[0],Mark::Arrow(a,b,_) if a.x==160&&b.y==360));
            drag(&mut s, pt(160, 180), pt(175, 210));
            drag(&mut s, pt(340, 360), pt(380, 400));
            assert!(
                matches!(s.marks[0],Mark::Arrow(a,b,_) if a.x==175&&a.y==210&&b.x==380&&b.y==400)
            );
            let tip = pt(440, 460);
            let note = s.callout(r, tip, pt(690, 260));
            assert_eq!((note.body.right, note.body.top), (690, 260));
            s.push(Mark::Bubble(note, "中文".into()));
            drag(&mut s, tip, pt(450, 500));
            drag(&mut s, pt(690, 260), pt(725, 245));
            drag(&mut s, pt(540, 330), pt(530, 320));
            assert!(
                matches!(s.marks[1],Mark::Bubble(b,_) if b.tip.x==440&&b.tip.y==490&&b.body.right==715&&b.body.top==235)
            );
            let out = s.output(r).unwrap();
            assert_ne!(GetPixel(out.dc, 715 - r.left, 235 - r.top), MINT);
        }
    }
    #[test]
    fn desktop_capture() {
        unsafe {
            let mut s = Shot::capture(0, 0, 320, 200).unwrap();
            let mut result = s.output(rect(30, 40, 100, 50)).unwrap();
            for y in 0..50 {
                let offset = ((y + 40) * 320 + 30) * 4;
                assert_eq!(
                    &result.pixels()[y * 400..(y + 1) * 400],
                    &s.raw.pixels()[offset..offset + 400]
                );
            }
        }
    }
    #[test]
    fn annotated_region() {
        unsafe {
            let mut s = Shot::capture(0, 0, 960, 540).unwrap();
            s.k = 100;
            let r = rect(100, 120, 760, 380);
            s.area = Some(r);

            rounded(s.raw.dc, rect(-10, -10, 980, 560), 0xf8f3ef, 0);
            rounded(s.dim.dc, rect(-10, -10, 980, 560), 0x6a5b52, 0);
            s.push(Mark::Arrow(pt(330, 230), pt(540, 355), s.arrow_color));
            s.push(Mark::Bubble(
                Callout::place(r, pt(450, 350), pt(820, 155), 100),
                "请检查这里的文字  Hello Rust".into(),
            ));
            let mut ui = Surface::new(960, 540).unwrap();
            s.paint(ui.dc);
            if std::env::var_os("SCREENSHOT_PROOF").is_some() {
                ui.png("target/proof.png".into()).unwrap()
            }
            let mut out = s.output(r).unwrap();
            assert_eq!((out.w, out.h), (760, 380));
            assert_eq!(&out.pixels()[..3], &[248, 243, 239]);
            assert!(out
                .pixels()
                .chunks_exact(4)
                .any(|p| p[..3] == [61, 71, 255]));
            assert_eq!(GetPixel(out.dc, 430, 43), RED);
            assert!(out
                .pixels()
                .chunks_exact(4)
                .any(|p| p[..3] == [255, 255, 255]));
            s.bubble_color = DARK;
            let other = s.callout(r, pt(300, 420), pt(130, 320));
            s.push(Mark::Bubble(other, "第二条".into()));
            let both = s.output(r).unwrap();
            assert_eq!(GetPixel(both.dc, 430, 43), RED);
            assert_eq!(
                GetPixel(
                    both.dc,
                    other.body.left - r.left + 20,
                    other.body.top - r.top + 8
                ),
                DARK
            );
            let path = std::env::temp_dir().join(format!("ScreenShot-{}.png", std::process::id()));
            out.png(path.clone().into_os_string()).unwrap();
            let reader =
                png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()))
                    .read_info()
                    .unwrap();
            assert_eq!(reader.info().size(), (760, 380));
            drop(reader);
            std::fs::remove_file(path).unwrap();
        }
    }
    #[test]
    fn clipboard_bitmap() {
        unsafe {
            let src = Surface::new(100, 50).unwrap();
            rounded(src.dc, rect(0, 0, 100, 50), MINT, 4);
            let bmp = src.clipboard_bitmap().unwrap();
            let mut info: BITMAP = zeroed();
            assert_ne!(
                GetObjectW(
                    bmp,
                    size_of::<BITMAP>() as _,
                    (&mut info as *mut BITMAP).cast()
                ),
                0
            );
            assert_eq!((info.bmWidth, info.bmHeight), (100, 50));
            let dc = CreateCompatibleDC(null_mut());
            let old = SelectObject(dc, bmp);
            assert_eq!(GetPixel(dc, 30, 30), MINT);
            SelectObject(dc, old);
            DeleteDC(dc);
            DeleteObject(bmp);
            assert_ne!(OpenClipboard(null_mut()), 0);
            CloseClipboard();
        }
    }
    #[test]
    fn toolbar_tracks_selection_without_arming_draw_mode() {
        unsafe {
            let mut s = Shot::capture(0, 0, 640, 480).unwrap();
            s.k = 100;
            let area = rect(40, 100, 560, 340);
            s.area = Some(area);
            let bar = s.toolbar(area);
            let ui = Surface::new(640, 480).unwrap();
            let colors = |s: &Shot| {
                s.paint(ui.dc);
                (
                    GetPixel(ui.dc, bar.left + 14, bar.top + 14),
                    GetPixel(ui.dc, bar.left + 66, bar.top + 14),
                )
            };
            assert_eq!(colors(&s), (DARK, DARK));
            s.tool = Tool::Arrow;
            let arrow = colors(&s);
            assert_ne!(arrow.0, DARK);
            s.push(Mark::Arrow(pt(60, 130), pt(240, 290), RED));
            s.tool = Tool::Select;
            assert_eq!(colors(&s), arrow);
            let note = s.callout(area, pt(310, 340), pt(530, 160));
            s.draft = Some(Draft {
                callout: note,
                index: None,
                resizing: None,
            });
            assert_eq!(colors(&s), (DARK, arrow.0));
            s.draft = None;
            s.push(Mark::Bubble(note, "Note".into()));
            assert_eq!(colors(&s), (DARK, arrow.0));
            s.selected = Some(0);
            assert_eq!(colors(&s), arrow);
            s.selected = None;
            assert_eq!(colors(&s), (DARK, DARK));
            assert!(s.tool == Tool::Select);
        }
    }
    #[test]
    fn continuous_notes() {
        unsafe {
            let instance = GetModuleHandleW(null());
            let h = CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            let edit = CreateWindowExW(
                0,
                w!("EDIT"),
                null(),
                WS_CHILD,
                0,
                0,
                0,
                0,
                h,
                null_mut(),
                instance,
                null(),
            );
            assert!(!edit.is_null());
            let mut shot = Shot::capture(0, 0, 640, 480).unwrap();
            shot.area = Some(rect(20, 100, 600, 360));
            shot.k = 100;
            let mut app = App {
                shot: Some(shot),
                edit,
            };
            let click = |app: &mut App, x: isize| {
                app.event(h, WM_LBUTTONDOWN, 0, x + (64 << 16));
            };
            click(&mut app, 320);
            for (i, text) in ["一", "二", "三"].iter().enumerate() {
                let x = 50 + i as isize * 180;
                app.event(h, WM_LBUTTONDOWN, 0, x + (380 << 16));
                app.event(h, WM_LBUTTONUP, 0, x + 150 + (180 << 16));
                SetWindowTextW(edit, wide(text).as_ptr());
                if i == 0 {
                    app.event(h, WM_KEYDOWN, VK_RETURN as usize, 0);
                }
                assert!(app.shot.as_ref().unwrap().tool == Tool::Note);
            }
            app.event(h, WM_KEYDOWN, VK_ESCAPE as usize, 0);
            let s = app.shot.as_ref().unwrap();
            assert!(s.draft.is_none() && s.highlighted_tool() == Tool::Select);
            assert_eq!(s.marks.len(), 3);
            for (m, text) in s.marks.iter().zip(["一", "二", "三"]) {
                assert!(matches!(m,Mark::Bubble(_,t) if t==text));
            }
            click(&mut app, 320);
            app.event(h, WM_LBUTTONDOWN, 0, 100 + (420 << 16));
            app.event(h, WM_LBUTTONUP, 0, 300 + (300 << 16));
            SetWindowTextW(edit, w!("四"));
            click(&mut app, 268);
            let s = app.shot.as_ref().unwrap();
            assert!(s.tool == Tool::Arrow && s.draft.is_none() && s.marks.len() == 4);
            for tool in [Tool::Note, Tool::Arrow, Tool::Select] {
                app.shot.as_mut().unwrap().tool = tool;
                for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP] {
                    app.event(h, msg, 0, 330 + (240 << 16));
                }
                let s = app.shot.as_ref().unwrap();
                assert_eq!(s.draft.as_ref().unwrap().index, Some(1));
                let mut buf = [0u16; 32];
                let n = GetWindowTextW(edit, buf.as_mut_ptr(), 32);
                assert_eq!(
                    String::from_utf16_lossy(&buf[..n as usize]),
                    if tool == Tool::Note {
                        "二"
                    } else {
                        "修改后"
                    }
                );
                SetWindowTextW(edit, w!("修改后"));
                app.event(h, WM_KEYDOWN, VK_RETURN as usize, 0);
                let s = app.shot.as_ref().unwrap();
                assert!(s.tool == tool && s.draft.is_none() && s.marks.len() == 4);
                assert!(matches!(&s.marks[1],Mark::Bubble(_,t) if t=="修改后"));
            }
            DestroyWindow(h);
        }
    }
    #[test]
    fn interaction() {
        unsafe {
            let h = CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!h.is_null());
            let mut app = App {
                shot: Some(Shot::capture(0, 0, 640, 480).unwrap()),
                edit: null_mut(),
            };
            app.shot.as_mut().unwrap().k = 100;
            for (msg, x, y) in [
                (WM_LBUTTONDOWN, 540, 420),
                (WM_MOUSEMOVE, 130, 130),
                (WM_LBUTTONUP, 100, 100),
                (WM_LBUTTONDOWN, 540, 420),
                (WM_LBUTTONUP, 560, 440),
                (WM_LBUTTONDOWN, 120, 130),
                (WM_LBUTTONUP, 320, 330),
            ] {
                app.event(h, msg, 0, x + (y << 16));
            }
            let r = app.shot.as_ref().unwrap().area.unwrap();
            assert_eq!((r.left, r.top, width(r), height(r)), (100, 100, 460, 340));
            let s = app.shot.as_ref().unwrap();
            assert!(s.tool == Tool::Arrow && s.highlighted_tool() == Tool::Arrow);
            assert!(matches!(s.marks.as_slice(), [Mark::Arrow(..)]));
            let mut keys = [0u8; 256];
            GetKeyboardState(keys.as_mut_ptr());
            let saved = keys;
            keys[VK_CONTROL as usize] = 128;
            SetKeyboardState(keys.as_ptr());
            for (key, count) in [(VK_Z, 0), (VK_Y, 1)] {
                app.event(h, WM_KEYDOWN, key as usize, 0);
                assert_eq!(app.shot.as_ref().unwrap().marks.len(), count);
                assert!(app.shot.as_ref().unwrap().tool == Tool::Arrow);
            }
            for (msg, x, y) in [
                (WM_LBUTTONDOWN, 220, 230),
                (WM_LBUTTONUP, 410, 130),
                (WM_LBUTTONDOWN, 410, 130),
                (WM_LBUTTONUP, 420, 310),
            ] {
                app.event(h, msg, 0, x + (y << 16));
            }
            let s = app.shot.as_ref().unwrap();
            assert_eq!(s.marks.len(), 3);
            assert!(s.tool == Tool::Arrow && s.highlighted_tool() == Tool::Arrow);
            app.event(h, WM_LBUTTONDOWN, 0, 330 + (64 << 16));
            assert!(app.shot.as_ref().unwrap().tool == Tool::Note);
            app.event(h, WM_LBUTTONDOWN, 0, 278 + (64 << 16));
            app.event(h, WM_LBUTTONDOWN, 0, 278 + (64 << 16));
            assert!(app.shot.as_ref().unwrap().tool == Tool::Arrow);
            app.event(h, WM_LBUTTONDOWN, 0, 250 + (200 << 16));
            app.event(h, WM_KEYDOWN, VK_ESCAPE as usize, 0);
            app.event(h, WM_KEYDOWN, VK_ESCAPE as usize, 1 << 30);
            let s = app.shot.as_ref().unwrap();
            assert!(s.drag.is_none() && s.highlighted_tool() == Tool::Select);
            assert_eq!(s.marks.len(), 3);
            for (msg, x, y) in [
                (WM_LBUTTONDOWN, 280, 230),
                (WM_MOUSEMOVE, 315, 246),
                (WM_LBUTTONUP, 315, 246),
                (WM_LBUTTONDOWN, 560, 225),
                (WM_LBUTTONUP, 600, 230),
                (WM_LBUTTONDOWN, 560, 440),
                (WM_LBUTTONUP, 580, 460),
            ] {
                app.event(h, msg, 0, x + (y << 16));
            }
            for (key, right) in [(VK_Z, 560), (VK_Y, 580)] {
                app.event(h, WM_KEYDOWN, key as usize, 0);
                assert_eq!(app.shot.as_ref().unwrap().area.unwrap().right, right);
            }
            SetKeyboardState(saved.as_ptr());
            app.event(h, WM_KEYDOWN, VK_ESCAPE as usize, 0);
            assert!(app.shot.is_none());
            DestroyWindow(h);
        }
    }
}

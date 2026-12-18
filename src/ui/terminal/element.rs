use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    App, Bounds, Element, ElementId, ElementInputHandler, Entity, FocusHandle, Font, FontWeight,
    GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, LayoutId, Pixels,
    SharedString, Style, TextAlign, TextRun, UnderlineStyle, Window, fill, outline, point, px,
    relative, size,
};

use super::render::{
    BgRun, RenderSnapshot, TextRunSpan, batch_background_runs, batch_text_spans, capture_snapshot,
};
use super::search::TermSearchState;
use super::view::TerminalView;
use crate::config::CursorStyle;
use crate::ssh::session::SshSessionHandle;
use crate::ui::theme::{bg_canvas, color_cyan, cursor_bg, fg_terminal};

pub const TERM_PAD_X: f32 = 10.0;
pub const TERM_PAD_Y: f32 = 8.0;

#[derive(Clone, Copy, Debug)]
pub struct TerminalMetrics {
    pub inner_x: f32,
    pub inner_y: f32,
    pub cell_width: f32,
    pub cell_height: f32,
    pub cols: u16,
    pub rows: u16,
    pub cursor_col: usize,
    pub cursor_row: usize,
}

impl Default for TerminalMetrics {
    fn default() -> Self {
        Self {
            inner_x: TERM_PAD_X,
            inner_y: TERM_PAD_Y,
            cell_width: 8.0,
            cell_height: 18.0,
            cols: 100,
            rows: 30,
            cursor_col: 0,
            cursor_row: 0,
        }
    }
}

pub struct TerminalElement {
    view: Entity<TerminalView>,
    focus_handle: FocusHandle,
    session: Arc<SshSessionHandle>,
    metrics: Rc<Cell<TerminalMetrics>>,
    font_family: SharedString,
    font_size: f32,
    line_height_mult: f32,
    cursor_style: CursorStyle,
    has_focus: bool,
    marked_text: String,
    search_snapshot: TermSearchState,
}

impl TerminalElement {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        view: Entity<TerminalView>,
        focus_handle: FocusHandle,
        session: Arc<SshSessionHandle>,
        metrics: Rc<Cell<TerminalMetrics>>,
        font_family: SharedString,
        font_size: f32,
        line_height_mult: f32,
        cursor_style: CursorStyle,
        has_focus: bool,
        marked_text: String,
        search_snapshot: TermSearchState,
    ) -> Self {
        Self {
            view,
            focus_handle,
            session,
            metrics,
            font_family,
            font_size,
            line_height_mult,
            cursor_style,
            has_focus,
            marked_text,
            search_snapshot,
        }
    }
}

pub struct TerminalPrepaintState {
    _hitbox: Hitbox,
    cell_width: f32,
    cell_height: f32,
    rows: u16,
    font: Font,
    bold_font: Font,
    font_size: Pixels,
    snapshot: RenderSnapshot,
    bg_runs: Vec<BgRun>,
    text_spans: Vec<TextRunSpan>,
}

impl Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = TerminalPrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);

        let font_size = px(self.font_size.clamp(9.0, 28.0));
        let mut font = Font {
            family: self.font_family.clone(),
            ..Default::default()
        };
        font.weight = FontWeight::NORMAL;
        let mut bold_font = font.clone();
        bold_font.weight = FontWeight::BOLD;

        let sample_run = TextRun {
            len: 1,
            font: font.clone(),
            color: fg_terminal(),
            ..Default::default()
        };
        let shaped_m = window.text_system().shape_line(
            SharedString::new_static("M"),
            font_size,
            &[sample_run],
            None,
        );
        let cell_width = f32::from(shaped_m.width()).max(4.0).round();
        let cell_height = (self.font_size * self.line_height_mult.clamp(1.0, 1.8))
            .max(10.0)
            .round();

        let avail_w = (f32::from(bounds.size.width) - TERM_PAD_X * 2.0).max(cell_width * 2.0);
        let avail_h = (f32::from(bounds.size.height) - TERM_PAD_Y * 2.0).max(cell_height * 2.0);
        let cols = ((avail_w / cell_width).floor() as u16).max(2);
        let rows = ((avail_h / cell_height).floor() as u16).max(2);

        let prev = self.metrics.get();
        if (prev.cols != cols || prev.rows != rows)
            && let Err(err) = self.session.resize(cols, rows)
        {
            eprintln!("terminal resize({cols}x{rows}) failed: {err}");
        }

        let snapshot = capture_snapshot(
            &self.session,
            cols,
            rows,
            self.has_focus,
            self.cursor_style,
            &self.search_snapshot,
        );
        let bg_runs = batch_background_runs(&snapshot.cells);
        let text_spans = batch_text_spans(&snapshot.cells);

        let (cursor_col, cursor_row) = snapshot
            .cursor_pos
            .unwrap_or((prev.cursor_col, prev.cursor_row));
        self.metrics.set(TerminalMetrics {
            inner_x: f32::from(bounds.origin.x) + TERM_PAD_X,
            inner_y: f32::from(bounds.origin.y) + TERM_PAD_Y,
            cell_width,
            cell_height,
            cols,
            rows,
            cursor_col,
            cursor_row,
        });

        TerminalPrepaintState {
            _hitbox: hitbox,
            cell_width,
            cell_height,
            rows,
            font,
            bold_font,
            font_size,
            snapshot,
            bg_runs,
            text_spans,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.handle_input(
            &self.focus_handle,
            ElementInputHandler::new(bounds, self.view.clone()),
            cx,
        );

        let canvas_bg = bg_canvas();
        window.paint_quad(fill(bounds, canvas_bg));

        let inner_x = (f32::from(bounds.origin.x) + TERM_PAD_X).round();
        let inner_y = (f32::from(bounds.origin.y) + TERM_PAD_Y).round();
        let cw = prepaint.cell_width;
        let ch = prepaint.cell_height;
        let line_h = px(ch);

        // Pass 1: batched background runs
        for run in &prepaint.bg_runs {
            let rect = Bounds {
                origin: point(
                    px(inner_x + run.start_col as f32 * cw),
                    px(inner_y + run.row as f32 * ch),
                ),
                size: size(px((run.end_col - run.start_col) as f32 * cw), line_h),
            };
            window.paint_quad(fill(rect, run.color));
        }

        // Pass 2: batched text spans
        for span in &prepaint.text_spans {
            let text: SharedString = span.text.clone().into();
            let run = TextRun {
                len: text.len(),
                font: if span.bold {
                    prepaint.bold_font.clone()
                } else {
                    prepaint.font.clone()
                },
                color: span.fg,
                ..Default::default()
            };
            let shaped = window
                .text_system()
                .shape_line(text, prepaint.font_size, &[run], None);
            let origin = point(
                px(inner_x + span.col as f32 * cw),
                px(inner_y + span.row as f32 * ch),
            );
            if let Err(err) = shaped.paint(origin, line_h, TextAlign::Left, None, window, cx) {
                eprintln!("terminal paint text span failed: {err}");
            }
        }

        // Pass 3: underline / strikeout / non-block cursor overlays
        for cell in &prepaint.snapshot.cells {
            let x = inner_x + cell.col as f32 * cw;
            let y = inner_y + cell.row as f32 * ch;
            let w = cw * if cell.wide { 2.0 } else { 1.0 };

            if cell.underline {
                let rect = Bounds {
                    origin: point(px(x), px(y + ch - 2.0)),
                    size: size(px(w), px(1.0)),
                };
                window.paint_quad(fill(rect, cell.fg));
            }
            if cell.strikeout {
                let rect = Bounds {
                    origin: point(px(x), px(y + ch * 0.5)),
                    size: size(px(w), px(1.0)),
                };
                window.paint_quad(fill(rect, cell.fg));
            }
        }

        // Pass 4: cursor (non-block, unfocused outline, or block cursor on empty cell)
        if let Some((col, row)) = prepaint.snapshot.cursor_pos {
            let x = inner_x + col as f32 * cw;
            let y = inner_y + row as f32 * ch;
            let has_cell_at_cursor = prepaint
                .snapshot
                .cells
                .iter()
                .any(|c| c.col == col && c.row == row);
            paint_cursor(
                window,
                x,
                y,
                cw,
                ch,
                self.has_focus,
                self.cursor_style,
                has_cell_at_cursor,
                cursor_bg(),
            );
        }

        // Pass 5: IME composition (marked text) preview at cursor
        if !self.marked_text.is_empty()
            && let Some((col, row)) = prepaint.snapshot.cursor_pos
        {
            let x = inner_x + col as f32 * cw;
            let y = inner_y + row as f32 * ch;
            let text: SharedString = self.marked_text.clone().into();
            let run = TextRun {
                len: text.len(),
                font: prepaint.font.clone(),
                color: fg_terminal(),
                underline: Some(UnderlineStyle {
                    color: Some(color_cyan()),
                    thickness: px(1.5),
                    wavy: false,
                }),
                ..Default::default()
            };
            let shaped = window
                .text_system()
                .shape_line(text, prepaint.font_size, &[run], None);
            let bg_bounds = Bounds {
                origin: point(px(x), px(y)),
                size: size(shaped.width().max(px(cw)), line_h),
            };
            window.paint_quad(fill(bg_bounds, gpui_kit::rgb(0x232830)));
            if let Err(err) =
                shaped.paint(bg_bounds.origin, line_h, TextAlign::Left, None, window, cx)
            {
                eprintln!("terminal paint IME marked text failed: {err}");
            }
        }

        // Pass 6: minimal scrollbar indicator when scrolled back
        if prepaint.snapshot.display_offset > 0 && prepaint.snapshot.history_size > 0 {
            let total_lines = (prepaint.snapshot.history_size + usize::from(prepaint.rows)) as f32;
            let track_h = (f32::from(bounds.size.height) - 8.0).max(20.0);
            let thumb_h = ((f32::from(prepaint.rows) / total_lines) * track_h).clamp(20.0, track_h);
            let frac = 1.0
                - (prepaint.snapshot.display_offset as f32 / prepaint.snapshot.history_size as f32)
                    .clamp(0.0, 1.0);
            let thumb_y = f32::from(bounds.origin.y) + 4.0 + frac * (track_h - thumb_h);
            let thumb_x = f32::from(bounds.origin.x) + f32::from(bounds.size.width) - 5.0;
            let thumb = Bounds {
                origin: point(px(thumb_x), px(thumb_y)),
                size: size(px(3.0), px(thumb_h)),
            };
            window.paint_quad(fill(thumb, gpui_kit::rgb(0x3B4252)));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_cursor(
    window: &mut Window,
    x: f32,
    y: f32,
    cw: f32,
    ch: f32,
    has_focus: bool,
    style: CursorStyle,
    has_cell_at_cursor: bool,
    color: Hsla,
) {
    let rect = Bounds {
        origin: point(px(x), px(y)),
        size: size(px(cw), px(ch)),
    };
    if !has_focus {
        window.paint_quad(outline(rect, color, gpui_kit::BorderStyle::Solid));
        return;
    }
    match style {
        CursorStyle::Block => {
            if !has_cell_at_cursor {
                window.paint_quad(fill(rect, color));
            }
        }
        CursorStyle::Bar => {
            let bar = Bounds {
                origin: point(px(x), px(y + 1.0)),
                size: size(px(2.0), px((ch - 2.0).max(2.0))),
            };
            window.paint_quad(fill(bar, color));
        }
        CursorStyle::Underline => {
            let ul = Bounds {
                origin: point(px(x), px(y + ch - 2.0)),
                size: size(px(cw), px(2.0)),
            };
            window.paint_quad(fill(ul, color));
        }
    }
}

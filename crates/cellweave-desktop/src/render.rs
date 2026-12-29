use bytemuck::{Pod, Zeroable};
use cellweave_core::{Address, CellRange, Value};
use cellweave_desktop::{Editor, Grid, HEADER_H, LEFT, Modal, Position, STATUS_H, TOP, TextField};
use fontdue::{Font, FontSettings, Metrics};
use std::collections::HashMap;
use wgpu::*;

const ATLAS: u32 = 2048;
type Color = [f32; 4];
fn color(c: u32) -> Color {
    fn channel(x: u32) -> f32 {
        let n = x as f32 / 255.;
        if n <= 0.04045 {
            n / 12.92
        } else {
            ((n + 0.055) / 1.055).powf(2.4)
        }
    }
    [
        channel((c >> 16) & 255),
        channel((c >> 8) & 255),
        channel(c & 255),
        1.,
    ]
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: Color,
}
#[derive(Clone, Copy)]
struct Glyph {
    metrics: Metrics,
    x: u32,
    y: u32,
}
struct Atlas {
    texture: Texture,
    font: Font,
    glyphs: HashMap<(char, u16), Glyph>,
    x: u32,
    y: u32,
    row: u32,
}
impl Atlas {
    fn new(device: &Device) -> Result<Self, String> {
        let font = Font::from_bytes(
            include_bytes!("../assets/LiberationSans-Regular.ttf") as &[u8],
            FontSettings::default(),
        )
        .map_err(str::to_owned)?;
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("Cellweave glyph atlas"),
            size: Extent3d {
                width: ATLAS,
                height: ATLAS,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            texture_binding_view_dimension: None,
            format: TextureFormat::R8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        Ok(Self {
            texture,
            font,
            glyphs: HashMap::new(),
            x: 1,
            y: 1,
            row: 0,
        })
    }
    fn begin(&mut self) {
        if self.y > ATLAS * 3 / 4 {
            self.glyphs.clear();
            self.x = 1;
            self.y = 1;
            self.row = 0;
        }
    }
    fn glyph(&mut self, queue: &Queue, ch: char, size: u16) -> Option<Glyph> {
        let ch = if self.font.lookup_glyph_index(ch) == 0 {
            '?'
        } else {
            ch
        };
        if let Some(g) = self.glyphs.get(&(ch, size)) {
            return Some(*g);
        }
        let (metrics, bytes) = self.font.rasterize(ch, size as f32);
        let w = metrics.width as u32;
        let h = metrics.height as u32;
        if self.x + w + 2 >= ATLAS {
            self.x = 1;
            self.y += self.row + 2;
            self.row = 0;
        }
        if self.y + h + 2 >= ATLAS {
            return None;
        }
        let g = Glyph {
            metrics,
            x: self.x,
            y: self.y,
        };
        if w > 0 && h > 0 {
            queue.write_texture(
                TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level: 0,
                    origin: Origin3d {
                        x: self.x,
                        y: self.y,
                        z: 0,
                    },
                    aspect: TextureAspect::All,
                },
                &bytes,
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w),
                    rows_per_image: Some(h),
                },
                Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            self.x += w + 2;
            self.row = self.row.max(h);
        }
        self.glyphs.insert((ch, size), g);
        Some(g)
    }
    fn width(&self, text: &str, size: f32, scale: f32) -> f32 {
        let px = (size * scale).round().clamp(9., 64.);
        text.chars()
            .take_while(|c| *c != '\n')
            .map(|ch| {
                let ch = if self.font.lookup_glyph_index(ch) == 0 {
                    '?'
                } else {
                    ch
                };
                self.font.metrics(ch, px).advance_width / scale
            })
            .sum()
    }
}
#[derive(Clone, Copy)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}
impl Rect {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
}
struct Draw<'a> {
    vertices: &'a mut Vec<Vertex>,
    atlas: &'a mut Atlas,
    queue: &'a Queue,
    grid: Grid,
    scale: f32,
}
impl Draw<'_> {
    fn quad(&mut self, r: Rect, uv: [f32; 4], c: Color) {
        if r.w <= 0. || r.h <= 0. {
            return;
        }
        let point = |x: f32, y: f32| {
            [
                2. * x / self.grid.width - 1.,
                1. - 2. * y / self.grid.height,
            ]
        };
        let v = |x, y, u, v| Vertex {
            position: point(x, y),
            uv: [u, v],
            color: c,
        };
        let [u0, v0, u1, v1] = uv;
        let a = v(r.x, r.y, u0, v0);
        let b = v(r.x + r.w, r.y, u1, v0);
        let c = v(r.x + r.w, r.y + r.h, u1, v1);
        let d = v(r.x, r.y + r.h, u0, v1);
        self.vertices.extend_from_slice(&[a, b, c, a, c, d]);
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: u32) {
        self.quad(Rect::new(x, y, w, h), [-1.; 4], color(c));
    }
    fn border(&mut self, r: Rect, t: f32, c: u32) {
        self.rect(r.x, r.y, r.w, t, c);
        self.rect(r.x, r.y + r.h - t, r.w, t, c);
        self.rect(r.x, r.y, t, r.h, c);
        self.rect(r.x + r.w - t, r.y, t, r.h, c);
    }
    fn text(&mut self, text: &str, x: f32, y: f32, size: f32, max: f32, c: u32) {
        let px = (size * self.scale).round().clamp(9., 64.) as u16;
        let baseline = y + size * 0.82;
        let mut pen = x;
        for ch in text.chars().take_while(|c| *c != '\n') {
            if ch.is_control() {
                continue;
            }
            let Some(g) = self.atlas.glyph(self.queue, ch, px) else {
                break;
            };
            let adv = g.metrics.advance_width / self.scale;
            if pen + adv > x + max {
                break;
            }
            let w = g.metrics.width as f32 / self.scale;
            let h = g.metrics.height as f32 / self.scale;
            let x0 = pen + g.metrics.xmin as f32 / self.scale;
            let y0 = baseline - g.metrics.ymin as f32 / self.scale - h;
            if w > 0. && h > 0. && x0 >= x - 1. && x0 + w <= x + max + 1. {
                self.quad(
                    Rect::new(x0, y0, w, h),
                    [
                        g.x as f32 / ATLAS as f32,
                        g.y as f32 / ATLAS as f32,
                        (g.x + g.metrics.width as u32) as f32 / ATLAS as f32,
                        (g.y + g.metrics.height as u32) as f32 / ATLAS as f32,
                    ],
                    color(c),
                );
            }
            pen += adv;
        }
    }
    fn centered(&mut self, s: &str, r: Rect, size: f32, c: u32) {
        let width = self
            .atlas
            .width(s, size, self.scale)
            .min((r.w - 6.).max(0.));
        self.text(
            s,
            r.x + (r.w - width) / 2.,
            r.y + (r.h - size) / 2.,
            size,
            r.w - 6.,
            c,
        );
    }
    fn button(&mut self, s: &str, r: Rect, primary: bool) {
        self.rect(
            r.x,
            r.y,
            r.w,
            r.h,
            if primary { 0x0e6558 } else { 0xf2f5f4 },
        );
        if !primary {
            self.border(r, 1., 0xd2dcd8);
        }
        self.centered(s, r, 14., if primary { 0xffffff } else { 0x23443d });
    }
    fn field(&mut self, field: &TextField, r: Rect, size: f32) {
        self.rect(r.x, r.y, r.w, r.h, 0xffffff);
        self.border(r, 2., 0x118675);
        // Shift long text so the cursor remains visible; never slice inside UTF-8.
        let mut start = 0;
        let limit = (r.w - 16.).max(1.);
        let mut width = self
            .atlas
            .width(&field.text[..field.cursor], size, self.scale);
        for (i, ch) in field.text[..field.cursor].char_indices() {
            if width <= limit - 4. {
                break;
            }
            width -= self.atlas.width(&ch.to_string(), size, self.scale);
            start = i + ch.len_utf8();
        }
        if field.all {
            self.rect(r.x + 6., r.y + 5., limit, r.h - 10., 0xe0f1eb);
        }
        self.text(
            &field.text[start..].replace('\n', "↵").replace('\t', " "),
            r.x + 8.,
            r.y + (r.h - size) / 2.,
            size,
            limit,
            0x142d26,
        );
        let cursor = (r.x + 8. + width).min(r.x + r.w - 4.);
        if !field.all {
            self.rect(cursor, r.y + 7., 1.5, r.h - 14., 0x0c806e);
        }
    }
    fn draw(&mut self, e: &mut Editor) {
        let Grid {
            width: w,
            height: h,
            ..
        } = self.grid;
        self.rect(0., 0., w, h, 0xf6f8f7);
        self.rect(0., 0., w, 45., 0x164f43);
        self.rect(16., 10., 25., 25., 0xf0f7ef);
        for n in 1..3 {
            self.rect(16. + 8. * n as f32, 11., 1., 23., 0x164f43);
            self.rect(17., 10. + 8. * n as f32, 23., 1., 0x164f43);
        }
        self.text("Cellweave", 52., 12., 21., 165., 0xffffff);
        let name = e
            .path
            .as_deref()
            .and_then(|p| p.file_name())
            .map_or("Untitled".into(), |n| n.to_string_lossy());
        let title = format!("{}{}", name, if e.dirty { "  • unsaved" } else { "" });
        self.text(&title, 205., 15., 15., w - 360., 0xe0f1eb);
        self.text("LOCAL WORKBOOK", w - 145., 16., 12., 135., 0xbaddd1);
        self.rect(0., 45., w, 48., 0xffffff);
        for (label, x, width) in toolbar() {
            self.button(label, Rect::new(x, 54., width, 30.), label == "Save");
        }
        self.rect(0., 93., w, 1., 0xd7e0dd);
        self.button(
            &e.selected.address().to_string(),
            Rect::new(14., 102., 91., 32.),
            false,
        );
        self.text("fx", 116., 109., 20., 27., 0x307365);
        let bar = Rect::new(145., 102., (w - 159.).max(1.), 32.);
        if let Some(field) = &e.editing {
            self.field(field, bar, 16.);
        } else {
            self.rect(bar.x, bar.y, bar.w, bar.h, 0xffffff);
            self.border(bar, 1., 0xc6d5cf);
            self.text(e.raw(), bar.x + 8., bar.y + 8., 16., bar.w - 16., 0x193b31);
        }
        self.rect(0., 140., w, 42., 0xe5eeeb);
        for (label, x, width) in sheet_toolbar() {
            self.button(label, Rect::new(x, 145., width, 30.), false);
        }
        self.text(
            &format!(
                "{} ({}/{})",
                e.sheet_name(),
                e.sheet_index() + 1,
                e.book.sheets().count()
            ),
            578.,
            153.,
            14.,
            (w - 588.).max(1.),
            0x33584e,
        );
        self.rect(0., 182., w, 42., 0xffffff);
        for (label, x, width) in format_toolbar() {
            self.button(label, Rect::new(x, 188., width, 30.), false);
        }
        self.rect(0., 223., w, 1., 0xd7e0dd);
        self.rect(0., TOP, w, (h - TOP - STATUS_H).max(0.), 0xffffff);
        self.rect(0., TOP, LEFT, HEADER_H, 0xe5eeeb);
        let layout = e.layout(self.grid);
        let selection = e.selection();
        let end_x = layout.columns.last().map_or(LEFT, |s| s.start + s.size);
        let end_y = layout
            .rows
            .last()
            .map_or(TOP + HEADER_H, |s| s.start + s.size);
        self.rect(0., TOP + HEADER_H, LEFT, end_y - TOP - HEADER_H, 0xeaf0ee);
        self.rect(LEFT, TOP, end_x - LEFT, HEADER_H, 0xeaf0ee);
        for slot in &layout.columns {
            let x = slot.start;
            let cw = slot.size;
            let p = Position {
                row: 0,
                col: slot.index,
            };
            if slot.index >= selection.first().col() && slot.index <= selection.last().col() {
                self.rect(x, TOP, cw, HEADER_H, 0xbde3d5);
            }
            let mut letter = p.address().to_string();
            letter.pop();
            self.centered(&letter, Rect::new(x, TOP, cw, HEADER_H), 14., 0x33584e);
            self.rect(x, TOP, 1., end_y - TOP, 0xd6e1dd);
        }
        for row in &layout.rows {
            self.rect(0., row.start, end_x, 1., 0xd6e1dd);
        }
        let mut drawn = std::collections::BTreeSet::new();
        for row in &layout.rows {
            let y = row.start;
            let ch = row.size;
            if row.index >= selection.first().row() && row.index <= selection.last().row() {
                self.rect(0., y, LEFT, ch, 0xbde3d5);
            }
            self.centered(
                &(row.index + 1).to_string(),
                Rect::new(0., y, LEFT, ch),
                13.,
                0x33584e,
            );
            for col in &layout.columns {
                let a = Address::new(row.index, col.index).expect("layout bounded");
                let range = e.sheet().merged_range(a).unwrap_or(CellRange::new(a, a));
                if !drawn.insert(range.first()) {
                    continue;
                }
                let Some((x, y, cw, ch)) = layout.rect(range) else {
                    continue;
                };
                let p = Position {
                    row: range.first().row(),
                    col: range.first().col(),
                };
                let selected = selection.intersects(range);
                let style = e.book.display_style(e.active, p.address());
                let [flags, _, size, fg, bg, align, _] = style.words();
                let background = if bg != cellweave_core::DEFAULT_BACKGROUND {
                    bg
                } else if selected {
                    0xf1f9f5
                } else {
                    0xffffff
                };
                // Clear interior grid rules, including those beneath merged ranges.
                self.rect(
                    x + 1.,
                    y + 1.,
                    (cw - 1.).max(0.),
                    (ch - 1.).max(0.),
                    background,
                );
                if let Some((color, extent)) = e.book.data_bar(e.active, p.address()) {
                    let mix = |shift: u32| {
                        ((((color >> shift) & 255) * 47 + ((background >> shift) & 255) * 53) / 100)
                            << shift
                    };
                    let tinted = mix(16) | mix(8) | mix(0);
                    self.rect(
                        x + 1.,
                        y + 1.,
                        (cw - 2.).max(0.) * f32::from(extent) / 1000.,
                        (ch - 2.).max(0.),
                        tinted,
                    );
                }
                let value = e.cached_value(p);
                let v = style.display(value);
                let size = (size as f32).min((ch - 6.).max(8.));
                let ink = if matches!(value, Value::Error(_)) {
                    0xa23243
                } else {
                    fg
                };
                let numeric = matches!(value, Value::Number(_) | Value::Bool(_));
                let lines = if flags & 8 != 0 {
                    let mut lines = vec![String::new()];
                    for c in v.chars() {
                        let line = lines.last_mut().expect("initial line");
                        if c == '\n'
                            || !line.is_empty()
                                && self.atlas.width(line, size, self.scale)
                                    + self
                                        .atlas
                                        .width(c.encode_utf8(&mut [0; 4]), size, self.scale)
                                    > cw - 14.
                        {
                            if (lines.len() + 1) as f32 * (size + 3.) > ch - 4. {
                                break;
                            }
                            lines.push(String::new());
                        }
                        if c != '\n' {
                            lines.last_mut().expect("initial line").push(c);
                        }
                    }
                    lines
                } else {
                    vec![v]
                };
                let line_height = size + 3.;
                let start_y = y + ((ch - lines.len() as f32 * line_height) / 2.).max(2.);
                for (i, line) in lines.iter().enumerate() {
                    let width = self.atlas.width(line, size, self.scale);
                    let tx = match align {
                        2 => x + ((cw - width) / 2.).max(7.),
                        3 => x + (cw - 8. - width).max(7.),
                        0 if numeric => x + (cw - 8. - width).max(7.),
                        _ => x + 7.,
                    };
                    let ty = start_y + i as f32 * line_height;
                    self.text(line, tx, ty, size, (x + cw - 6. - tx).max(0.), ink);
                    if flags & 1 != 0 {
                        self.text(line, tx + 0.5, ty, size, (x + cw - 6.5 - tx).max(0.), ink);
                    }
                    if flags & 4 != 0 {
                        self.rect(
                            tx,
                            (ty + size).min(y + ch - 2.),
                            width.min((x + cw - 6. - tx).max(0.)),
                            1.,
                            ink,
                        );
                    }
                }
                if flags & 16 != 0 {
                    self.border(Rect::new(x, y, cw, ch), 1., fg);
                }
            }
        }
        // Draw selection outline after cell contents so it remains visible.
        if let Some((x, y, cw, ch)) = layout.rect(selection) {
            self.border(Rect::new(x, y, cw, ch), 2., 0x118675);
            if layout
                .cell_rect(Position {
                    row: selection.last().row(),
                    col: selection.last().col(),
                })
                .is_some()
            {
                self.rect(x + cw - 6., y + ch - 6., 6., 6., 0x118675);
            }
        }
        for slot in layout.columns.iter().filter(|s| s.frozen) {
            self.rect(slot.start + slot.size - 1., TOP, 1., end_y - TOP, 0x99b7aa);
        }
        for slot in layout.rows.iter().filter(|s| s.frozen) {
            self.rect(0., slot.start + slot.size - 1., end_x, 1., 0x99b7aa);
        }
        self.rect(end_x, TOP, 1., end_y - TOP, 0xd6e1dd);
        self.rect(0., end_y, end_x, 1., 0xd6e1dd);
        self.rect(0., TOP, LEFT, HEADER_H, 0xdae5e1);
        self.rect(LEFT - 1., TOP, 1., end_y - TOP, 0x99b7aa);
        self.rect(0., TOP + HEADER_H - 1., end_x, 1., 0x99b7aa);
        self.rect(0., h - STATUS_H, w, STATUS_H, 0x204e43);
        self.text(
            if layout.filter_paused {
                "Filter paused: calculation limit; simplify the key or unfilter"
            } else {
                &e.status
            },
            14.,
            h - 24.,
            13.,
            w - 245.,
            0xf3fbf7,
        );
        self.text(
            &format!(
                "{} cells · {}:{}",
                e.sheet().len(),
                selection.first(),
                selection.last()
            ),
            w - 210.,
            h - 24.,
            13.,
            195.,
            0xd0eadd,
        );
        if let Some(modal) = &e.modal {
            match modal {
                Modal::ChartPreview(i) => self.chart_preview(e, *i),
                _ => self.modal(modal, &e.status),
            }
        }
    }
    fn polygon(&mut self, points: [[f32; 2]; 3], ink: u32) {
        let c = color(ink);
        self.vertices.extend(points.into_iter().map(|p| Vertex {
            position: [
                2. * p[0] / self.grid.width - 1.,
                1. - 2. * p[1] / self.grid.height,
            ],
            uv: [-1.; 2],
            color: c,
        }));
    }
    fn segment(&mut self, a: [f32; 2], b: [f32; 2], ink: u32) {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let norm = dx.hypot(dy).max(0.1);
        let offset = [-dy / norm, dx / norm];
        let p = [a[0] + offset[0], a[1] + offset[1]];
        let q = [a[0] - offset[0], a[1] - offset[1]];
        let r = [b[0] + offset[0], b[1] + offset[1]];
        let s = [b[0] - offset[0], b[1] - offset[1]];
        self.polygon([p, q, r], ink);
        self.polygon([q, s, r], ink);
    }
    fn chart_preview(&mut self, e: &Editor, index: usize) {
        self.quad(
            Rect::new(0., 0., self.grid.width, self.grid.height),
            [-1.; 4],
            [0., 0.025, 0.018, 0.6],
        );
        let r = dialog(self.grid, true);
        self.rect(r.x, r.y, r.w, r.h, 0xf9fcfa);
        self.border(r, 1., 0x95c8b6);
        let Some(spec) = e.sheet().charts().nth(index) else {
            return;
        };
        self.text(
            &format!(
                "{} · {}/{}",
                spec.title(),
                index + 1,
                e.sheet().charts().count()
            ),
            r.x + 22.,
            r.y + 17.,
            20.,
            r.w - 44.,
            0x164f43,
        );
        let source = spec.range();
        self.text(
            &format!(
                "{}:{}  •  Live worksheet data",
                source.first(),
                source.last()
            ),
            r.x + 22.,
            r.y + 45.,
            13.,
            r.w - 44.,
            0x43665b,
        );
        let area = Rect::new(r.x + 42., r.y + 76., r.w - 84., 177.);
        self.rect(area.x, area.y, area.w, area.h, 0xffffff);
        self.border(area, 1., 0xc6d5cf);
        match e.book.chart_data(e.active, index) {
            Ok(data) => self.chart_plot(area, spec.kind(), &data),
            Err(_) => self.centered(
                "Chart calculation exceeds the work limit",
                area,
                15.,
                0x9b5627,
            ),
        }
        self.button(
            "Close Esc",
            Rect::new(r.x + r.w - 255., r.y + r.h - 49., 112., 31.),
            false,
        );
        self.button(
            "Next Enter",
            Rect::new(r.x + r.w - 130., r.y + r.h - 49., 112., 31.),
            true,
        );
    }
    fn chart_plot(&mut self, area: Rect, kind: u8, data: &cellweave_core::ChartData) {
        let palette = [
            0x236751, 0x3977b8, 0xca7537, 0x8b62a5, 0x9c493d, 0x4c9896, 0x8c832d, 0x626e88,
        ];
        if kind == 11 {
            self.chart_plot(
                Rect::new(
                    area.x + area.w * 0.18,
                    area.y + area.h * 0.3,
                    area.w * 0.64,
                    area.h * 0.36,
                ),
                2,
                data,
            );
            return;
        }
        if kind == 10 {
            if let Some(bins) = data.histogram() {
                let plot = Rect::new(area.x, area.y, area.w, area.h - 22.);
                self.chart_plot(plot, 0, &bins);
                let step = area.w / bins.labels.len() as f32;
                for (i, label) in bins.labels.iter().enumerate() {
                    self.text(
                        label,
                        area.x + i as f32 * step,
                        area.y + area.h - 13.,
                        9.,
                        step - 2.,
                        0x43665b,
                    );
                }
            } else {
                self.centered("No numeric observations", area, 15., 0x43665b);
            }
            return;
        }
        let n = data.labels.len();
        if n == 0 {
            return;
        }
        if kind == 3 {
            let Some(series) = data.series.first() else {
                return;
            };
            let scale = series
                .values
                .iter()
                .flatten()
                .fold(0f64, |m, &v| m.max(v))
                .max(f64::MIN_POSITIVE);
            let total = series
                .values
                .iter()
                .flatten()
                .map(|v| v.max(0.) / scale)
                .sum::<f64>();
            if total == 0. {
                self.centered("No positive values", area, 15., 0x43665b);
                return;
            }
            let center = [area.x + area.w / 2., area.y + area.h / 2.];
            let radius = area.h / 2. - 8.;
            let mut angle = -std::f64::consts::FRAC_PI_2;
            for (i, value) in series.values.iter().enumerate() {
                let fraction = value.unwrap_or(0.).max(0.) / scale / total;
                if fraction == 0. {
                    continue;
                }
                let sweep = fraction * std::f64::consts::TAU;
                let steps = (fraction * 128.).ceil().max(1.) as usize;
                for j in 0..steps {
                    let point = |k: usize| {
                        let a = angle + sweep * k as f64 / steps as f64;
                        [
                            center[0] + radius * a.cos() as f32,
                            center[1] + radius * a.sin() as f32,
                        ]
                    };
                    self.polygon([center, point(j), point(j + 1)], palette[i % palette.len()]);
                }
                angle += sweep;
            }
            for (i, label) in data.labels.iter().take(6).enumerate() {
                let x = area.x + i as f32 * (area.w / 6.);
                self.rect(x, area.y + area.h + 8., 9., 9., palette[i % palette.len()]);
                self.text(
                    label,
                    x + 13.,
                    area.y + area.h + 6.,
                    12.,
                    area.w / 6. - 16.,
                    0x33584e,
                );
            }
            return;
        }
        if kind == 8 {
            let Some((primary, secondary)) = data.combo_scales() else {
                self.centered("Combo requires two numeric axes", area, 15., 0x43665b);
                return;
            };
            let step = area.w / n as f32;
            let x = |i: usize| area.x + (i as f32 + 0.5) * step;
            for (i, series) in data.series.iter().enumerate() {
                let scale = if i == 0 { primary } else { secondary };
                let y = |v: f64| area.y + area.h * (1. - scale.at(v) as f32);
                let ink = palette[i % palette.len()];
                let mut previous = None;
                for (j, v) in series.values.iter().enumerate() {
                    let Some(v) = v else {
                        previous = None;
                        continue;
                    };
                    let py = y(*v);
                    if i == 0 {
                        let base = y(0.);
                        self.rect(
                            x(j) - step * 0.3,
                            py.min(base),
                            step * 0.6,
                            (py - base).abs().max(1.),
                            ink,
                        );
                    } else {
                        let pt = [x(j), py];
                        if let Some(last) = previous {
                            self.segment(last, pt, ink);
                        }
                        self.rect(pt[0] - 2., pt[1] - 2., 4., 4., ink);
                        previous = Some(pt);
                    }
                }
            }
            for fraction in [0., 0.5, 1.] {
                let yy = area.y + area.h * (1. - fraction as f32);
                let left = (primary.min + (primary.max - primary.min) * fraction) * primary.unit;
                let right =
                    (secondary.min + (secondary.max - secondary.min) * fraction) * secondary.unit;
                self.text(
                    &format!("{left:.3}"),
                    area.x,
                    yy.clamp(area.y, area.y + area.h - 12.),
                    10.,
                    area.w / 4.,
                    palette[0],
                );
                self.text(
                    &format!("{right:.3}"),
                    area.x + area.w * 0.82,
                    yy.clamp(area.y, area.y + area.h - 12.),
                    10.,
                    area.w * 0.18,
                    palette[1],
                );
            }
            self.text(
                "Primary: columns",
                area.x,
                area.y + area.h + 8.,
                12.,
                area.w / 2.,
                palette[0],
            );
            self.text(
                "Secondary: lines",
                area.x + area.w / 2.,
                area.y + area.h + 8.,
                12.,
                area.w / 2.,
                palette[1],
            );
            return;
        }
        let stack = if matches!(kind, 6 | 7) {
            let Some(stack) = data.stacked() else {
                self.centered("Stacked data unavailable", area, 15., 0x43665b);
                return;
            };
            let zero = ((0. - stack.min) / (stack.max - stack.min)) as f32;
            if kind == 6 {
                self.rect(area.x, area.y + area.h * (1. - zero), area.w, 1., 0x7c9187);
            } else {
                self.rect(area.x + area.w * zero, area.y, 1., area.h, 0x7c9187);
            }
            Some(stack)
        } else {
            None
        };
        let trends: Vec<_> = if kind == 9 {
            (0..data.series.len())
                .filter_map(|i| data.linear_trend(i))
                .collect()
        } else {
            Vec::new()
        };
        let scale = data
            .series
            .iter()
            .flat_map(|s| s.values.iter().flatten())
            .chain(trends.iter().flatten())
            .fold(1f64, |m, &v| m.max(v.abs()));
        let (mut lo, mut hi) = (0f64, 0f64);
        for &v in data
            .series
            .iter()
            .flat_map(|s| s.values.iter().flatten())
            .chain(trends.iter().flatten())
        {
            lo = lo.min(v / scale);
            hi = hi.max(v / scale);
        }
        let span = (hi - lo).max(f64::EPSILON);
        let yy = |v: f64| area.y + area.h - ((v / scale - lo) / span) as f32 * area.h;
        let xx = |v: f64| area.x + ((v / scale - lo) / span) as f32 * area.w;
        let xscale = data.x.iter().flatten().fold(1f64, |m, &v| m.max(v.abs()));
        let (mut xlo, mut xhi) = (f64::INFINITY, f64::NEG_INFINITY);
        for &v in data.x.iter().flatten() {
            xlo = xlo.min(v / xscale);
            xhi = xhi.max(v / xscale);
        }
        let category_x = |i: usize| area.x + (i as f32 + 0.5) * area.w / n as f32;
        let count = data.series.len().max(1) as f32;
        for (i, series) in data.series.iter().enumerate() {
            let ink = palette[i % palette.len()];
            let mut previous: Option<[f32; 2]> = None;
            for (j, value) in series.values.iter().enumerate() {
                let Some(v) = value else {
                    previous = None;
                    continue;
                };
                match kind {
                    6 | 7 => {
                        let stack = stack.as_ref().expect("stacked mode");
                        let Some((from, to)) = stack.segments[i][j] else {
                            continue;
                        };
                        if from == to {
                            continue;
                        }
                        let at =
                            |value: f64| ((value - stack.min) / (stack.max - stack.min)) as f32;
                        if kind == 6 {
                            let step = area.w / n as f32;
                            let (a, b) = (
                                area.y + area.h * (1. - at(from)),
                                area.y + area.h * (1. - at(to)),
                            );
                            self.rect(
                                category_x(j) - step * 0.4,
                                a.min(b),
                                step * 0.8,
                                (a - b).abs(),
                                ink,
                            );
                        } else {
                            let step = area.h / n as f32;
                            let (a, b) = (area.x + area.w * at(from), area.x + area.w * at(to));
                            self.rect(
                                a.min(b),
                                area.y + (j as f32 + 0.1) * step,
                                (a - b).abs(),
                                step * 0.8,
                                ink,
                            );
                        }
                    }
                    0 => {
                        let step = area.w / n as f32;
                        let width = step * 0.8 / count;
                        let x = category_x(j) - step * 0.4 + i as f32 * width;
                        let y = yy(*v);
                        let base = yy(0.);
                        self.rect(x, y.min(base), width.max(1.), (y - base).abs().max(1.), ink);
                    }
                    1 => {
                        let step = area.h / n as f32;
                        let height = step * 0.8 / count;
                        let y = area.y + (j as f32 + 0.1) * step + i as f32 * height;
                        let x = xx(*v);
                        let base = xx(0.);
                        self.rect(
                            x.min(base),
                            y,
                            (x - base).abs().max(1.),
                            height.max(1.),
                            ink,
                        );
                    }
                    _ => {
                        let x = if kind == 4 {
                            let Some(v) = data.x.get(j).copied().flatten() else {
                                continue;
                            };
                            area.x
                                + ((v / xscale - xlo) / (xhi - xlo).max(f64::EPSILON)) as f32
                                    * area.w
                        } else {
                            category_x(j)
                        };
                        let y = yy(*v);
                        let pt = [
                            x.clamp(area.x + 2., area.x + area.w - 2.),
                            y.clamp(area.y + 2., area.y + area.h - 2.),
                        ];
                        if let Some(last) = previous {
                            if kind == 5 {
                                let base = yy(0.);
                                // Two triangles per adjacent pair; missing values break the area.
                                let fill = ((ink & 0xfefefe) >> 1) + 0x7f7f7f;
                                if (last[1] - base) * (pt[1] - base) < 0. {
                                    let t = (base - last[1]) / (pt[1] - last[1]);
                                    let cross = [last[0] + (pt[0] - last[0]) * t, base];
                                    self.polygon([last, cross, [last[0], base]], fill);
                                    self.polygon([cross, pt, [pt[0], base]], fill);
                                } else {
                                    self.polygon([last, pt, [pt[0], base]], fill);
                                    self.polygon([last, [pt[0], base], [last[0], base]], fill);
                                }
                            }
                            if matches!(kind, 2 | 5 | 9 | 11) {
                                self.segment(last, pt, ink);
                            }
                        }
                        self.rect(pt[0] - 2., pt[1] - 2., 4., 4., ink);
                        previous = Some(pt);
                    }
                }
            }
            if kind == 9
                && let Some([a, b]) = data.linear_trend(i)
            {
                for j in (0..12).step_by(2) {
                    let f = j as f32 / 12.;
                    let g = (j + 1) as f32 / 12.;
                    let p = [
                        category_x(0) + (category_x(n - 1) - category_x(0)) * f,
                        yy(a) * (1. - f) + yy(b) * f,
                    ];
                    let q = [
                        category_x(0) + (category_x(n - 1) - category_x(0)) * g,
                        yy(a) * (1. - g) + yy(b) * g,
                    ];
                    self.segment(p, q, ink);
                }
            }
            if i < 6 {
                let x = area.x + i as f32 * area.w / 6.;
                self.rect(x, area.y + area.h + 8., 9., 9., ink);
                self.text(
                    &series.name,
                    x + 13.,
                    area.y + area.h + 6.,
                    12.,
                    area.w / 6. - 16.,
                    0x33584e,
                );
            }
        }
    }
    fn modal(&mut self, modal: &Modal, status: &str) {
        self.quad(
            Rect::new(0., 0., self.grid.width, self.grid.height),
            [-1.; 4],
            [0., 0.025, 0.018, 0.6],
        );
        let tools = matches!(modal, Modal::Tools(_));
        let r = dialog(self.grid, tools);
        self.rect(r.x + 4., r.y + 5., r.w, r.h, 0x142c26);
        self.rect(r.x, r.y, r.w, r.h, 0xf9fcfa);
        self.border(r, 1., 0x95c8b6);
        let (title, hint, field) = match modal {
            Modal::Address(t) => ("Go to cell", "Type an address such as XFD1048576.", Some(t)),
            Modal::ChartPreview(_) => unreachable!("chart preview has its own renderer"),
            Modal::Tools(t) => (
                "Worksheet tools",
                "Enter a command for the selected range.",
                Some(t),
            ),
            Modal::File { action, field, .. } => (
                action.title(),
                "Type a local path. JSON/XLSX preserve formulas; CSV exports values.",
                Some(field),
            ),
            Modal::SheetName { rename, field } => (
                if *rename {
                    "Rename worksheet"
                } else {
                    "Add worksheet"
                },
                "Enter a unique worksheet name.",
                Some(field),
            ),
            Modal::ConfirmDeleteSheet => (
                "Delete worksheet?",
                "References become #REF!; Undo restores them.",
                None,
            ),
            Modal::ConfirmNew => (
                "Create a blank workbook?",
                "Your unsaved edits will be discarded.",
                None,
            ),
            Modal::ConfirmQuit => (
                "Close Cellweave?",
                "Your unsaved edits will be discarded.",
                None,
            ),
        };
        self.text(title, r.x + 22., r.y + 22., 22., r.w - 44., 0x164f43);
        self.text(hint, r.x + 22., r.y + 59., 14., r.w - 44., 0x43665b);
        let field_y = if tools {
            for (label, _, x, y, w) in tool_presets(self.grid) {
                self.button(label, Rect::new(x, y, w, 29.), false);
            }
            197.
        } else {
            88.
        };
        if let Some(field) = field {
            self.field(
                field,
                Rect::new(r.x + 22., r.y + field_y, r.w - 44., 43.),
                16.,
            );
        }
        self.text(
            status,
            r.x + 22.,
            r.y + field_y + 57.,
            13.,
            r.w - 44.,
            0x9b5627,
        );
        self.button(
            "Cancel  Esc",
            Rect::new(r.x + r.w - 255., r.y + r.h - 49., 112., 31.),
            false,
        );
        self.button(
            "OK  Enter",
            Rect::new(r.x + r.w - 130., r.y + r.h - 49., 112., 31.),
            true,
        );
    }
}
pub fn toolbar() -> [(&'static str, f32, f32); 9] {
    [
        ("New", 10., 48.),
        ("Open", 62., 54.),
        ("Save", 120., 54.),
        ("CSV in", 178., 68.),
        ("CSV out", 250., 72.),
        ("Undo", 326., 55.),
        ("Redo", 385., 55.),
        ("XLSX in", 444., 84.),
        ("XLSX out", 532., 94.),
    ]
}
pub fn sheet_toolbar() -> [(&'static str, f32, f32); 9] {
    [
        ("<", 14., 38.),
        (">", 56., 38.),
        ("Add", 98., 52.),
        ("Rename", 154., 68.),
        ("Delete", 226., 62.),
        ("Move <", 292., 55.),
        ("Move >", 351., 55.),
        ("Tools…", 410., 76.),
        ("Charts", 490., 84.),
    ]
}
pub fn format_toolbar() -> [(&'static str, f32, f32); 10] {
    [
        ("Copy", 10., 48.),
        ("Cut", 62., 42.),
        ("Paste", 108., 52.),
        ("Paste rich", 164., 82.),
        ("Bold", 250., 46.),
        ("Unbold", 300., 62.),
        ("Currency", 366., 72.),
        ("Percent", 442., 68.),
        ("General", 514., 66.),
        ("Fill", 584., 44.),
    ]
}
/// Discoverable command presets; clicking fills the existing editable dialog
/// without executing a destructive command until explicit confirmation.
pub fn tool_presets(g: Grid) -> Vec<(&'static str, &'static str, f32, f32, f32)> {
    let r = dialog(g, true);
    let items = [
        ("Insert row", "insert-row"),
        ("Delete row", "delete-row"),
        ("Merge", "merge"),
        ("Width", "width 160"),
        ("Sort A–Z", "sort asc"),
        ("Filter", "filter "),
        ("Find", "find "),
        ("Replace", "replace old | new"),
        ("Freeze", "freeze"),
        ("List", "list Yes | No"),
        ("Conditional", "condition gt 10 | ff0000"),
        ("Chart", "chart column Title"),
    ];
    let width = (r.w - 44. - 3. * 6.) / 4.;
    items
        .into_iter()
        .enumerate()
        .map(|(i, (label, command))| {
            (
                label,
                command,
                r.x + 22. + (i % 4) as f32 * (width + 6.),
                r.y + 84. + (i / 4) as f32 * 35.,
                width,
            )
        })
        .collect()
}
fn dialog(g: Grid, tools: bool) -> Rect {
    let width = if tools { 760. } else { 600. };
    let w = (g.width - 44.).clamp(300., width);
    let h = if tools { 350. } else { 230. };
    Rect::new((g.width - w) / 2., (g.height - h) / 2., w, h)
}
pub fn modal_button(g: Grid, x: f32, y: f32, tools: bool) -> Option<bool> {
    let r = dialog(g, tools);
    if y < r.y + r.h - 49. || y > r.y + r.h - 18. {
        return None;
    }
    if x >= r.x + r.w - 255. && x < r.x + r.w - 143. {
        Some(false)
    } else if x >= r.x + r.w - 130. && x < r.x + r.w - 18. {
        Some(true)
    } else {
        None
    }
}
pub struct Renderer {
    pub device: Device,
    pub queue: Queue,
    atlas: Atlas,
    vertices: Vec<Vertex>,
    buffer: Buffer,
    capacity: u64,
    pipeline: RenderPipeline,
    bind: BindGroup,
}
impl Renderer {
    pub fn new(device: Device, queue: Queue, format: TextureFormat) -> Result<Self, String> {
        let atlas = Atlas::new(&device)?;
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("Cellweave glyph bind layout"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let texture_view = atlas.texture.create_view(&TextureViewDescriptor::default());
        let sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Nearest,
            min_filter: FilterMode::Nearest,
            ..Default::default()
        });
        let bind = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&texture_view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&sampler),
                },
            ],
        });
        let pl = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Cellweave native UI"),
            source: ShaderSource::Wgsl(include_str!("draw.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: None,
            layout: Some(&pl),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: 32,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &vertex_attr_array![0=>Float32x2,1=>Float32x2,2=>Float32x4],
                })],
            },
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let capacity = 128 * 1024;
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("UI vertices"),
            size: capacity,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Ok(Self {
            device,
            queue,
            atlas,
            vertices: Vec::new(),
            buffer,
            capacity,
            pipeline,
            bind,
        })
    }
    pub fn draw(&mut self, view: &TextureView, grid: Grid, scale: f32, editor: &mut Editor) {
        self.atlas.begin();
        self.vertices.clear();
        Draw {
            vertices: &mut self.vertices,
            atlas: &mut self.atlas,
            queue: &self.queue,
            grid,
            scale,
        }
        .draw(editor);
        let bytes = bytemuck::cast_slice(&self.vertices);
        if bytes.len() as u64 > self.capacity {
            self.capacity = (bytes.len() as u64).next_power_of_two();
            self.buffer = self.device.create_buffer(&BufferDescriptor {
                label: Some("UI vertices"),
                size: self.capacity,
                usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        self.queue.write_buffer(&self.buffer, 0, bytes);
        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(wgpu::Color::WHITE),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.buffer.slice(..));
            pass.draw(0..self.vertices.len() as u32, 0..1);
        }
        self.queue.submit([encoder.finish()]);
    }
}

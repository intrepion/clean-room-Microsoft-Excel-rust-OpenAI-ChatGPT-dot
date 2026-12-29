mod accessibility;
mod render;
use cellweave_core::{Address, Axis, CellRange};
use cellweave_desktop::{CELL_H, CELL_W, Editor, FileAction, Grid, Modal, Position, TextField};
use render::Renderer;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use wgpu::*;
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::{Key, ModifiersState, NamedKey},
    window::{Window, WindowId},
};

const MAX_FIELD_PASTE: usize = 16_384;

/// System text carries no trustworthy provenance. Even byte-identical text
/// must not consume a pending rich cut. Only explicit Paste rich moves cells.
fn paste_system_text(editor: &mut Editor, text: Option<&str>, grid: Grid) {
    if let Some(text) = text {
        editor.paste_text(text, grid);
    } else {
        editor.status =
            "System clipboard has no text; use Paste rich for the internal snapshot".into();
    }
}

#[cfg(test)]
mod clipboard_provenance_tests {
    use super::*;
    #[test]
    fn equal_external_text_is_not_a_pending_cut() {
        let g = Grid::new(1000., 700.);
        let mut e = Editor::default();
        let source = Position::default();
        let target = Position { row: 0, col: 1 };
        e.set_cell(source, "10").unwrap();
        e.copy_selection(true);
        e.select(target, g);
        paste_system_text(&mut e, Some("10"), g);
        assert_eq!(e.sheet().input(source.address()), "10");
        assert_eq!(e.sheet().input(target.address()), "10");
        e.undo(g);
        assert_eq!(e.sheet().input(source.address()), "10");
        assert_eq!(e.sheet().input(target.address()), "");
    }
    #[test]
    fn unavailable_system_text_never_moves_and_explicit_rich_paste_does() {
        let g = Grid::new(1000., 700.);
        let mut e = Editor::default();
        let source = Position::default();
        let target = Position { row: 0, col: 1 };
        e.set_cell(source, "10").unwrap();
        e.copy_selection(true);
        e.select(target, g);
        paste_system_text(&mut e, None, g);
        assert_eq!(e.sheet().input(source.address()), "10");
        assert_eq!(e.sheet().input(target.address()), "");
        e.paste_selection(g);
        assert_eq!(e.sheet().input(source.address()), "");
        assert_eq!(e.sheet().input(target.address()), "10");
        e.undo(g);
        assert_eq!(e.sheet().input(source.address()), "10");
        assert_eq!(e.sheet().input(target.address()), "");
    }
}
struct WindowGpu {
    window: Arc<Window>,
    instance: Instance,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    renderer: Renderer,
    accessibility: accesskit_winit::Adapter,
}
impl WindowGpu {
    fn new(
        events: &ActiveEventLoop,
        proxy: EventLoopProxy<accesskit_winit::Event>,
    ) -> Result<Self, String> {
        let window = Arc::new(
            events
                .create_window(
                    Window::default_attributes()
                        .with_title("Cellweave")
                        .with_visible(false)
                        .with_inner_size(LogicalSize::new(1180., 760.))
                        .with_min_inner_size(LogicalSize::new(650., 400.)),
                )
                .map_err(|e| e.to_string())?,
        );
        let instance = Instance::new(InstanceDescriptor::new_with_display_handle_from_env(
            Box::new(events.owned_display_handle()),
        ));
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
            compatible_surface: Some(&surface),
            power_preference: PowerPreference::LowPower,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|e| e.to_string())?;
        let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
            label: Some("Cellweave"),
            required_limits: Limits::downlevel_defaults(),
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("No display surface config")?;
        config.present_mode = PresentMode::Fifo;
        surface.configure(&device, &config);
        let renderer = Renderer::new(device, queue, config.format)?;
        eprintln!(
            "Cellweave GPU: {} {:?}",
            adapter.get_info().name,
            adapter.get_info().backend
        );
        let accessibility = accesskit_winit::Adapter::with_event_loop_proxy(events, &window, proxy);
        window.set_visible(true);
        Ok(Self {
            window,
            instance,
            surface,
            config,
            renderer,
            accessibility,
        })
    }
    fn grid(&self) -> Grid {
        let size = self
            .window
            .inner_size()
            .to_logical::<f32>(self.window.scale_factor());
        Grid::new(size.width.max(1.), size.height.max(1.))
    }
    fn configure(&mut self) {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.renderer.device, &self.config);
    }
    fn draw(&mut self, editor: &mut Editor) -> Result<bool, String> {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(false);
        }
        let frame = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(frame) | CurrentSurfaceTexture::Suboptimal(frame) => {
                frame
            }
            CurrentSurfaceTexture::Timeout => {
                self.window.request_redraw();
                return Ok(false);
            }
            CurrentSurfaceTexture::Occluded => return Ok(false),
            CurrentSurfaceTexture::Outdated => {
                self.configure();
                self.window.request_redraw();
                return Ok(false);
            }
            CurrentSurfaceTexture::Lost => {
                self.surface = self
                    .instance
                    .create_surface(self.window.clone())
                    .map_err(|e| e.to_string())?;
                self.configure();
                self.window.request_redraw();
                return Ok(false);
            }
            CurrentSurfaceTexture::Validation => return Err("Surface validation failed".into()),
        };
        self.renderer.draw(
            &frame.texture.create_view(&TextureViewDescriptor::default()),
            self.grid(),
            self.window.scale_factor() as f32,
            editor,
        );
        self.renderer.queue.present(frame);
        Ok(true)
    }
}
#[derive(Clone, Copy)]
enum Drag {
    Select,
    Fill(CellRange),
    Resize { column: u32, start: f32, width: f32 },
}
struct App {
    editor: Editor,
    gpu: Option<WindowGpu>,
    pointer: (f32, f32),
    modifiers: ModifiersState,
    click: Option<(Position, Instant)>,
    drag: Option<Drag>,
    error: Option<String>,
    window_smoke: bool,
    proxy: EventLoopProxy<accesskit_winit::Event>,
    clipboard: Option<arboard::Clipboard>,
}
impl App {
    fn new(
        editor: Editor,
        window_smoke: bool,
        proxy: EventLoopProxy<accesskit_winit::Event>,
    ) -> Self {
        Self {
            editor,
            gpu: None,
            pointer: (0., 0.),
            modifiers: ModifiersState::empty(),
            click: None,
            drag: None,
            error: None,
            window_smoke,
            proxy,
            clipboard: None,
        }
    }
    fn system_clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        self.clipboard.as_mut()
    }
    fn copy(&mut self, cut: bool) {
        if !self.accept_edit() {
            return;
        }
        self.editor.copy_selection(cut);
        match self.editor.selection_text() {
            Ok(text) => {
                if self
                    .system_clipboard()
                    .is_some_and(|clip| clip.set_text(text).is_ok())
                {
                    self.editor.status = if cut {
                        "Cut staged; Paste rich moves cells"
                    } else {
                        "Copied to system clipboard"
                    }
                    .into();
                } else {
                    self.editor.status = "System clipboard unavailable; use Paste rich".into();
                }
            }
            Err(error) => self.editor.status = error,
        }
    }
    fn paste(&mut self, grid: Grid) {
        let external = self
            .system_clipboard()
            .and_then(|clip| clip.get_text().ok());
        paste_system_text(&mut self.editor, external.as_deref(), grid);
    }
    fn ribbon(&mut self, index: usize, grid: Grid) {
        if !self.accept_edit() {
            return;
        }
        match index {
            0 => self.copy(false),
            1 => self.copy(true),
            2 => self.paste(grid),
            3 => self.editor.paste_selection(grid),
            4 => self.editor.format_selection(8, 1),
            5 => self.editor.format_selection(9, 1),
            6 => self.editor.format_selection(6, 2),
            7 => self.editor.format_selection(6, 3),
            8 => self.editor.format_selection(6, 0),
            9 => self.editor.format_selection(4, 0xd6e9e3),
            _ => {}
        }
    }
    fn grid(&self) -> Grid {
        self.gpu
            .as_ref()
            .map_or_else(|| Grid::new(1180., 760.), WindowGpu::grid)
    }
    fn redraw(&self) {
        if let Some(gpu) = &self.gpu {
            gpu.window.set_ime_allowed(
                self.editor.editing.is_some()
                    || matches!(
                        self.editor.modal,
                        Some(
                            Modal::Address(_)
                                | Modal::Tools(_)
                                | Modal::File { .. }
                                | Modal::SheetName { .. }
                        )
                    ),
            );
            gpu.window.request_redraw();
        }
    }
    fn accept_edit(&mut self) -> bool {
        self.editor.commit_edit()
    }
    fn file(&mut self, action: FileAction) {
        if self.accept_edit() {
            self.editor.request_file(action);
        }
    }
    fn click(&mut self, events: &ActiveEventLoop) {
        let (x, y) = self.pointer;
        let g = self.grid();
        if self.editor.modal.is_some() {
            if let Some(Modal::Tools(field)) = &mut self.editor.modal {
                for (_, command, left, top, width) in render::tool_presets(g) {
                    if (left..left + width).contains(&x) && (top..top + 29.).contains(&y) {
                        *field = TextField::new(command, MAX_FIELD_PASTE, false);
                        return;
                    }
                }
            }
            match render::modal_button(
                g,
                x,
                y,
                matches!(
                    self.editor.modal,
                    Some(Modal::Tools(_) | Modal::ChartPreview(_))
                ),
            ) {
                Some(true) => {
                    if self.editor.submit_modal(g) {
                        events.exit();
                    }
                }
                Some(false) => {
                    self.editor.modal = None;
                    self.editor.status = "Canceled".into();
                }
                _ => {}
            }
            return;
        }
        if (184.0..222.0).contains(&y) {
            for (index, (_, left, width)) in render::format_toolbar().into_iter().enumerate() {
                if x >= left && x < left + width {
                    self.ribbon(index, g);
                    return;
                }
            }
        }
        if (142.0..176.0).contains(&y) {
            for (index, (_, left, width)) in render::sheet_toolbar().into_iter().enumerate() {
                if x >= left && x < left + width {
                    if !self.accept_edit() {
                        return;
                    }
                    match index {
                        0 => self.editor.step_sheet(-1),
                        1 => self.editor.step_sheet(1),
                        2 => self.editor.request_sheet_name(false),
                        3 => self.editor.request_sheet_name(true),
                        4 => self.editor.request_delete_sheet(),
                        5 => self.editor.move_sheet(-1),
                        6 => self.editor.move_sheet(1),
                        7 => self.editor.open_tools(""),
                        8 => self.editor.open_charts(),
                        _ => {}
                    }
                    return;
                }
            }
        }
        if (54.0..84.0).contains(&y) {
            for (i, (_, left, w)) in render::toolbar().into_iter().enumerate() {
                if x >= left && x < left + w {
                    if !self.accept_edit() {
                        return;
                    }
                    match i {
                        0 => self.editor.request_new(),
                        1 => self.file(FileAction::Open),
                        2 => self.file(FileAction::Save),
                        3 => self.file(FileAction::ImportCsv),
                        4 => self.file(FileAction::ExportCsv),
                        5 => self.editor.undo(g),
                        6 => self.editor.redo(g),
                        7 => self.file(FileAction::ImportXlsx),
                        8 => self.file(FileAction::ExportXlsx),
                        _ => {}
                    }
                    return;
                }
            }
        } else if (102.0..134.0).contains(&y) {
            if x < 109. {
                if self.accept_edit() {
                    self.editor.open_address();
                }
            } else if x > 144. && self.editor.editing.is_none() {
                self.editor.start_edit(false);
            }
            return;
        }
        let layout = self.editor.layout(g);
        if (cellweave_desktop::TOP..cellweave_desktop::TOP + cellweave_desktop::HEADER_H)
            .contains(&y)
        {
            if let Some(slot) = layout
                .columns
                .iter()
                .find(|s| (x - s.start - s.size).abs() <= 5.)
                && self.accept_edit()
            {
                self.drag = Some(Drag::Resize {
                    column: slot.index,
                    start: x,
                    width: slot.size,
                });
            }
            return;
        }
        let selection = self.editor.selection();
        if let Some((sx, sy, sw, sh)) = layout.rect(selection)
            && layout
                .cell_rect(Position {
                    row: selection.last().row(),
                    col: selection.last().col(),
                })
                .is_some()
            && (sx + sw - 7. ..=sx + sw + 2.).contains(&x)
            && (sy + sh - 7. ..=sy + sh + 2.).contains(&y)
            && self.accept_edit()
        {
            self.drag = Some(Drag::Fill(selection));
            return;
        }
        if let Some(p) = layout.hit(x, y)
            && self.accept_edit()
        {
            let now = Instant::now();
            let double = self.click.is_some_and(|(old, t)| {
                old == p && now.duration_since(t) < Duration::from_millis(400)
            });
            if self.modifiers.shift_key() {
                self.editor.extend(p, g);
            } else {
                self.editor.select(p, g);
            }
            self.click = Some((p, now));
            if double && !self.modifiers.shift_key() {
                self.editor.start_edit(false);
                self.click = None;
            } else {
                self.drag = Some(Drag::Select);
            }
        }
    }
    fn finish_drag(&mut self) {
        let g = self.grid();
        let (x, y) = self.pointer;
        match self.drag.take() {
            Some(Drag::Resize {
                column,
                start,
                width,
            }) => {
                let size = (width + x - start).round().clamp(40., 800.) as u16;
                self.editor.resize_selected_column(column, size);
            }
            Some(Drag::Fill(source)) => {
                if let Some(p) = self.editor.layout(g).hit(x, y) {
                    let a = p.address();
                    let dest = CellRange::new(
                        Address::new(
                            source.first().row().min(a.row()),
                            source.first().col().min(a.col()),
                        )
                        .unwrap(),
                        Address::new(
                            source.last().row().max(a.row()),
                            source.last().col().max(a.col()),
                        )
                        .unwrap(),
                    );
                    self.editor.fill(source, dest, g);
                }
            }
            _ => {}
        }
    }
    fn field_key(&mut self, key: &Key, ctrl: bool, shift: bool, text: Option<&str>) -> bool {
        if ctrl && matches!(key, Key::Character(s) if s.eq_ignore_ascii_case("v")) {
            let text = self
                .system_clipboard()
                .and_then(|clip| clip.get_text().ok());
            if let (Some(text), Some(field)) = (text, self.editor.field())
                && text.len() <= MAX_FIELD_PASTE
            {
                field.insert(&text);
            }
            if let Some(Modal::File { confirmed, .. }) = &mut self.editor.modal {
                *confirmed = false;
            }
            return true;
        }
        if ctrl
            && matches!(key, Key::Character(s) if s.eq_ignore_ascii_case("c") || s.eq_ignore_ascii_case("x"))
        {
            let cut = matches!(key, Key::Character(s) if s.eq_ignore_ascii_case("x"));
            let Some(field) = self.editor.field() else {
                return false;
            };
            if field.all {
                let text = field.text.clone();
                if self
                    .system_clipboard()
                    .is_some_and(|clip| clip.set_text(text).is_ok())
                    && cut
                {
                    if let Some(field) = self.editor.field() {
                        field.delete();
                    }
                    if let Some(Modal::File { confirmed, .. }) = &mut self.editor.modal {
                        *confirmed = false;
                    }
                }
            }
            return true;
        }
        let Some(field) = self.editor.field() else {
            return false;
        };
        match key {
            Key::Named(NamedKey::ArrowLeft) => field.left(),
            Key::Named(NamedKey::ArrowRight) => field.right(),
            Key::Named(NamedKey::Home) => field.home(),
            Key::Named(NamedKey::End) => field.end(),
            Key::Named(NamedKey::Backspace) => field.backspace(),
            Key::Named(NamedKey::Delete) => field.delete(),
            Key::Character(s) if ctrl && s.eq_ignore_ascii_case("a") => field.all = true,
            Key::Named(NamedKey::Enter) if shift => field.insert("\n"),
            _ if !ctrl && text.is_some_and(|s| s.chars().any(|c| !c.is_control())) => {
                field.insert(text.unwrap())
            }
            _ => return false,
        }
        // Changing the path invalidates a previously displayed overwrite confirmation.
        if let Some(Modal::File { confirmed, .. }) = &mut self.editor.modal {
            *confirmed = false;
        }
        true
    }
    fn key(&mut self, key: &Key, text: Option<&str>, events: &ActiveEventLoop) {
        let g = self.grid();
        let ctrl = self.modifiers.control_key() || self.modifiers.super_key();
        let shift = self.modifiers.shift_key();
        if self.editor.modal.is_some() {
            if *key == Key::Named(NamedKey::Escape) {
                self.editor.modal = None;
                self.editor.status = "Canceled".into();
            } else if *key == Key::Named(NamedKey::Enter) {
                if self.editor.submit_modal(g) {
                    events.exit();
                }
            } else {
                self.field_key(key, ctrl, shift, text);
            }
            return;
        }
        if self.editor.editing.is_some() {
            if *key == Key::Named(NamedKey::Escape) {
                self.editor.cancel_edit();
                return;
            }
            if !shift && *key == Key::Named(NamedKey::Enter) {
                if self.accept_edit() {
                    self.editor.navigate(1, 0, g);
                }
                return;
            }
            if *key == Key::Named(NamedKey::Tab) {
                if self.accept_edit() {
                    self.editor.navigate(0, if shift { -1 } else { 1 }, g);
                }
                return;
            }
            if self.field_key(key, ctrl, shift, text) {
                return;
            }
            if !(ctrl
                && matches!(key,Key::Character(s) if ["s","o","n","i","e","g"].contains(&s.to_ascii_lowercase().as_str())))
            {
                return;
            }
        }
        if ctrl {
            match key {
                Key::Character(s) => match s.to_ascii_lowercase().as_str() {
                    "n" if self.accept_edit() => self.editor.request_new(),
                    "o" => self.file(FileAction::Open),
                    "s" if shift && self.accept_edit() => {
                        self.editor.modal = Some(Modal::File {
                            action: FileAction::Save,
                            field: TextField::new("workbook.cellweave.json", 4096, true),
                            confirmed: false,
                        })
                    }
                    "s" => self.file(FileAction::Save),
                    "i" if shift => self.file(FileAction::ImportXlsx),
                    "e" if shift => self.file(FileAction::ExportXlsx),
                    "i" => self.file(FileAction::ImportCsv),
                    "e" => self.file(FileAction::ExportCsv),
                    "z" if shift => self.editor.redo(g),
                    "z" => self.editor.undo(g),
                    "y" => self.editor.redo(g),
                    "g" if self.accept_edit() => self.editor.open_address(),
                    "f" if shift && self.accept_edit() => self.editor.open_tools(""),
                    "f" if self.accept_edit() => self.editor.open_tools("find "),
                    "q" if self.editor.request_quit() => events.exit(),
                    "c" => self.copy(false),
                    "x" => self.copy(true),
                    "v" if self.modifiers.alt_key() => self.editor.paste_selection(g),
                    "v" => self.paste(g),
                    "d" => self.editor.fill_direction(Axis::Row, g),
                    "r" => self.editor.fill_direction(Axis::Column, g),
                    "b" => {
                        let flag = self
                            .editor
                            .sheet()
                            .style(self.editor.selected.address())
                            .words()[0]
                            & 1;
                        self.editor
                            .format_selection(if flag == 0 { 8 } else { 9 }, 1);
                    }
                    "u" => {
                        let flag = self
                            .editor
                            .sheet()
                            .style(self.editor.selected.address())
                            .words()[0]
                            & 4;
                        self.editor
                            .format_selection(if flag == 0 { 8 } else { 9 }, 4);
                    }
                    _ => {}
                },
                Key::Named(NamedKey::PageUp) => self.editor.step_sheet(-1),
                Key::Named(NamedKey::PageDown) => self.editor.step_sheet(1),
                Key::Named(NamedKey::Home) => self.editor.select(Position::default(), g),
                Key::Named(NamedKey::End) => {
                    let mut max = Position::default();
                    for (a, _) in self.editor.sheet().cells() {
                        if let Some(p) = Position::parse(&a.to_string()) {
                            max.row = max.row.max(p.row);
                            max.col = max.col.max(p.col);
                        }
                    }
                    self.editor.select(max, g);
                }
                _ => {}
            }
            return;
        }
        match key {
            Key::Named(NamedKey::ArrowUp) if shift => self.editor.extend_by(-1, 0, g),
            Key::Named(NamedKey::ArrowDown) if shift => self.editor.extend_by(1, 0, g),
            Key::Named(NamedKey::ArrowLeft) if shift => self.editor.extend_by(0, -1, g),
            Key::Named(NamedKey::ArrowRight) if shift => self.editor.extend_by(0, 1, g),
            Key::Named(NamedKey::ArrowUp) => self.editor.navigate(-1, 0, g),
            Key::Named(NamedKey::ArrowDown) => self.editor.navigate(1, 0, g),
            Key::Named(NamedKey::ArrowLeft) => self.editor.navigate(0, -1, g),
            Key::Named(NamedKey::ArrowRight) => self.editor.navigate(0, 1, g),
            Key::Named(NamedKey::Tab) => self.editor.navigate(0, if shift { -1 } else { 1 }, g),
            Key::Named(NamedKey::PageUp) => self.editor.navigate(-(g.rows as i32), 0, g),
            Key::Named(NamedKey::PageDown) => self.editor.navigate(g.rows as i32, 0, g),
            Key::Named(NamedKey::Home) => self.editor.select(
                Position {
                    row: self.editor.selected.row,
                    col: 0,
                },
                g,
            ),
            Key::Named(NamedKey::F5) => self.editor.open_address(),
            Key::Named(NamedKey::F2 | NamedKey::Enter) => self.editor.start_edit(false),
            Key::Named(NamedKey::Backspace | NamedKey::Delete) => self.editor.clear_selection(),
            _ => {
                if let Some(text) = text.filter(|s| s.chars().any(|c| !c.is_control())) {
                    self.editor.start_edit(true);
                    if let Some(field) = self.editor.field() {
                        field.insert(text);
                    }
                }
            }
        }
    }
    fn fail(&mut self, events: &ActiveEventLoop, e: String) {
        self.error = Some(e);
        events.exit();
    }
}
impl ApplicationHandler<accesskit_winit::Event> for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.gpu.is_none() {
            match WindowGpu::new(events, self.proxy.clone()) {
                Ok(gpu) => {
                    self.gpu = Some(gpu);
                    self.redraw();
                }
                Err(e) => self.fail(events, e),
            }
        }
    }
    fn user_event(&mut self, events: &ActiveEventLoop, event: accesskit_winit::Event) {
        use accesskit::{Action, ActionData};
        if self
            .gpu
            .as_ref()
            .is_none_or(|g| g.window.id() != event.window_id)
        {
            return;
        }
        match event.window_event {
            accesskit_winit::WindowEvent::InitialTreeRequested => self.redraw(),
            accesskit_winit::WindowEvent::AccessibilityDeactivated => {}
            accesskit_winit::WindowEvent::ActionRequested(request) => {
                let grid = self.grid();
                if self.editor.modal.is_some() {
                    match (request.target_node, request.action) {
                        (accessibility::ACCEPT, Action::Click) => {
                            if self.editor.submit_modal(grid) {
                                events.exit();
                            }
                        }
                        (accessibility::CANCEL, Action::Click) => {
                            self.editor.modal = None;
                            self.editor.status = "Canceled".into();
                        }
                        (accessibility::FIELD, Action::SetValue) => {
                            if let (Some(ActionData::Value(value)), Some(field)) =
                                (request.data, self.editor.field())
                            {
                                field.all = true;
                                field.insert(&value);
                                if let Some(Modal::File { confirmed, .. }) = &mut self.editor.modal
                                {
                                    *confirmed = false;
                                }
                            }
                        }
                        (id, Action::Click) if id.0 >= accessibility::PRESET_BASE => {
                            if matches!(self.editor.modal, Some(Modal::Tools(_)))
                                && let Some((_, command, _, _, _)) = render::tool_presets(grid)
                                    .get((id.0 - accessibility::PRESET_BASE) as usize)
                                && let Some(field) = self.editor.field()
                            {
                                *field = TextField::new(command, MAX_FIELD_PASTE, false);
                            }
                        }
                        _ => {}
                    }
                } else if request.target_node == accessibility::FIELD {
                    if request.action == Action::Focus && self.editor.editing.is_none() {
                        self.editor.start_edit(false);
                    }
                    if request.action == Action::SetValue {
                        if self.editor.editing.is_none() {
                            self.editor.start_edit(true);
                        }
                        if let (Some(ActionData::Value(value)), Some(field)) =
                            (request.data, self.editor.field())
                        {
                            field.all = true;
                            field.insert(&value);
                        }
                    }
                } else if let Some(pos) = accessibility::cell_position(request.target_node) {
                    if self.accept_edit() {
                        self.editor.select(pos, grid);
                        if request.action == Action::SetValue
                            && let Some(ActionData::Value(value)) = request.data
                            && let Err(error) = self.editor.set_cell(pos, &value)
                        {
                            self.editor.status = error;
                        }
                    }
                } else if request.action == Action::Click
                    && let Some((_, _, x, y, w)) = accessibility::toolbar()
                        .into_iter()
                        .find(|entry| entry.0 == request.target_node)
                {
                    self.pointer = (x + w / 2., y + 15.);
                    self.click(events);
                }
                self.redraw();
            }
        }
    }
    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self.gpu.as_ref().is_none_or(|g| g.window.id() != id) {
            return;
        }
        let gpu = self.gpu.as_mut().unwrap();
        gpu.accessibility.process_event(&gpu.window, &event);
        match event {
            WindowEvent::CloseRequested => {
                if self.editor.request_quit() {
                    events.exit();
                } else {
                    self.redraw();
                }
            }
            WindowEvent::Focused(false) => {
                self.click = None;
                self.drag = None;
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.gpu.as_mut().unwrap().configure();
                let g = self.grid();
                self.editor.ensure_visible(g);
                self.redraw();
            }
            WindowEvent::Occluded(false) => self.redraw(),
            WindowEvent::CursorMoved { position, .. } => {
                let p =
                    position.to_logical::<f32>(self.gpu.as_ref().unwrap().window.scale_factor());
                self.pointer = (p.x, p.y);
                if matches!(self.drag, Some(Drag::Select)) {
                    let g = self.grid();
                    if let Some(p) = self.editor.layout(g).hit(p.x, p.y) {
                        self.editor.extend(p, g);
                        self.redraw();
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                self.click(events);
                self.redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                self.finish_drag();
                self.redraw();
            }
            WindowEvent::MouseWheel { delta, .. } if self.editor.modal.is_none() => {
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x, y),
                    MouseScrollDelta::PixelDelta(p) => {
                        let p =
                            p.to_logical::<f32>(self.gpu.as_ref().unwrap().window.scale_factor());
                        (p.x / CELL_W, p.y / CELL_H)
                    }
                };
                let steps = |v: f32| {
                    if v.abs() < 0.1 {
                        0
                    } else {
                        (v.abs().ceil() as i32).min(32) * if v < 0. { 1 } else { -1 }
                    }
                };
                let g = self.grid();
                if self.modifiers.shift_key() {
                    self.editor.scroll(0, steps(x + y), g);
                } else {
                    self.editor.scroll(steps(y), steps(x), g);
                }
                self.redraw();
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.key(&event.logical_key, event.text.as_deref(), events);
                self.redraw();
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                if self.editor.field().is_none() && self.editor.modal.is_none() {
                    self.editor.start_edit(true);
                }
                if let Some(field) = self.editor.field() {
                    field.insert(&text);
                }
                if let Some(Modal::File { confirmed, .. }) = &mut self.editor.modal {
                    *confirmed = false;
                }
                self.redraw();
            }
            WindowEvent::RedrawRequested => {
                let gpu = self.gpu.as_mut().unwrap();
                let grid = gpu.grid();
                let scale = gpu.window.scale_factor();
                gpu.accessibility
                    .update_if_active(|| accessibility::tree(&mut self.editor, grid, scale));
                match self.gpu.as_mut().unwrap().draw(&mut self.editor) {
                    Ok(true) if self.window_smoke => {
                        println!("CELLWEAVE WINDOW SMOKE PASS");
                        events.exit();
                    }
                    Ok(_) => {}
                    Err(e) => self.fail(events, e),
                }
            }
            _ => {}
        }
    }
}
fn digest(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    })
}
struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Result<Self, String> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("cellweave-smoke-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&path).map_err(|e| e.to_string())?;
        Ok(Self(path))
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn smoke() -> Result<(), String> {
    let mut e = Editor::default();
    let g = Grid::new(1180., 760.);
    let a = Position { row: 0, col: 0 };
    let b = Position { row: 0, col: 1 };
    e.set_cell(a, "7")?;
    e.select(b, g);
    e.start_edit(true);
    e.editing.as_mut().unwrap().insert("=A1*3");
    if !e.commit_edit() || e.cached_value(b).to_string() != "21" {
        return Err("Formula editing failed".into());
    }
    e.set_cell(a, "9")?;
    if e.cached_value(b).to_string() != "27" {
        return Err("Dependency refresh failed".into());
    }
    e.undo(g);
    if e.cached_value(b).to_string() != "21" {
        return Err("Undo failed".into());
    }
    e.redo(g);
    if e.cached_value(b).to_string() != "27" {
        return Err("Redo failed".into());
    }
    let dir = TempDir::new()?;
    let workbook = dir.0.join("fixture.json");
    let csv = dir.0.join("fixture.csv");
    e.save_path(&workbook, FileAction::Save, false)?;
    e.save_path(&csv, FileAction::ExportCsv, false)?;
    let expected = std::fs::read(&workbook).map_err(|e| e.to_string())?;
    let mut other = Editor::default();
    other.load_path(&workbook, FileAction::Open)?;
    if other.sheet().input(b.address()) != "=A1*3" || other.cached_value(b).to_string() != "27" {
        return Err("Workbook roundtrip failed".into());
    }
    let invalid = dir.0.join("bad.json");
    std::fs::write(&invalid, "{bad").map_err(|e| e.to_string())?;
    if other.load_path(&invalid, FileAction::Open).is_ok()
        || other.sheet().input(b.address()) != "=A1*3"
    {
        return Err("Import was not transactional".into());
    }
    other.load_path(&csv, FileAction::ImportCsv)?;
    if other.sheet().input(b.address()) != "27" {
        return Err("CSV values roundtrip failed".into());
    }
    let original = e.active;
    let data = e
        .book
        .add_sheet("Quarter data")
        .map_err(|e| e.to_string())?;
    e.select_sheet(data);
    e.set_cell(a, "9")?;
    e.select_sheet(original);
    e.set_cell(b, "='Quarter data'!A1*3")?;
    if e.cached_value(b).to_string() != "27" {
        return Err("Cross-sheet formula failed".into());
    }
    e.select_sheet(data);
    e.set_cell(a, "11")?;
    e.select_sheet(original);
    if e.cached_value(b).to_string() != "33" {
        return Err("Cross-sheet recalculation failed".into());
    }
    e.undo(g);
    e.select_sheet(original);
    if e.cached_value(b).to_string() != "27" {
        return Err("Cross-sheet undo failed".into());
    }
    e.redo(g);
    e.select_sheet(original);
    if e.cached_value(b).to_string() != "33" {
        return Err("Cross-sheet redo failed".into());
    }
    let multi = dir.0.join("multi.json");
    e.save_path(&multi, FileAction::Save, false)?;
    other.load_path(&multi, FileAction::Open)?;
    if other.book.sheets().count() != 2
        || other.cached_value(b).to_string() != "33"
        || other.sheet().input(b.address()) != "='Quarter data'!A1*3"
    {
        return Err("Multi-sheet workbook roundtrip failed".into());
    }
    println!(
        "CELLWEAVE SMOKE PASS digest={:016x} formula=27 cells=2 multi_sheet=33",
        digest(&expected)
    );
    Ok(())
}
fn render_smoke() -> Result<(), String> {
    let instance = Instance::new(InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
        compatible_surface: None,
        power_preference: PowerPreference::LowPower,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .map_err(|e| e.to_string())?;
    let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
        required_limits: Limits::downlevel_defaults(),
        ..Default::default()
    }))
    .map_err(|e| e.to_string())?;
    let format = TextureFormat::Rgba8UnormSrgb;
    let mut renderer = Renderer::new(device, queue, format)?;
    let width = 1024;
    let height = 640;
    let texture = renderer.device.create_texture(&TextureDescriptor {
        label: None,
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        texture_binding_view_dimension: None,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let output = renderer.device.create_buffer(&BufferDescriptor {
        label: None,
        size: u64::from(width * height * 4),
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let g = Grid::new(width as f32, height as f32);
    let mut editor = Editor::example();
    fn read(
        renderer: &mut Renderer,
        texture: &Texture,
        output: &Buffer,
        g: Grid,
        e: &mut Editor,
    ) -> Result<(u64, usize, u64), String> {
        let width = g.width as u32;
        let height = g.height as u32;
        renderer.draw(
            &texture.create_view(&TextureViewDescriptor::default()),
            g,
            1.,
            e,
        );
        let mut encoder = renderer
            .device
            .create_command_encoder(&CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
            },
            TexelCopyBufferInfo {
                buffer: output,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        renderer.queue.submit([encoder.finish()]);
        let slice = output.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        renderer
            .device
            .poll(PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(10)),
            })
            .map_err(|e| e.to_string())?;
        rx.recv_timeout(Duration::from_secs(2))
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
        let dark = data
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] < 100 && p[1] < 150 && p[2] < 150)
            .count();
        let hash = digest(&data);
        // D2 contains the computed result of B2*C2. Exclude its grid border,
        // selection, and status text: a successful edit must alter these
        // actual formula-result pixels, not merely the surrounding chrome.
        use cellweave_desktop::{HEADER_H, LEFT, TOP};
        let (left, top, right, bottom) = if matches!(e.modal, Some(Modal::ChartPreview(_))) {
            // Interior of the fixed-size offscreen chart plot, not its title,
            // legend or surrounding workbook. The chart itself must change.
            (176, 223, 848, 396)
        } else {
            (
                (LEFT + 3. * CELL_W + 3.) as usize,
                (TOP + HEADER_H + CELL_H + 3.) as usize,
                (LEFT + 4. * CELL_W - 3.) as usize,
                (TOP + HEADER_H + 2. * CELL_H - 3.) as usize,
            )
        };
        let mut roi = Vec::new();
        for y in top..bottom {
            let row = y * width as usize * 4;
            roi.extend_from_slice(&data[row + left * 4..row + right * 4]);
        }
        let formula_ink = roi
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] < 100 && p[1] < 150 && p[2] < 150)
            .count();
        let formula_hash = digest(&roi);
        drop(data);
        output.unmap();
        if formula_ink < 8 {
            return Err("Formula cell text was not rendered".into());
        }
        Ok((hash, dark, formula_hash))
    }
    let root = editor.active;
    let data = editor.book.add_sheet("Data").map_err(|e| e.to_string())?;
    editor.select_sheet(data);
    editor.set_cell(Position { row: 1, col: 1 }, "12")?;
    editor.select_sheet(root);
    editor.set_cell(Position { row: 1, col: 3 }, "=Data!B2*C2")?;
    let first = read(&mut renderer, &texture, &output, g, &mut editor)?;
    if first != read(&mut renderer, &texture, &output, g, &mut editor)? {
        return Err("Identical redraw changed pixels".into());
    }
    editor.select_sheet(data);
    editor.set_cell(Position { row: 1, col: 1 }, "88")?;
    editor.select_sheet(root);
    let second = read(&mut renderer, &texture, &output, g, &mut editor)?;
    if first.1 < 10_000 || second.1 < 10_000 || first.0 == second.0 || first.2 == second.2 {
        return Err("Native pixel verification failed".into());
    }
    let d2 = Address::new(1, 3).expect("valid D2");
    let rule = cellweave_core::RichCondition::new(
        CellRange::new(d2, d2),
        3,
        String::new(),
        0.,
        10000.,
        0,
        0x008866,
    )
    .expect("valid bar");
    editor
        .book
        .rich_condition(root, rule)
        .map_err(|e| e.to_string())?;
    let bar = read(&mut renderer, &texture, &output, g, &mut editor)?;
    if bar.2 == second.2 || bar != read(&mut renderer, &texture, &output, g, &mut editor)? {
        return Err("Native data bar did not change the formula crop deterministically".into());
    }
    println!(
        "CELLWEAVE DATA BAR SMOKE PASS formula crop={:016x}/{:016x}",
        second.2, bar.2
    );
    for row in 1..=3 {
        editor.set_cell(Position { row, col: 0 }, &row.to_string())?;
    }
    let mut chart_hashes = std::collections::BTreeSet::new();
    let r = CellRange::new(Address::new(0, 0).unwrap(), Address::new(3, 1).unwrap());
    editor.set_cell(Position { row: 0, col: 2 }, "Other")?;
    for (row, value) in [(1, "-15"), (2, "17"), (3, "30")] {
        editor.set_cell(Position { row, col: 2 }, value)?;
    }
    editor.set_cell(Position { row: 2, col: 1 }, "10")?;
    editor.set_cell(Position { row: 3, col: 1 }, "30")?;
    for kind in 0..12 {
        let range = if matches!(kind, 6..=8) {
            CellRange::new(Address::new(0, 0).unwrap(), Address::new(3, 2).unwrap())
        } else {
            r
        };
        let spec = cellweave_core::ChartSpec::new(range, kind, "Native chart".into())
            .ok_or("Invalid chart fixture")?;
        editor
            .book
            .edit_chart(root, 0, Some(spec))
            .map_err(|e| e.to_string())?;
        editor.modal = Some(Modal::ChartPreview(0));
        editor.set_cell(Position { row: 1, col: 1 }, "12")?;
        let chart = read(&mut renderer, &texture, &output, g, &mut editor)?;
        if chart != read(&mut renderer, &texture, &output, g, &mut editor)? {
            return Err("Chart identical redraw changed pixels".into());
        }
        editor.set_cell(Position { row: 1, col: 1 }, "41")?;
        let updated = read(&mut renderer, &texture, &output, g, &mut editor)?;
        if chart.2 == updated.2 {
            return Err(format!("Chart {kind} did not redraw its data"));
        }
        if !chart_hashes.insert(chart.2) {
            return Err("Different chart types rendered identically".into());
        }
    }
    println!("CELLWEAVE CHART SMOKE PASS 12/12 chart types and deterministic live redraw");
    println!(
        "CELLWEAVE RENDER SMOKE PASS backend={:?} adapter={} initial={:016x} updated={:016x} formula={:016x}/{:016x}",
        adapter.get_info().backend,
        adapter.get_info().name,
        first.0,
        second.0,
        first.2,
        second.2
    );
    Ok(())
}
fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    match first.as_deref().and_then(|s| s.to_str()) {
        Some("--smoke-test") if args.next().is_none() => return smoke(),
        Some("--render-smoke-test") if args.next().is_none() => return render_smoke(),
        Some("--help") => {
            println!(
                "cellweave [--blank | --open PATH | --smoke-test | --render-smoke-test | --window-smoke-test]"
            );
            return Ok(());
        }
        _ => {}
    }
    let mut editor = Editor::example();
    let mut window_smoke = false;
    match first.as_deref().and_then(|s| s.to_str()) {
        None if first.is_none() => {}
        Some("--blank") => editor = Editor::default(),
        Some("--window-smoke-test") => window_smoke = true,
        Some("--open") => {
            let path = PathBuf::from(args.next().ok_or("Missing file path")?);
            let action = if path.extension().is_some_and(|s| {
                ["csv", "tsv", "txt"]
                    .iter()
                    .any(|ext| s.eq_ignore_ascii_case(ext))
            }) {
                FileAction::ImportCsv
            } else if path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("xlsx"))
            {
                FileAction::ImportXlsx
            } else {
                FileAction::Open
            };
            editor.load_path(Path::new(&path), action)?;
        }
        _ => return Err("Unknown command (use --help)".into()),
    }
    if args.next().is_some() {
        return Err("Unexpected argument".into());
    }
    let events = EventLoop::<accesskit_winit::Event>::with_user_event()
        .build()
        .map_err(|e| e.to_string())?;
    events.set_control_flow(ControlFlow::Wait);
    let mut app = App::new(editor, window_smoke, events.create_proxy());
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    app.error.map_or(Ok(()), Err)
}
fn main() {
    if let Err(e) = run() {
        eprintln!("Cellweave: {e}");
        std::process::exit(1);
    }
}

//! Native accessibility semantics for the raw-wgpu editor. Built only when an
//! assistive client activates the adapter; no duplicate visual widget tree.
use crate::render;
use accesskit::{Action, Node, NodeId, Rect, Role, TreeId, TreeInfo, TreeUpdate};
use cellweave_core::{COLS, ROWS};
use cellweave_desktop::{Editor, Grid, Modal, Position, STATUS_H};

pub const ROOT: NodeId = NodeId(1);
pub const FIELD: NodeId = NodeId(2);
pub const ACCEPT: NodeId = NodeId(3);
pub const CANCEL: NodeId = NodeId(4);
const STATUS: NodeId = NodeId(5);
const GRID: NodeId = NodeId(6);
pub const PRESET_BASE: u64 = 70;
const CELL_BASE: u64 = 1_000;
const ROW_BASE: u64 = 1 << 40;
pub fn cell_id(pos: Position) -> NodeId {
    NodeId(CELL_BASE + u64::from(pos.row) * u64::from(COLS) + u64::from(pos.col))
}
pub fn cell_position(id: NodeId) -> Option<Position> {
    let offset = id.0.checked_sub(CELL_BASE)?;
    let row = u32::try_from(offset / u64::from(COLS)).ok()?;
    let col = (offset % u64::from(COLS)) as u32;
    (row < ROWS).then_some(Position { row, col })
}
pub fn toolbar() -> Vec<(NodeId, &'static str, f32, f32, f32)> {
    let mut entries = Vec::new();
    for (group, y, buttons) in [
        (10, 54., render::toolbar().to_vec()),
        (30, 145., render::sheet_toolbar().to_vec()),
        (50, 188., render::format_toolbar().to_vec()),
    ] {
        for (index, (label, x, width)) in buttons.into_iter().enumerate() {
            entries.push((NodeId(group + index as u64), label, x, y, width));
        }
    }
    entries
}
fn bounds(x: f32, y: f32, w: f32, h: f32, scale: f64) -> Rect {
    Rect::new(
        f64::from(x) * scale,
        f64::from(y) * scale,
        f64::from(x + w) * scale,
        f64::from(y + h) * scale,
    )
}
fn button(label: &str) -> Node {
    let mut n = Node::new(Role::Button);
    n.set_label(label);
    n.add_action(Action::Click);
    n
}
pub fn tree(e: &mut Editor, g: Grid, scale: f64) -> TreeUpdate {
    let mut root = Node::new(Role::Window);
    root.set_label("Cellweave spreadsheet");
    let mut nodes = Vec::new();
    let mut children = Vec::new();
    let focus;
    if let Some(modal) = &e.modal {
        let label = match modal {
            Modal::Address(_) => "Go to cell",
            Modal::Tools(_) => "Worksheet tools",
            Modal::ChartPreview(_) => "Chart preview",
            Modal::File { action, .. } => action.title(),
            Modal::SheetName { rename: true, .. } => "Rename worksheet",
            Modal::SheetName { .. } => "Add worksheet",
            Modal::ConfirmDeleteSheet => "Delete worksheet?",
            Modal::ConfirmNew => "Create blank workbook?",
            Modal::ConfirmQuit => "Close Cellweave?",
        };
        root.set_label(label);
        if let Some(field) = e.field() {
            let mut node = Node::new(Role::TextInput);
            node.set_label(label);
            node.set_value(field.text.as_str());
            node.add_action(Action::SetValue);
            node.add_action(Action::Focus);
            nodes.push((FIELD, node));
            children.push(FIELD);
            focus = FIELD;
        } else {
            focus = ROOT;
        }
        nodes.push((ACCEPT, button("OK")));
        nodes.push((CANCEL, button("Cancel")));
        children.extend([ACCEPT, CANCEL]);
        if matches!(e.modal, Some(Modal::Tools(_))) {
            for (index, (label, _, x, y, width)) in render::tool_presets(g).into_iter().enumerate()
            {
                let id = NodeId(PRESET_BASE + index as u64);
                let mut node = button(label);
                node.set_bounds(bounds(x, y, width, 29., scale));
                nodes.push((id, node));
                children.push(id);
            }
        }
    } else {
        for (id, label, x, y, width) in toolbar() {
            if x >= g.width {
                continue;
            }
            let mut node = button(label);
            node.set_bounds(bounds(x, y, width.min(g.width - x), 30., scale));
            nodes.push((id, node));
            children.push(id);
        }
        let mut formula = Node::new(Role::TextInput);
        formula.set_label(format!("Formula for {}", e.selected.address()));
        formula.set_value(
            e.editing
                .as_ref()
                .map_or_else(|| e.raw(), |field| field.text.as_str()),
        );
        formula.add_action(Action::Focus);
        formula.add_action(Action::SetValue);
        formula.set_bounds(bounds(145., 102., (g.width - 159.).max(1.), 32., scale));
        nodes.push((FIELD, formula));
        children.push(FIELD);
        let layout = e.layout(g);
        let mut grid = Node::new(Role::Grid);
        grid.set_label(e.sheet_name());
        grid.set_row_count(ROWS as usize);
        grid.set_column_count(COLS as usize);
        let mut rows = Vec::new();
        let mut current_visible = false;
        let selection = e.selection();
        for row in &layout.rows {
            let ri = NodeId(ROW_BASE + u64::from(row.index));
            let mut rn = Node::new(Role::Row);
            rn.set_row_index(row.index as usize);
            let mut cells = Vec::new();
            for col in &layout.columns {
                let pos = Position {
                    row: row.index,
                    col: col.index,
                };
                let id = cell_id(pos);
                let mut node = Node::new(Role::GridCell);
                node.set_label(pos.address().to_string());
                node.set_row_index(row.index as usize);
                node.set_column_index(col.index as usize);
                let value = e.cached_value(pos).clone();
                node.set_value(
                    e.book
                        .display_style(e.active, pos.address())
                        .display(&value),
                );
                node.set_selected(selection.contains(pos.address()));
                node.add_action(Action::Focus);
                node.add_action(Action::Click);
                node.add_action(Action::SetValue);
                node.set_bounds(bounds(col.start, row.start, col.size, row.size, scale));
                if pos == e.selected {
                    current_visible = true;
                }
                nodes.push((id, node));
                cells.push(id);
            }
            rn.set_children(cells);
            nodes.push((ri, rn));
            rows.push(ri);
        }
        grid.set_children(rows);
        nodes.push((GRID, grid));
        children.push(GRID);
        focus = if e.editing.is_some() {
            FIELD
        } else if current_visible {
            cell_id(e.selected)
        } else {
            ROOT
        };
    }
    let mut status = Node::new(Role::Label);
    status.set_label(e.status.as_str());
    status.set_bounds(bounds(0., g.height - STATUS_H, g.width, STATUS_H, scale));
    nodes.push((STATUS, status));
    children.push(STATUS);
    root.set_children(children);
    nodes.push((ROOT, root));
    TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(ROOT)),
        tree_id: TreeId::ROOT,
        focus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visible_semantics_and_stable_ids() {
        let mut e = Editor::example();
        let g = Grid::new(950., 600.);
        let t = tree(&mut e, g, 2.);
        assert!(
            t.nodes
                .iter()
                .any(|(id, n)| *id == cell_id(Position::default())
                    && n.label() == Some("A1")
                    && n.value() == Some("Project"))
        );
        assert_eq!(t.focus, cell_id(Position::default()));
        assert_eq!(
            cell_position(cell_id(Position {
                row: ROWS - 1,
                col: COLS - 1
            })),
            Some(Position {
                row: ROWS - 1,
                col: COLS - 1
            })
        );
        assert_eq!(cell_position(ROOT), None);
        assert_eq!(cell_position(NodeId(ROW_BASE)), None);
        e.open_address();
        let t = tree(&mut e, g, 1.);
        assert_eq!(t.focus, FIELD);
        assert!(
            t.nodes
                .iter()
                .any(|(id, n)| *id == ACCEPT && n.label() == Some("OK"))
        );
    }
}

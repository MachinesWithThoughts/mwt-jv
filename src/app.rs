use crate::{
    build_info,
    config::{Action, Configuration, Gesture},
    document::{Document, TableData, TreeRow, visible_rows},
    highlight,
    theme::{Catalog, Theme},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

// Explicit text presentation keeps these controls one terminal cell wide.
// Emoji presentation can disagree with the terminal's cursor width and shift
// the JSON text when a highlighted row is repainted.
const FOLDED: &str = "▶\u{fe0e}  ";
const OPEN: &str = "▼\u{fe0e}  ";
const LEAF: &str = "   ";

pub struct App {
    pub doc: Document,
    pub source: String,
    pub collapsed: HashSet<usize>,
    pub rows: Vec<TreeRow>,
    pub selected: usize,
    pub top: usize,
    pub horizontal: usize,
    pub table: Option<TableData>,
    pub table_selected: usize,
    pub table_top: usize,
    table_root: Option<usize>,
    table_depth: usize,
    pub help: bool,
    help_tab: usize,
    help_top: usize,
    help_page: usize,
    pub theme_index: usize,
    pub catalog: Catalog,
    pub configuration: Configuration,
    picker: Option<ThemePicker>,
    pub theme_to_save: Option<usize>,
    pub notice: Option<String>,
    body: Rect,
    gutter: u16,
    page: usize,
    last_click: Option<TreeClick>,
    picker_list_area: Rect,
}

struct ThemePicker {
    original: usize,
    selected: usize,
    filter: String,
    top: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClickTarget {
    Tree(TreeRow),
    Table(usize),
    Theme(usize),
}

struct TreeClick {
    target: Option<ClickTarget>,
    context: &'static str,
    column: u16,
    screen_row: u16,
    button: MouseButton,
    modifiers: KeyModifiers,
    at: Instant,
    toggled: bool,
}

impl App {
    pub fn new(doc: Document, source: String) -> Self {
        // Show the top levels immediately; expand deeper branches on demand.
        let collapsed = doc
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.depth >= 2 && !n.children.is_empty())
            .map(|(id, _)| id)
            .collect();
        let rows = visible_rows(&doc, &collapsed);
        Self {
            doc,
            source,
            collapsed,
            rows,
            selected: 0,
            top: 0,
            horizontal: 0,
            table: None,
            table_selected: 0,
            table_top: 0,
            table_root: None,
            table_depth: 0,
            help: false,
            help_tab: 0,
            help_top: 0,
            help_page: 1,
            theme_index: 0,
            catalog: Catalog::default(),
            configuration: Configuration::default(),
            picker: None,
            theme_to_save: None,
            notice: None,
            body: Rect::default(),
            gutter: 0,
            page: 1,
            last_click: None,
            picker_list_area: Rect::default(),
        }
    }

    pub fn current_id(&self) -> usize {
        self.rows[self.selected].id
    }

    fn palette(&self) -> &Theme {
        &self.catalog.themes[self.theme_index]
    }

    fn context(&self) -> &'static str {
        if self.picker.is_some() {
            "theme_picker"
        } else if self.help {
            "help"
        } else if self.table.is_some() {
            "table"
        } else {
            "tree"
        }
    }

    fn picker_action(&mut self, action: Action, key: Option<KeyEvent>) {
        let mut picker = self.picker.take().expect("open theme picker");
        let matches = self.catalog.matching(&picker.filter);
        match action {
            Action::Cancel => {
                self.theme_index = picker.original;
                return;
            }
            Action::Confirm if !matches.is_empty() => {
                self.theme_index = matches[picker.selected];
                self.theme_to_save = Some(self.theme_index);
                return;
            }
            Action::Up => picker.selected = picker.selected.saturating_sub(1),
            Action::Down => {
                picker.selected = (picker.selected + 1).min(matches.len().saturating_sub(1))
            }
            Action::First => picker.selected = 0,
            Action::Last => picker.selected = matches.len().saturating_sub(1),
            Action::PageUp => picker.selected = picker.selected.saturating_sub(10),
            Action::PageDown => {
                picker.selected = (picker.selected + 10).min(matches.len().saturating_sub(1))
            }
            Action::FilterBackspace => {
                picker.filter.pop();
                picker.selected = 0;
                picker.top = 0;
            }
            Action::FilterText => {
                if let Some(KeyEvent {
                    code: KeyCode::Char(c),
                    ..
                }) = key
                {
                    picker.filter.push(c);
                    picker.selected = 0;
                    picker.top = 0;
                }
            }
            _ => {}
        }
        if let Some(index) = self.catalog.matching(&picker.filter).get(picker.selected) {
            self.theme_index = *index;
        }
        self.picker = Some(picker);
    }

    fn rebuild(&mut self, id: usize) {
        self.rows = visible_rows(&self.doc, &self.collapsed);
        self.selected = self
            .rows
            .iter()
            .position(|r| r.id == id && !r.closing)
            .unwrap_or(0);
    }

    fn toggle(&mut self) {
        let id = self.current_id();
        if !self.doc.nodes[id].children.is_empty() {
            if !self.collapsed.remove(&id) {
                self.collapsed.insert(id);
            }
            self.rebuild(id);
        }
    }

    fn move_by(&mut self, delta: isize) {
        if let Some(table) = &self.table {
            self.table_selected = self
                .table_selected
                .saturating_add_signed(delta)
                .min(table.rows.len().saturating_sub(1));
        } else {
            self.selected = self
                .selected
                .saturating_add_signed(delta)
                .min(self.rows.len().saturating_sub(1));
        }
    }

    fn expand_to_depth(&mut self, depth: usize) {
        let mut id = self.current_id();
        self.collapsed = self
            .doc
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.depth >= depth && !node.children.is_empty())
            .map(|(index, _)| index)
            .collect();
        while self.doc.nodes[id].depth > depth {
            id = self.doc.nodes[id]
                .parent
                .expect("non-root node has a parent");
        }
        self.table = None;
        self.table_root = None;
        self.table_depth = 0;
        self.horizontal = 0;
        self.rebuild(id);
    }

    fn open_table(&mut self, id: usize) {
        self.table_root = Some(id);
        self.table_depth = 1;
        self.table = Some(TableData::at_depth(&self.doc, id, self.table_depth));
        self.table_selected = 0;
        self.table_top = 0;
        self.horizontal = 0;
    }

    fn rebuild_table(&mut self) {
        let Some(root_id) = self.table_root else {
            return;
        };
        let selected = self.table_selected;
        let top = self.table_top;
        self.table = Some(TableData::at_depth(&self.doc, root_id, self.table_depth));
        let rows = self.table.as_ref().map_or(0, |table| table.rows.len());
        self.table_selected = selected.min(rows.saturating_sub(1));
        self.table_top = top.min(rows.saturating_sub(1));
        self.horizontal = 0;
    }

    fn expand_table(&mut self) {
        let Some(root_id) = self.table_root else {
            return;
        };
        let next_depth = self.table_depth.saturating_add(1);
        let next = TableData::at_depth(&self.doc, root_id, next_depth);
        let changed = self.table.as_ref().is_none_or(|current| {
            current.headers != next.headers
                || current.sub_headers != next.sub_headers
                || current.rows != next.rows
        });
        if changed {
            self.table_depth = next_depth;
            self.table = Some(next);
            self.table_selected = self
                .table_selected
                .min(self.table.as_ref().unwrap().rows.len().saturating_sub(1));
            self.table_top = self
                .table_top
                .min(self.table.as_ref().unwrap().rows.len().saturating_sub(1));
            self.horizontal = 0;
        }
    }

    fn back_table(&mut self) {
        if self.table_depth > 1 {
            self.table_depth -= 1;
            self.rebuild_table();
        } else {
            self.table = None;
            self.table_root = None;
            self.table_depth = 0;
            self.horizontal = 0;
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> bool {
        self.last_click = None;
        let Some(action) = self.configuration.key_action(self.context(), key) else {
            return false;
        };
        if action == Action::Quit {
            return true;
        }
        if self.picker.is_some() {
            self.picker_action(action, Some(key));
        } else if self.help {
            self.help_action(action);
        } else {
            self.apply_action(action);
        }
        false
    }

    fn help_action(&mut self, action: Action) {
        match action {
            Action::CloseHelp => self.help = false,
            Action::ScrollLeft => {
                self.help_tab = (self.help_tab + 3) % 4;
                self.help_top = 0;
            }
            Action::ScrollRight => {
                self.help_tab = (self.help_tab + 1) % 4;
                self.help_top = 0;
            }
            Action::Up => self.help_top = self.help_top.saturating_sub(1),
            Action::Down => self.help_top = self.help_top.saturating_add(1),
            Action::PageUp => self.help_top = self.help_top.saturating_sub(self.help_page),
            Action::PageDown => self.help_top = self.help_top.saturating_add(self.help_page),
            Action::First => self.help_top = 0,
            Action::Last => self.help_top = usize::MAX,
            _ => {}
        }
    }

    fn apply_action(&mut self, action: Action) {
        match action {
            Action::ShowHelp => {
                self.help = true;
                self.help_top = 0;
            }
            Action::CloseHelp => self.help = false,
            Action::ChooseTheme => {
                self.notice = None;
                self.picker = Some(ThemePicker {
                    original: self.theme_index,
                    selected: self.theme_index,
                    filter: String::new(),
                    top: 0,
                });
            }
            Action::Depth(depth) => self.expand_to_depth(depth as usize),
            Action::Up => self.move_by(-1),
            Action::Down => self.move_by(1),
            Action::PageDown => self.move_by(self.page as isize),
            Action::PageUp => self.move_by(-(self.page as isize)),
            Action::First => {
                self.selected = 0;
                self.table_selected = 0;
            }
            Action::Last => {
                if let Some(table) = &self.table {
                    self.table_selected = table.rows.len().saturating_sub(1);
                } else {
                    self.selected = self.rows.len() - 1;
                }
            }
            Action::ToggleTable => {
                if self.table.is_some() {
                    self.expand_table();
                } else {
                    self.open_table(self.current_id());
                }
            }
            Action::Back => self.back_table(),
            Action::InspectRow => {
                if let Some(id) = self
                    .table
                    .as_ref()
                    .and_then(|t| t.node_ids.get(self.table_selected))
                    .copied()
                {
                    let mut parent = self.doc.nodes[id].parent;
                    while let Some(p) = parent {
                        self.collapsed.remove(&p);
                        parent = self.doc.nodes[p].parent;
                    }
                    self.table = None;
                    self.table_root = None;
                    self.table_depth = 0;
                    self.horizontal = 0;
                    self.rebuild(id);
                }
            }
            Action::ScrollLeft => self.horizontal = self.horizontal.saturating_sub(8),
            Action::ScrollRight => self.horizontal = self.horizontal.saturating_add(8),
            Action::ResetScroll => self.horizontal = 0,
            Action::ToggleNode | Action::ToggleTriangle => self.toggle(),
            Action::Expand => {
                let id = self.current_id();
                if self.collapsed.remove(&id) {
                    self.rebuild(id);
                } else if !self.doc.nodes[id].children.is_empty()
                    && !self.rows[self.selected].closing
                {
                    self.selected += 1;
                }
            }
            Action::Collapse => {
                let id = self.current_id();
                if !self.doc.nodes[id].children.is_empty() && !self.collapsed.contains(&id) {
                    self.toggle();
                } else if let Some(parent) = self.doc.nodes[id].parent {
                    self.rebuild(parent);
                }
            }
            Action::ExpandAll => {
                let id = self.current_id();
                self.collapsed.clear();
                self.rebuild(id);
            }
            Action::CollapseAll => {
                self.collapsed = self
                    .doc
                    .nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| !n.children.is_empty())
                    .map(|(id, _)| id)
                    .collect();
                self.rebuild(0);
            }
            _ => {}
        }
    }

    pub fn mouse(&mut self, mouse: MouseEvent) {
        self.mouse_at(mouse, Instant::now());
    }

    fn click_target(&self, mouse: MouseEvent) -> Option<ClickTarget> {
        if let Some(picker) = &self.picker {
            if !self
                .picker_list_area
                .contains((mouse.column, mouse.row).into())
            {
                return None;
            }
            let row = picker.top + (mouse.row - self.picker_list_area.y) as usize;
            return (row < self.catalog.matching(&picker.filter).len())
                .then_some(ClickTarget::Theme(row));
        }
        if self.help || !self.body.contains((mouse.column, mouse.row).into()) {
            return None;
        }
        let row = (mouse.row - self.body.y) as usize;
        if let Some(table) = &self.table {
            let header_rows = if table.has_sub_headers() { 2 } else { 1 };
            if row < header_rows + 1 {
                return None;
            }
            let row = row - (header_rows + 1) + self.table_top;
            (row < table.rows.len()).then_some(ClickTarget::Table(row))
        } else {
            self.rows
                .get(row + self.top)
                .copied()
                .map(ClickTarget::Tree)
        }
    }

    fn select_target(&mut self, target: Option<ClickTarget>) {
        match target {
            Some(ClickTarget::Tree(row)) => {
                if let Some(index) = self.rows.iter().position(|r| *r == row) {
                    self.selected = index;
                }
            }
            Some(ClickTarget::Table(row)) => self.table_selected = row,
            Some(ClickTarget::Theme(row)) => {
                let picker = self.picker.as_mut().unwrap();
                picker.selected = row;
                self.theme_index = self.catalog.matching(&picker.filter)[row];
            }
            None => {}
        }
    }

    fn mouse_action(&mut self, action: Action, target: Option<ClickTarget>) {
        if self.help && self.picker.is_none() {
            self.help_action(action);
            return;
        }
        match action {
            Action::SelectRow => self.select_target(target),
            Action::ToggleNode
            | Action::ToggleTriangle
            | Action::InspectRow
            | Action::ToggleTable
                if target.is_some() =>
            {
                self.select_target(target);
                self.apply_action(action);
            }
            Action::Confirm if self.picker.is_some() && target.is_some() => {
                self.select_target(target);
                self.picker_action(action, None);
            }
            Action::Up | Action::Down if self.picker.is_some() => self.picker_action(action, None),
            Action::Up => self.move_by(-(self.configuration.mouse.scroll_rows as isize)),
            Action::Down => self.move_by(self.configuration.mouse.scroll_rows as isize),
            _ => self.apply_action(action),
        }
    }

    fn mouse_at(&mut self, mouse: MouseEvent, now: Instant) {
        let context = self.context();
        let scroll = match mouse.kind {
            MouseEventKind::ScrollUp => Some(Gesture::ScrollUp),
            MouseEventKind::ScrollDown => Some(Gesture::ScrollDown),
            MouseEventKind::ScrollLeft => Some(Gesture::ScrollLeft),
            MouseEventKind::ScrollRight => Some(Gesture::ScrollRight),
            _ => None,
        };
        if let Some(gesture) = scroll {
            self.last_click = None;
            if let Some(action) = self
                .configuration
                .mouse_action(context, gesture, mouse.modifiers)
            {
                self.mouse_action(action, None);
            }
            return;
        }
        let MouseEventKind::Down(button) = mouse.kind else {
            return;
        };
        let target = self.click_target(mouse);
        if context != "help" && target.is_none() {
            self.last_click = None;
            return;
        }
        let previous = self.last_click.take();
        let double = previous.as_ref().is_some_and(|click| {
            click.target == target
                && click.context == context
                && click.button == button
                && click.modifiers == mouse.modifiers
                && click.screen_row == mouse.row
                && click.column.abs_diff(mouse.column) <= 1
                && now.saturating_duration_since(click.at)
                    <= Duration::from_millis(self.configuration.mouse.double_click_ms)
        });
        if double {
            if !previous.unwrap().toggled
                && let Some(action) = self.configuration.mouse_action(
                    context,
                    Gesture::DoubleClick(button),
                    mouse.modifiers,
                )
            {
                self.mouse_action(action, target);
            }
            return;
        }
        let triangle = if let Some(ClickTarget::Tree(row)) = target {
            let node = &self.doc.nodes[row.id];
            let x = self.body.x + self.gutter + (node.depth * 2) as u16;
            !row.closing
                && !node.children.is_empty()
                && self.horizontal == 0
                && mouse.column >= x
                && mouse.column < x + 2
        } else {
            false
        };
        let action = if triangle {
            self.configuration
                .mouse_action(context, Gesture::Triangle(button), mouse.modifiers)
        } else {
            None
        }
        .or_else(|| {
            self.configuration
                .mouse_action(context, Gesture::Click(button), mouse.modifiers)
        });
        let toggled = matches!(action, Some(Action::ToggleNode | Action::ToggleTriangle));
        if let Some(action) = action {
            self.mouse_action(action, target);
        }
        self.last_click = Some(TreeClick {
            target,
            context,
            column: mouse.column,
            screen_row: mouse.row,
            button,
            modifiers: mouse.modifiers,
            at: now,
            toggled,
        });
    }

    pub fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        frame.render_widget(
            Block::default().style(
                Style::default()
                    .bg(self.palette().bg)
                    .fg(self.palette().text),
            ),
            area,
        );
        let parts = Layout::vertical([
            Constraint::Length(2),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(area);
        let mode = if self.table.is_some() {
            "TABLE"
        } else {
            "TREE"
        };
        let header = Line::from(vec![
            Span::styled(
                " ◈ MWT JSON VIEWER ",
                Style::default().fg(self.palette().accent).bold(),
            ),
            Span::styled(
                format!(" {mode} "),
                Style::default()
                    .bg(self.palette().selected)
                    .fg(self.palette().key),
            ),
            Span::styled(
                format!("  {}", self.source.escape_debug()),
                self.palette().muted,
            ),
        ]);
        frame.render_widget(
            Block::default()
                .borders(Borders::BOTTOM)
                .border_style(Style::default().fg(self.palette().selected)),
            parts[0],
        );
        let build = build_info::header(area.width.saturating_sub(26) as usize);
        let build_width = (build.width() + 1).min(area.width as usize) as u16;
        let top_line = Layout::horizontal([Constraint::Min(0), Constraint::Length(build_width)])
            .split(Rect::new(
                parts[0].x,
                parts[0].y,
                parts[0].width,
                parts[0].height.min(1),
            ));
        frame.render_widget(Paragraph::new(header), top_line[0]);
        frame.render_widget(
            Paragraph::new(format!("{build} "))
                .right_aligned()
                .style(Style::default().fg(self.palette().muted)),
            top_line[1],
        );
        let id = self.current_id();
        let pointer = &self.doc.nodes[id].pointer;
        let path = if pointer.is_empty() {
            "/ (root)"
        } else {
            pointer
        };
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    format!(
                        "{:>width$} {:>4} │ ",
                        "LINE",
                        "DEP",
                        width = self.doc.lines.to_string().len().max(4)
                    ),
                    self.palette().muted,
                ),
                Span::styled(path.escape_debug().to_string(), self.palette().accent),
            ])),
            parts[1],
        );
        self.body = parts[2];
        self.gutter = (self.doc.lines.to_string().len().max(4) + 8) as u16;
        self.gutter = self.gutter.min(self.body.width);
        if self.table.is_some() {
            self.draw_table(frame);
        } else {
            self.draw_tree(frame);
        }
        let node = &self.doc.nodes[id];
        let position = if let Some(t) = &self.table {
            format!(
                "{} / {} rows",
                if t.rows.is_empty() {
                    0
                } else {
                    self.table_selected + 1
                },
                t.rows.len()
            )
        } else {
            format!("{} / {} visible", self.selected + 1, self.rows.len())
        };
        let status = format!(
            " {position}  ·  line {} / {}  ·  depth {}  ·  {} nodes  ·  x:{}  ·  {}",
            node.line,
            self.doc.lines,
            node.depth,
            self.doc.nodes.len(),
            self.horizontal,
            self.notice.as_deref().unwrap_or(&self.palette().name)
        );
        frame.render_widget(
            Paragraph::new(status).style(
                Style::default()
                    .fg(self.palette().muted)
                    .bg(self.palette().selected),
            ),
            parts[3],
        );
        frame.render_widget(
            Paragraph::new(format!(
                " {} / {} move · {} open JSON · {} themes · {} help · {} quit",
                self.configuration.key_hint("viewer", "move_up"),
                self.configuration.key_hint("viewer", "move_down"),
                self.configuration.key_hint("viewer", "toggle_table"),
                self.configuration.key_hint("viewer", "choose_theme"),
                self.configuration.key_hint("viewer", "show_help"),
                self.configuration.key_hint("global", "quit")
            ))
            .style(Style::default().fg(self.palette().accent)),
            parts[4],
        );
        if self.help {
            self.draw_help(frame);
        }
        if self.picker.is_some() {
            self.draw_theme_picker(frame);
        }
    }

    fn keep_visible(selected: usize, top: &mut usize, height: usize) {
        if selected < *top {
            *top = selected;
        }
        if selected >= top.saturating_add(height) {
            *top = selected.saturating_sub(height.saturating_sub(1));
        }
    }

    fn gutter_line(&self, line: usize, depth: usize) -> Line<'static> {
        Line::from(Span::styled(
            format!(
                "{:>width$} {:>4} │ ",
                line,
                depth,
                width = self.doc.lines.to_string().len().max(4)
            ),
            self.palette().muted,
        ))
    }

    fn draw_tree(&mut self, frame: &mut Frame) {
        self.page = (self.body.height as usize).max(1);
        Self::keep_visible(self.selected, &mut self.top, self.page);
        for (screen_row, row) in self.rows.iter().skip(self.top).take(self.page).enumerate() {
            let node = &self.doc.nodes[row.id];
            let value = self.doc.value(row.id);
            let y = self.body.y + screen_row as u16;
            let area = Rect::new(self.body.x, y, self.body.width, 1);
            let selected = self.top + screen_row == self.selected;
            if selected {
                frame.render_widget(
                    Block::default().style(Style::default().bg(self.palette().selected)),
                    area,
                );
            }
            frame.render_widget(
                Paragraph::new(self.gutter_line(
                    if row.closing {
                        node.end_line
                    } else {
                        node.line
                    },
                    node.depth,
                )),
                Rect::new(area.x, y, self.gutter, 1),
            );
            let mut viewport =
                highlight::Viewport::new(self.horizontal, area.width.saturating_sub(self.gutter));
            viewport.fill(' ', node.depth * 2, Style::default());
            let expandable = !node.children.is_empty();
            let collapsed = self.collapsed.contains(&row.id);
            viewport.text(
                if expandable && !row.closing {
                    if collapsed { FOLDED } else { OPEN }
                } else {
                    LEAF
                },
                self.palette().accent,
            );
            if !row.closing
                && let Some(key) = &node.key
            {
                viewport.text(&serde_json::to_string(key).unwrap(), self.palette().key);
                viewport.text(": ", Style::default());
            }
            let (open, close) = if value.is_object() {
                ("{", "}")
            } else {
                ("[", "]")
            };
            let text = if row.closing {
                close.to_string()
            } else if expandable {
                if collapsed {
                    format!("{open} … {close}")
                } else {
                    open.to_string()
                }
            } else {
                value.to_string()
            };
            viewport.json(&text, self.palette());
            if node.comma && (row.closing || collapsed || !expandable) {
                viewport.text(",", Style::default());
            }
            if expandable && collapsed {
                viewport.text(
                    &format!(
                        "  {} {}",
                        node.children.len(),
                        if value.is_array() { "items" } else { "keys" }
                    ),
                    self.palette().muted,
                );
            }
            frame.render_widget(
                Paragraph::new(viewport.finish()),
                Rect::new(
                    area.x + self.gutter,
                    y,
                    area.width.saturating_sub(self.gutter),
                    1,
                ),
            );
        }
    }

    fn draw_table(&mut self, frame: &mut Frame) {
        let table = self.table.as_ref().unwrap();
        // A broken-out column adds a second header row before the divider.
        let header_rows: u16 = if table.has_sub_headers() { 2 } else { 1 };
        self.page = self.body.height.saturating_sub(header_rows + 1).max(1) as usize;
        Self::keep_visible(self.table_selected, &mut self.table_top, self.page);

        let content_x = self.body.x + self.gutter;
        let content_width = self.body.width.saturating_sub(self.gutter);
        let header_style = Style::default().fg(self.palette().accent).bold();
        let mut header = highlight::Viewport::new(self.horizontal, content_width);
        for (name, width) in table.headers.iter().zip(&table.header_widths) {
            header.field(name, *width, header_style);
            header.text(" │ ", header_style);
        }
        let mut sub_header = highlight::Viewport::new(self.horizontal, content_width);
        if table.has_sub_headers() {
            for (name, width) in table.leaf_headers.iter().zip(&table.widths) {
                sub_header.field(name.as_deref().unwrap_or_default(), *width, header_style);
                sub_header.text(" │ ", header_style);
            }
        }
        let mut divider = highlight::Viewport::new(self.horizontal, content_width);
        for width in &table.widths {
            divider.fill('─', *width, self.palette().selected);
            divider.text("─┼─", self.palette().selected);
        }

        if self.body.height > 0 {
            frame.render_widget(
                Paragraph::new("LINE  DEP │").style(Style::default().fg(self.palette().muted)),
                Rect::new(self.body.x, self.body.y, self.gutter, 1),
            );
            frame.render_widget(
                Paragraph::new(header.finish()),
                Rect::new(content_x, self.body.y, content_width, 1),
            );
        }
        if table.has_sub_headers() && self.body.height > 1 {
            frame.render_widget(
                Paragraph::new(sub_header.finish()),
                Rect::new(content_x, self.body.y + 1, content_width, 1),
            );
        }
        let divider_y = self.body.y + header_rows;
        if self.body.height > header_rows {
            frame.render_widget(
                Paragraph::new(divider.finish()),
                Rect::new(content_x, divider_y, content_width, 1),
            );
        }
        if table.rows.is_empty() && self.body.height > header_rows + 1 {
            frame.render_widget(
                Paragraph::new(" Empty container · t returns to tree")
                    .style(Style::default().fg(self.palette().muted)),
                Rect::new(self.body.x, divider_y + 1, self.body.width, 1),
            );
        }
        for (screen_row, cells) in table
            .rows
            .iter()
            .skip(self.table_top)
            .take(self.body.height.saturating_sub(header_rows + 1) as usize)
            .enumerate()
        {
            let index = self.table_top + screen_row;
            let node = &self.doc.nodes[table.node_ids[index]];
            let y = divider_y + 1 + screen_row as u16;
            if index == self.table_selected {
                frame.render_widget(
                    Block::default().style(Style::default().bg(self.palette().selected)),
                    Rect::new(self.body.x, y, self.body.width, 1),
                );
            }
            frame.render_widget(
                Paragraph::new(self.gutter_line(node.line, node.depth)),
                Rect::new(self.body.x, y, self.gutter, 1),
            );
            let mut viewport = highlight::Viewport::new(self.horizontal, content_width);
            for (cell, width) in cells.iter().zip(&table.widths) {
                viewport.json_field(cell, *width, self.palette());
                viewport.text(" │ ", self.palette().muted);
            }
            frame.render_widget(
                Paragraph::new(viewport.finish()),
                Rect::new(content_x, y, content_width, 1),
            );
        }
    }

    fn draw_theme_picker(&mut self, frame: &mut Frame) {
        let palette = self.palette().clone();
        let area = frame.area();
        let width = 62.min(area.width);
        let height = 22.min(area.height);
        let popup = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
            width,
            height,
        );
        frame.render_widget(Clear, popup);
        let block = Block::default()
            .title(" Themes · live preview ")
            .borders(Borders::ALL)
            .style(Style::default().fg(palette.text).bg(palette.bg))
            .border_style(Style::default().fg(palette.accent));
        let inner = block.inner(popup);
        frame.render_widget(block, popup);
        let sections = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .split(inner);
        self.picker_list_area = sections[2];
        let picker = self.picker.as_mut().unwrap();
        let matches = self.catalog.matching(&picker.filter);
        frame.render_widget(
            Paragraph::new(format!(" Search: {}", picker.filter))
                .style(Style::default().fg(palette.accent)),
            sections[0],
        );
        frame.render_widget(
            Paragraph::new(format!(
                " {} / {} themes · indexed / RGB",
                matches.len(),
                self.catalog.themes.len()
            ))
            .style(Style::default().fg(palette.muted)),
            sections[1],
        );
        Self::keep_visible(
            picker.selected,
            &mut picker.top,
            sections[2].height.max(1) as usize,
        );
        let lines: Vec<Line> = if matches.is_empty() {
            vec![Line::from(format!(
                " No matches. {} to edit.",
                self.configuration
                    .key_hint("theme_picker", "filter_backspace")
            ))]
        } else {
            matches
                .iter()
                .enumerate()
                .skip(picker.top)
                .take(sections[2].height as usize)
                .map(|(row, index)| {
                    let theme = &self.catalog.themes[*index];
                    let style = if row == picker.selected {
                        Style::default()
                            .fg(palette.text)
                            .bg(palette.selected)
                            .bold()
                    } else {
                        Style::default().fg(palette.text)
                    };
                    let marker = if *index == picker.original { " *" } else { "" };
                    Line::from(vec![
                        Span::styled(
                            format!(
                                " {} {:<25}{marker:2} ",
                                if row == picker.selected { ">" } else { " " },
                                theme.name
                            ),
                            style,
                        ),
                        Span::styled(" keys ", Style::default().fg(theme.key).bg(theme.bg)),
                        Span::styled("str ", Style::default().fg(theme.string).bg(theme.bg)),
                        Span::styled("123 ", Style::default().fg(theme.number).bg(theme.bg)),
                        Span::styled("true", Style::default().fg(theme.boolean).bg(theme.bg)),
                    ])
                })
                .collect()
        };
        frame.render_widget(Paragraph::new(lines), sections[2]);
        frame.render_widget(
            Paragraph::new(format!(
                " {} preview · {} save · {} cancel",
                self.configuration.key_hint("theme_picker", "move_up")
                    + "/"
                    + &self.configuration.key_hint("theme_picker", "move_down"),
                self.configuration.key_hint("theme_picker", "confirm"),
                self.configuration.key_hint("theme_picker", "cancel")
            ))
            .style(Style::default().fg(palette.accent)),
            sections[3],
        );
    }

    fn help_lines(&self, width: u16) -> Vec<Line<'static>> {
        let palette = self.palette();
        let key_style = Style::default()
            .fg(palette.accent)
            .bg(palette.selected)
            .bold();
        let mut lines = Vec::new();
        let mut section = |title: &str, entries: Vec<(String, &str)>| {
            if !lines.is_empty() {
                lines.push(Line::default());
            }
            lines.push(Line::styled(
                title.to_owned(),
                Style::default().fg(palette.key).bold(),
            ));
            let key_column = entries
                .iter()
                .map(|(keys, _)| keys.width())
                .max()
                .unwrap_or(0)
                .clamp(18, 32);
            for (keys, description) in entries {
                let key_width = keys.width();
                if key_width <= key_column
                    && key_column + description.width() + 5 <= usize::from(width)
                {
                    lines.push(Line::from(vec![
                        Span::raw("  "),
                        Span::styled(keys, key_style),
                        Span::raw(format!(
                            "{}{}",
                            " ".repeat(key_column - key_width + 3),
                            description
                        )),
                    ]));
                } else {
                    lines.push(Line::from(vec![
                        Span::raw("  "),
                        Span::styled(keys, key_style),
                    ]));
                    lines.push(Line::from(format!("    {description}")));
                }
            }
        };
        let hint = |context: &str, name: &str| self.configuration.key_hint(context, name);
        match self.help_tab {
            0 => {
                section(
                    "MOVE THROUGH ROWS",
                    vec![
                        (hint("viewer", "move_up"), "Previous row"),
                        (hint("viewer", "move_down"), "Next row"),
                        (hint("viewer", "page_up"), "Page up"),
                        (hint("viewer", "page_down"), "Page down"),
                        (hint("viewer", "first_row"), "First row"),
                        (hint("viewer", "last_row"), "Last row"),
                    ],
                );
                section(
                    "SCROLL & SWITCH VIEWS",
                    vec![
                        (hint("viewer", "scroll_left"), "Scroll content left"),
                        (hint("viewer", "scroll_right"), "Scroll content right"),
                        (hint("viewer", "reset_scroll"), "Reset horizontal scroll"),
                        (
                            hint("viewer", "toggle_table"),
                            "Open selected JSON; repeat t expands all JSON fields one level",
                        ),
                        (hint("viewer", "back"), "Return one JSON expansion level"),
                    ],
                );
            }
            1 => {
                section(
                    "FOLD & EXPLORE",
                    vec![
                        (hint("tree", "collapse"), "Collapse node, then visit parent"),
                        (
                            hint("tree", "expand"),
                            "Expand node, then visit first child",
                        ),
                        (hint("tree", "toggle_node"), "Toggle selected container"),
                        (hint("tree", "expand_all"), "Expand every container"),
                        (hint("tree", "collapse_all"), "Collapse every container"),
                    ],
                );
                section(
                    "EXPAND THROUGH DEPTH",
                    (0..=9)
                        .map(|depth| {
                            let description = match depth {
                                0 => "Collapse root",
                                1 => "Show root children",
                                2 => "Show grandchildren",
                                _ => "Show nodes through this depth",
                            };
                            (
                                hint("viewer", &format!("expand_depth_{depth}")),
                                description,
                            )
                        })
                        .collect(),
                );
            }
            2 => {
                section(
                    "INSPECT A TABLE",
                    vec![
                        (
                            hint("viewer", "toggle_table"),
                            "Expand all JSON fields one level",
                        ),
                        (
                            hint("table", "inspect_row"),
                            "Open selected row in the tree",
                        ),
                        (hint("table", "scroll_left"), "Scroll table left"),
                        (hint("table", "scroll_right"), "Scroll table right"),
                        (
                            hint("viewer", "back"),
                            "Return to the previous JSON expansion",
                        ),
                    ],
                );
                section(
                    "CHOOSE A THEME",
                    vec![
                        (hint("viewer", "choose_theme"), "Open theme picker"),
                        (
                            hint("theme_picker", "move_up")
                                + "/"
                                + &hint("theme_picker", "move_down"),
                            "Preview a theme",
                        ),
                        (hint("theme_picker", "confirm"), "Apply and save theme"),
                        (
                            hint("theme_picker", "cancel"),
                            "Cancel; restore original theme",
                        ),
                    ],
                );
                lines.push(Line::default());
                lines.push(Line::styled(
                    "Gallery themes: use --theme SCHEME-ID",
                    palette.muted,
                ));
                lines.push(Line::styled(
                    "https://tinted-theming.github.io/tinted-gallery/",
                    palette.accent,
                ));
            }
            _ => {
                section(
                    "MOUSE IN THE TREE",
                    vec![
                        (
                            self.configuration.mouse_hint("tree", "select_row"),
                            "Select row",
                        ),
                        (
                            self.configuration.mouse_hint("tree", "toggle_node"),
                            "Toggle fold",
                        ),
                        (
                            self.configuration.mouse_hint("tree", "toggle_triangle"),
                            "Toggle container triangle",
                        ),
                        (
                            self.configuration.mouse_hint("tree", "toggle_table"),
                            "Open selected JSON",
                        ),
                        (
                            self.configuration.mouse_hint("tree", "move_up")
                                + "/"
                                + &self.configuration.mouse_hint("tree", "move_down"),
                            "Move selection",
                        ),
                    ],
                );
                section(
                    "APPLICATION",
                    vec![
                        (hint("viewer", "show_help"), "Open this help"),
                        (hint("viewer", "quit"), "Quit the viewer"),
                        (hint("global", "quit"), "Quit from any screen"),
                    ],
                );
                lines.push(Line::default());
                lines.push(Line::styled(
                    "Edit configuration.json to customize bindings.",
                    palette.muted,
                ));
                lines.push(Line::styled(
                    "Line numbers use formatted JSON; root depth is 0.",
                    palette.muted,
                ));
            }
        }
        // Wrap styled spans before paging so narrow terminals can reach every
        // binding and description without losing the key highlight.
        let width = usize::from(width).max(1);
        let mut wrapped = Vec::new();
        for line in lines {
            let mut row = Line::default().style(line.style);
            let mut used = 0;
            for span in line.spans {
                let mut text = String::new();
                for grapheme in span.content.graphemes(true) {
                    let cells = grapheme.width();
                    if used + cells > width && used > 0 {
                        row.spans
                            .push(Span::styled(std::mem::take(&mut text), span.style));
                        wrapped.push(std::mem::replace(
                            &mut row,
                            Line::default().style(line.style),
                        ));
                        used = 0;
                    }
                    text.push_str(grapheme);
                    used += cells;
                }
                row.spans.push(Span::styled(text, span.style));
            }
            wrapped.push(row);
        }
        wrapped
    }

    fn draw_help(&mut self, frame: &mut Frame) {
        let area = frame.area();
        let width = 100.min(area.width);
        let height = 29.min(area.height);
        let popup = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
            width,
            height,
        );
        let palette = self.palette();
        frame.render_widget(Clear, popup);
        let block = Block::default()
            .title(" Help · keyboard & mouse ")
            .borders(Borders::ALL)
            .style(Style::default().fg(palette.text).bg(palette.bg))
            .border_style(Style::default().fg(palette.accent));
        let inner = block.inner(popup);
        frame.render_widget(block, popup);
        let parts = Layout::vertical([
            Constraint::Length(2),
            Constraint::Min(0),
            Constraint::Length(2),
        ])
        .split(inner);
        let titles = ["Navigation", "Tree", "Table & themes", "Mouse & app"];
        let tabs = if inner.width < 65 {
            Line::from(Span::styled(
                format!(" {} / 4  {}", self.help_tab + 1, titles[self.help_tab]),
                Style::default().fg(self.palette().accent).bold(),
            ))
        } else {
            Line::from(
                titles
                    .iter()
                    .enumerate()
                    .map(|(index, title)| {
                        Span::styled(
                            format!(" {} {} ", index + 1, title),
                            if index == self.help_tab {
                                Style::default()
                                    .fg(self.palette().bg)
                                    .bg(self.palette().accent)
                                    .bold()
                            } else {
                                Style::default().fg(self.palette().muted)
                            },
                        )
                    })
                    .collect::<Vec<_>>(),
            )
        };
        frame.render_widget(Paragraph::new(tabs), parts[0]);
        let lines = self.help_lines(inner.width);
        self.help_page = usize::from(parts[1].height).max(1);
        self.help_top = self
            .help_top
            .min(lines.len().saturating_sub(self.help_page));
        let visible = lines
            .into_iter()
            .skip(self.help_top)
            .take(self.help_page)
            .collect::<Vec<_>>();
        frame.render_widget(Paragraph::new(visible), parts[1]);
        let footer = vec![
            Line::from(vec![
                Span::styled(
                    self.configuration.key_hint("help", "scroll_right"),
                    Style::default().fg(self.palette().accent).bold(),
                ),
                Span::raw(" sections  ·  "),
                Span::styled(
                    self.configuration.key_hint("help", "move_up")
                        + "/"
                        + &self.configuration.key_hint("help", "move_down"),
                    Style::default().fg(self.palette().accent).bold(),
                ),
                Span::raw(" scroll"),
            ]),
            Line::styled(
                format!(
                    "{} closes help",
                    self.configuration
                        .key_hint("help", "close_help")
                        .replace("<any>", "other keys")
                ),
                self.palette().muted,
            ),
        ];
        frame.render_widget(Paragraph::new(footer), parts[2]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{self, THEMES};
    use ratatui::{Terminal, backend::TestBackend};
    use serde_json::json;
    fn press(app: &mut App, key: KeyCode) {
        app.key(KeyEvent::new(key, KeyModifiers::NONE));
    }

    fn content_row(terminal: &Terminal<TestBackend>, app: &App, y: u16) -> String {
        (app.body.x + app.gutter..app.body.right())
            .map(|x| terminal.backend().buffer()[(x, y)].symbol())
            .collect()
    }

    #[test]
    fn long_group_names_align_parent_child_divider_and_data_boundaries() {
        for parent in ["a_very_long_parent_header_name", "界界界界界界界界界é"] {
            let mut app = App::new(
                Document::new(json!([
                    {parent: {"x": "雪", "y": 2}, "tail": true},
                    {parent: null, "tail": false},
                    {"tail": null}
                ])),
                "test".into(),
            );
            app.apply_action(Action::ToggleTable);
            let table = app.table.as_ref().unwrap();
            let boundary = table.header_widths[0] + 1;
            assert_eq!(
                table.header_widths[0],
                table.widths[0] + 3 + table.widths[1]
            );
            let mut terminal = Terminal::new(TestBackend::new(120, 15)).unwrap();
            for offset in [0, boundary - 2] {
                app.horizontal = offset;
                terminal.draw(|frame| app.draw(frame)).unwrap();
                let x = app.body.x + app.gutter + (boundary - offset) as u16;
                let y = app.body.y;
                let buffer = terminal.backend().buffer();
                assert_eq!(buffer[(x, y)].symbol(), "│");
                assert_eq!(buffer[(x, y + 1)].symbol(), "│");
                assert_eq!(buffer[(x, y + 2)].symbol(), "┼");
                for row in 3..6 {
                    assert_eq!(buffer[(x, y + row)].symbol(), "│");
                }
            }
        }
    }

    #[test]
    fn tree_and_table_scroll_past_u16_to_far_right_values_with_string_colors() {
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
        let mut tree = App::new(
            Document::new(json!(format!("{}far-right", "x".repeat(70_000)))),
            "test".into(),
        );
        tree.horizontal = 69_996;
        tree.apply_action(Action::ScrollRight);
        assert_eq!(tree.horizontal, 70_004);
        terminal.draw(|frame| tree.draw(frame)).unwrap();
        assert!(content_row(&terminal, &tree, tree.body.y).starts_with("far-right\""));
        assert_eq!(
            terminal.backend().buffer()[(tree.gutter, tree.body.y)].fg,
            tree.palette().string
        );
        tree.apply_action(Action::ScrollLeft);
        assert_eq!(tree.horizontal, 69_996);

        let mut table = App::new(
            Document::new(json!([
                {"wide": "x".repeat(70_000), "tail": "far-right"},
                {"wide": 1, "tail": "short-row"}
            ])),
            "test".into(),
        );
        table.apply_action(Action::ToggleTable);
        table.horizontal = 69_998;
        table.apply_action(Action::ScrollRight);
        assert_eq!(table.horizontal, 70_006);
        terminal.draw(|frame| table.draw(frame)).unwrap();
        let y = table.body.y + 2;
        assert!(content_row(&terminal, &table, y).starts_with("far-right\""));
        assert!(content_row(&terminal, &table, y + 1).starts_with("short-row\""));
        assert_eq!(
            terminal.backend().buffer()[(table.gutter, y)].fg,
            table.palette().string
        );
    }

    #[test]
    fn tables_render_scalar_mixed_missing_null_and_grouped_values() {
        for (value, expected) in [
            (json!(null), vec!["Value", "null"]),
            (
                json!([1, null, {"x": [true]}]),
                vec!["Index", "Value", "null", "true"],
            ),
            (
                json!([{"a": "雪", "b": true}, {"a": null}, {"b": false}]),
                vec!["雪", "true", "null", "—"],
            ),
            (
                json!([{"group": {"x": 1, "y": "雪"}}, {"group": null}, {}]),
                vec!["group", "x", "y", "雪", "—"],
            ),
        ] {
            let mut app = App::new(Document::new(value), "test".into());
            app.apply_action(Action::ToggleTable);
            let mut terminal = Terminal::new(TestBackend::new(100, 15)).unwrap();
            terminal.draw(|frame| app.draw(frame)).unwrap();
            let body: String = (app.body.y..app.body.bottom())
                .map(|y| content_row(&terminal, &app, y))
                .collect();
            for text in expected {
                assert!(body.contains(text), "missing {text:?} from {body:?}");
            }
        }
    }

    #[test]
    fn control_page_and_angle_bracket_keys_navigate_tree_and_table() {
        for table in [false, true] {
            let mut app = App::new(
                Document::new(json!((0..80).collect::<Vec<_>>())),
                "test".into(),
            );
            if table {
                press(&mut app, KeyCode::Char('t'));
            }
            let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
            terminal.draw(|frame| app.draw(frame)).unwrap();
            let position = |app: &App| {
                if table {
                    app.table_selected
                } else {
                    app.selected
                }
            };
            app.key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL));
            assert_eq!(position(&app), app.page);
            app.key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL));
            assert_eq!(position(&app), 0);
            app.key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL));
            assert_eq!(position(&app), 0);
            for modifiers in [KeyModifiers::NONE, KeyModifiers::SHIFT] {
                app.key(KeyEvent::new(KeyCode::Char('>'), modifiers));
                let last = if table { 79 } else { app.rows.len() - 1 };
                assert_eq!(position(&app), last);
                app.key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL));
                assert_eq!(position(&app), last);
                app.key(KeyEvent::new(KeyCode::Char('<'), modifiers));
                assert_eq!(position(&app), 0);
            }
        }
    }

    #[test]
    fn keyboard_fold_table_and_inspect() {
        let mut app = App::new(
            Document::new(json!({"users": [{"name": "Ada"}, {"name": "Grace"}]})),
            "test".into(),
        );
        press(&mut app, KeyCode::Down);
        let users = app.current_id();
        press(&mut app, KeyCode::Char(' '));
        assert!(app.collapsed.contains(&users));
        press(&mut app, KeyCode::Char('t'));
        assert_eq!(app.table.as_ref().unwrap().headers, ["name"]);
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Enter);
        assert!(app.table.is_none());
        assert_eq!(app.doc.value(app.current_id()), &json!({"name": "Grace"}));
        assert!(!app.collapsed.contains(&users));
    }

    #[test]
    fn t_progressively_expands_all_embedded_json_and_esc_backtracks() {
        let mut app = App::new(
            Document::new(json!([{
                "request": {
                    "remote_ip": "127.0.0.1",
                    "headers": {"Accept": ["*/*"]},
                    "tls": {"version": 2}
                },
                "resp_headers": {"Content-Type": ["application/json"]},
                "status": 200
            }])),
            "test".into(),
        );

        press(&mut app, KeyCode::Char('t'));
        assert_eq!(app.table_depth, 1);
        assert_eq!(
            app.table.as_ref().unwrap().headers,
            ["request", "resp_headers", "status"]
        );

        press(&mut app, KeyCode::Char('t'));
        assert_eq!(app.table_depth, 2);
        assert!(
            app.table
                .as_ref()
                .unwrap()
                .headers
                .contains(&"request.remote_ip".into())
        );
        assert!(
            app.table
                .as_ref()
                .unwrap()
                .headers
                .contains(&"resp_headers.Content-Type".into())
        );
        let table = app.table.as_ref().unwrap();
        let column = |name: &str| {
            table
                .headers
                .iter()
                .position(|header| header == name)
                .unwrap()
        };
        assert_eq!(table.rows[0][column("request.remote_ip")], "\"127.0.0.1\"");
        assert_eq!(
            table.rows[0][column("resp_headers.Content-Type")],
            "[\"application/json\"]"
        );

        press(&mut app, KeyCode::Char('t'));
        assert_eq!(app.table_depth, 3);
        assert!(
            app.table
                .as_ref()
                .unwrap()
                .headers
                .contains(&"request.headers.Accept".into())
        );
        assert!(
            app.table
                .as_ref()
                .unwrap()
                .headers
                .contains(&"request.tls.version".into())
        );
        let table = app.table.as_ref().unwrap();
        let column = |name: &str| {
            table
                .headers
                .iter()
                .position(|header| header == name)
                .unwrap()
        };
        assert_eq!(table.rows[0][column("request.headers.Accept")], "[\"*/*\"]");
        assert_eq!(table.rows[0][column("request.tls.version")], "2");

        press(&mut app, KeyCode::Char('t'));
        assert_eq!(app.table_depth, 4);
        assert!(
            app.table
                .as_ref()
                .unwrap()
                .headers
                .contains(&"request.headers.Accept[0]".into())
        );
        let table = app.table.as_ref().unwrap();
        let column = |name: &str| {
            table
                .headers
                .iter()
                .position(|header| header == name)
                .unwrap()
        };
        assert_eq!(
            table.rows[0][column("request.headers.Accept[0]")],
            "\"*/*\""
        );

        for depth in [3, 2, 1] {
            press(&mut app, KeyCode::Esc);
            assert_eq!(app.table_depth, depth);
        }
        press(&mut app, KeyCode::Esc);
        assert!(app.table.is_none());
    }

    #[test]
    fn number_keys_expand_to_exact_depth_and_keep_nearest_visible_selection() {
        let mut app = App::new(
            Document::new(json!({"a": {"b": {"c": {"value": 1}}}, "other": [true]})),
            "test".into(),
        );
        let lines: Vec<_> = app.doc.nodes.iter().map(|n| n.line).collect();
        for depth in 0..=9 {
            press(&mut app, KeyCode::Char(char::from(b'0' + depth as u8)));
            assert!(
                app.rows
                    .iter()
                    .all(|row| app.doc.nodes[row.id].depth <= depth)
            );
            for (id, node) in app
                .doc
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| !n.children.is_empty())
            {
                assert_eq!(app.collapsed.contains(&id), node.depth >= depth);
            }
            assert_eq!(
                app.doc.nodes.iter().map(|n| n.line).collect::<Vec<_>>(),
                lines
            );
        }
        let leaf = app
            .doc
            .nodes
            .iter()
            .position(|n| n.pointer == "/a/b/c/value")
            .unwrap();
        app.rebuild(leaf);
        press(&mut app, KeyCode::Char('2'));
        assert_eq!(app.doc.nodes[app.current_id()].pointer, "/a/b");
        press(&mut app, KeyCode::Char('t'));
        assert!(app.table.is_some());
        press(&mut app, KeyCode::Char('0'));
        assert!(app.table.is_none());
        assert_eq!(app.current_id(), 0);
        assert_eq!(app.rows.len(), 1);
        press(&mut app, KeyCode::Char('9'));
        assert!(app.collapsed.is_empty());
    }

    #[test]
    fn ctrl_q_quits_from_tree_table_and_help_and_escape_returns_to_tree() {
        let mut app = App::new(Document::new(json!({"items": [1, 2]})), "test".into());
        let quit = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL);
        assert!(app.key(quit));
        press(&mut app, KeyCode::Down);
        let selected = app.current_id();
        press(&mut app, KeyCode::Char('t'));
        assert!(app.key(quit));
        app.horizontal = 8;
        assert!(!app.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        assert!(app.table.is_none());
        assert_eq!(app.current_id(), selected);
        assert_eq!(app.horizontal, 0);
        press(&mut app, KeyCode::Char('?'));
        assert!(app.help);
        assert!(app.key(quit));
    }

    #[test]
    fn help_groups_highlight_configured_keys_and_scroll_without_moving_document() {
        let mut app = App::new(
            Document::new(json!((0..80).collect::<Vec<_>>())),
            "test".into(),
        );
        app.configuration
            .key_mappings
            .viewer
            .insert("move_up".into(), vec!["w".into()]);
        let mut terminal = Terminal::new(TestBackend::new(100, 28)).unwrap();
        press(&mut app, KeyCode::Char('?'));
        terminal.draw(|frame| app.draw(frame)).unwrap();
        let lines = app.help_lines(98);
        let keys = lines
            .iter()
            .flat_map(|line| &line.spans)
            .find(|span| span.content == "w")
            .unwrap();
        assert_eq!(keys.style.fg, Some(app.palette().accent));
        assert_eq!(keys.style.bg, Some(app.palette().selected));
        assert!(
            keys.style
                .add_modifier
                .contains(ratatui::style::Modifier::BOLD)
        );
        assert!(
            lines
                .iter()
                .any(|line| line.to_string().contains("MOVE THROUGH ROWS"))
        );
        for tab in 1..=3 {
            press(&mut app, KeyCode::Tab);
            assert_eq!(app.help_tab, tab);
            terminal.draw(|frame| app.draw(frame)).unwrap();
            assert!(app.help);
        }
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.help_tab, 0);
        let mut terminal = Terminal::new(TestBackend::new(40, 12)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert!(app.help_lines(38).iter().all(|line| line.width() <= 38));
        press(&mut app, KeyCode::PageDown);
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert!(app.help_top > 0);
        press(&mut app, KeyCode::End);
        terminal.draw(|frame| app.draw(frame)).unwrap();
        let lines = app.help_lines(38);
        assert_eq!(app.help_top, lines.len() - app.help_page);
        press(&mut app, KeyCode::Home);
        assert_eq!(app.help_top, 0);
        app.mouse_action(Action::Down, None);
        assert_eq!(app.help_top, 1);
        assert_eq!(app.selected, 0);
        press(&mut app, KeyCode::Esc);
        assert!(!app.help);
        assert_eq!(app.selected, 0);
    }

    #[test]
    fn rgb_theme_background_covers_tree_table_help_and_picker_after_switches() {
        let mut app = App::new(
            Document::new(json!([{"value": true}, {"value": false}])),
            "test".into(),
        );
        let mut downloaded = THEMES[0].clone();
        downloaded.id = "base16-background-test".into();
        downloaded.name = "Background Test".into();
        app.catalog.themes.push(downloaded);
        let index = app.catalog.themes.len() - 1;
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        for rgb in [(3, 26, 22), (243, 240, 229)] {
            app.catalog.themes[index].bg = ratatui::style::Color::Rgb(rgb.0, rgb.1, rgb.2);
            app.theme_index = index;
            for table in [false, true] {
                if table {
                    press(&mut app, KeyCode::Char('t'));
                }
                terminal.draw(|frame| app.draw(frame)).unwrap();
                let buffer = terminal.backend().buffer();
                assert_eq!(buffer[(99, 0)].bg, app.palette().bg);
                assert_eq!(buffer[(99, 20)].bg, app.palette().bg);
                press(&mut app, KeyCode::Char('?'));
                terminal.draw(|frame| app.draw(frame)).unwrap();
                assert_eq!(terminal.backend().buffer()[(98, 23)].bg, app.palette().bg);
                press(&mut app, KeyCode::Esc);
                press(&mut app, KeyCode::Char('T'));
                terminal.draw(|frame| app.draw(frame)).unwrap();
                assert_eq!(terminal.backend().buffer()[(79, 24)].bg, app.palette().bg);
                press(&mut app, KeyCode::Esc);
            }
            press(&mut app, KeyCode::Char('t'));
        }
    }

    #[test]
    fn renders_tree_table_help_and_tiny_terminals() {
        let mut app = App::new(
            Document::new(json!({"users": [{"name": "雪", "data": {"city": "Tokyo"}}]})),
            "fixture.json".into(),
        );
        let mut terminal = Terminal::new(TestBackend::new(100, 25)).unwrap();
        terminal.draw(|f| app.draw(f)).unwrap();
        let screen: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(screen.contains("MWT JSON VIEWER"));
        assert!(screen.contains("fixture.json"));
        assert!(screen.contains("depth 0"));
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Char('t'));
        terminal.draw(|f| app.draw(f)).unwrap();
        let screen: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(screen.contains("TABLE"));
        assert!(screen.contains("data"));
        assert!(screen.contains("city"));
        assert!(screen.contains("Tokyo"));
        for (w, h) in [(1, 1), (10, 3), (40, 10)] {
            terminal.resize(Rect::new(0, 0, w, h)).unwrap();
            terminal.draw(|f| app.draw(f)).unwrap();
            app.help = true;
            terminal.draw(|f| app.draw(f)).unwrap();
            app.help = false;
        }
    }

    #[test]
    fn mouse_triangle_toggles_root() {
        let mut app = App::new(Document::new(json!([1, 2])), "test".into());
        let mut terminal = Terminal::new(TestBackend::new(100, 25)).unwrap();
        terminal.draw(|f| app.draw(f)).unwrap();
        app.mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: app.body.x + app.gutter,
            row: app.body.y,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(app.rows.len(), 1);
    }

    #[test]
    fn configured_keys_and_mouse_gestures_drive_actions() {
        let mut app = App::new(
            Document::new(json!({"a": {"b": [1,2,3]}, "c": 4})),
            "test".into(),
        );
        app.configuration
            .key_mappings
            .tree
            .insert("toggle_node".into(), vec!["x".into()]);
        app.configuration
            .key_mappings
            .viewer
            .insert("show_help".into(), vec!["F4".into()]);
        app.configuration
            .mouse_mappings
            .tree
            .insert("select_row".into(), vec!["RightClick".into()]);
        app.configuration
            .mouse_mappings
            .tree
            .insert("toggle_node".into(), vec!["RightDoubleClick".into()]);
        app.configuration.mouse.double_click_ms = 100;
        app.configuration.mouse.scroll_rows = 2;
        app.configuration.validate().unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 25)).unwrap();
        terminal.draw(|f| app.draw(f)).unwrap();
        let original_len = app.rows.len();
        press(&mut app, KeyCode::Char(' '));
        assert_eq!(app.rows.len(), original_len, "old toggle key is unbound");
        press(&mut app, KeyCode::Char('x'));
        assert_eq!(app.rows.len(), 1);
        press(&mut app, KeyCode::Char('x'));
        let mut click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: app.gutter + 8,
            row: app.body.y + 1,
            modifiers: KeyModifiers::NONE,
        };
        let start = Instant::now();
        app.mouse_at(click, start);
        assert_eq!(app.selected, 0, "old left-click selection is unbound");
        click.kind = MouseEventKind::Down(MouseButton::Right);
        app.mouse_at(click, start + Duration::from_millis(100));
        assert_eq!(app.selected, 1);
        let selected = app.current_id();
        app.mouse_at(click, start + Duration::from_millis(250));
        assert!(
            !app.collapsed.contains(&selected),
            "custom timeout prevents a slow double click"
        );
        app.mouse_at(click, start + Duration::from_millis(300));
        assert!(
            app.collapsed.contains(&selected),
            "custom right double click folds the node"
        );
        app.selected = 0;
        app.mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            ..click
        });
        assert_eq!(app.selected, 2, "custom wheel step is applied");
        press(&mut app, KeyCode::Char('?'));
        assert!(!app.help);
        press(&mut app, KeyCode::F(4));
        assert!(app.help);
        terminal.draw(|f| app.draw(f)).unwrap();
        press(&mut app, KeyCode::Tab);
        terminal.draw(|f| app.draw(f)).unwrap();
        let lines = app.help_lines(98);
        let toggle = lines
            .iter()
            .find(|line| line.to_string().contains("Toggle selected container"))
            .unwrap();
        assert!(
            toggle
                .spans
                .iter()
                .any(|span| span.content == "x" && span.style.fg == Some(app.palette().accent))
        );
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Tab);
        let lines = app.help_lines(98);
        let help = lines
            .iter()
            .find(|line| line.to_string().contains("Open this help"))
            .unwrap();
        assert!(
            help.spans
                .iter()
                .any(|span| span.content == "F4" && span.style.fg == Some(app.palette().accent))
        );
    }

    #[test]
    fn left_click_highlights_tree_and_table_rows_without_folding() {
        let mut app = App::new(
            Document::new(json!({"users": [{"name": "Ada"}, {"name": "Grace"}]})),
            "test".into(),
        );
        let mut terminal = Terminal::new(TestBackend::new(100, 25)).unwrap();
        terminal.draw(|f| app.draw(f)).unwrap();
        let rows = app.rows.clone();
        app.mouse_at(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: app.body.x + app.gutter + 8,
                row: app.body.y + 1,
                modifiers: KeyModifiers::NONE,
            },
            Instant::now(),
        );
        assert_eq!(app.selected, 1);
        assert_eq!(app.rows, rows);
        terminal.draw(|f| app.draw(f)).unwrap();
        assert_eq!(
            terminal.backend().buffer()[(0, app.body.y + 1)].bg,
            app.palette().selected
        );
        assert_eq!(
            terminal.backend().buffer()[(0, app.body.y)].bg,
            app.palette().bg
        );
        press(&mut app, KeyCode::Char('t'));
        terminal.draw(|f| app.draw(f)).unwrap();
        app.mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: app.body.x + 2,
            row: app.body.y + 3,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(app.table_selected, 1);
        terminal.draw(|f| app.draw(f)).unwrap();
        assert_eq!(
            terminal.backend().buffer()[(0, app.body.y + 3)].bg,
            app.palette().selected
        );
        assert_eq!(app.rows, rows);
    }

    #[test]
    fn shift_click_toggles_table_and_triangle_double_click_toggles_once() {
        let mut app = App::new(Document::new(json!({"value": 42})), "test".into());
        let mut terminal = Terminal::new(TestBackend::new(100, 25)).unwrap();
        terminal.draw(|f| app.draw(f)).unwrap();
        let original_len = app.rows.len();
        let start = Instant::now();
        let mut click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: app.body.x + app.gutter + 5,
            row: app.body.y,
            modifiers: KeyModifiers::NONE,
        };
        // An ordinary click selects; Shift+left-click opens the table.
        app.mouse_at(click, start);
        assert!(app.table.is_none());
        click.modifiers = KeyModifiers::SHIFT;
        app.mouse_at(click, start + Duration::from_millis(100));
        assert!(app.table.is_some(), "Shift+left-click opens table mode");
        assert_eq!(app.rows.len(), original_len);
        // Shift+left-clicking a scalar table row does not drill into JSON.
        let table_click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: app.body.x + app.gutter + 5,
            row: app.body.y + 2,
            modifiers: KeyModifiers::SHIFT,
        };
        app.mouse_at(table_click, start + Duration::from_millis(700));
        assert!(app.table.is_some(), "a scalar row remains in table mode");
        press(&mut app, KeyCode::Esc);
        assert!(app.table.is_none(), "Esc returns from table mode");
        // A triangle double-click still toggles the fold exactly once.
        click.modifiers = KeyModifiers::NONE;
        click.column = app.body.x + app.gutter;
        app.mouse_at(click, start + Duration::from_millis(1400));
        assert_eq!(app.rows.len(), 1);
        app.mouse_at(click, start + Duration::from_millis(1500));
        assert_eq!(
            app.rows.len(),
            1,
            "second triangle click must not undo the fold"
        );
    }

    #[test]
    fn theme_picker_previews_filters_cancels_and_confirms_without_changing_document() {
        let mut app = App::new(Document::new(json!([{"name": "Ada"}])), "test".into());
        press(&mut app, KeyCode::Char('t'));
        let original_rows = app.rows.clone();
        press(&mut app, KeyCode::Char('T'));
        for c in "nord".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert_eq!(app.theme_index, theme::find("nord").unwrap());
        assert!(app.picker.is_some());
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.theme_index, 0);
        assert!(app.theme_to_save.is_none());
        assert!(app.table.is_some());
        press(&mut app, KeyCode::F(2));
        for c in "dracula".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.theme_to_save, theme::find("dracula"));
        assert!(app.picker.is_none());
        assert!(app.table.is_some());
        assert_eq!(app.rows, original_rows);
        press(&mut app, KeyCode::Char('T'));
        for c in "no-matches".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        press(&mut app, KeyCode::Enter);
        assert!(app.picker.is_some());
        for _ in 0..10 {
            press(&mut app, KeyCode::Backspace);
        }
        press(&mut app, KeyCode::End);
        assert_eq!(app.theme_index, THEMES.len() - 1);
        assert!(app.key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL)));
    }

    #[test]
    fn downloaded_theme_previews_confirms_and_cancels_in_both_views() {
        let mut app = App::new(Document::new(json!([{"name": "Ada"}])), "test".into());
        let mut downloaded = THEMES[0].clone();
        downloaded.id = "base16-gallery-test".into();
        downloaded.name = "Gallery Test".into();
        downloaded.bg = ratatui::style::Color::Indexed(234);
        app.catalog.themes.push(downloaded);
        let downloaded_index = app.catalog.themes.len() - 1;
        let mut terminal = Terminal::new(TestBackend::new(100, 25)).unwrap();
        for table in [false, true] {
            if table {
                press(&mut app, KeyCode::Char('t'));
            }
            press(&mut app, KeyCode::Char('T'));
            for key in "gallery-test".chars() {
                press(&mut app, KeyCode::Char(key));
            }
            assert_eq!(app.theme_index, downloaded_index);
            terminal.draw(|frame| app.draw(frame)).unwrap();
            assert_eq!(
                terminal.backend().buffer()[(0, 0)].bg,
                ratatui::style::Color::Indexed(234)
            );
            press(&mut app, KeyCode::Enter);
            assert_eq!(app.theme_to_save.take(), Some(downloaded_index));
            assert_eq!(
                app.catalog.themes[app.theme_index].id,
                "base16-gallery-test"
            );
            assert_eq!(app.table.is_some(), table);
            press(&mut app, KeyCode::Char('T'));
            for key in "nord".chars() {
                press(&mut app, KeyCode::Char(key));
            }
            assert_eq!(app.theme_index, theme::find("nord").unwrap());
            press(&mut app, KeyCode::Esc);
            assert_eq!(app.theme_index, downloaded_index);
            assert_eq!(app.table.is_some(), table);
        }
    }

    #[test]
    fn all_themes_render_in_both_modes_and_the_picker_fits_small_terminals() {
        let mut app = App::new(
            Document::new(json!({"data": [{"value": 1, "nested": [true, null]}]})),
            "test".into(),
        );
        let mut terminal = Terminal::new(TestBackend::new(100, 25)).unwrap();
        for (index, theme) in THEMES.iter().enumerate() {
            app.theme_index = index;
            for _ in 0..2 {
                terminal.draw(|f| app.draw(f)).unwrap();
                assert_eq!(terminal.backend().buffer()[(0, 0)].bg, theme.bg);
                press(&mut app, KeyCode::Char('t'));
            }
        }
        press(&mut app, KeyCode::Char('T'));
        for (width, height) in [(100, 25), (40, 10), (10, 3), (1, 1)] {
            terminal.resize(Rect::new(0, 0, width, height)).unwrap();
            terminal.draw(|f| app.draw(f)).unwrap();
        }
    }

    #[test]
    fn build_information_stays_visible_beside_a_long_filename_in_both_modes() {
        let mut app = App::new(Document::new(json!([1, 2])), "a".repeat(300));
        let mut terminal = Terminal::new(TestBackend::new(140, 25)).unwrap();
        for _ in 0..2 {
            terminal.draw(|f| app.draw(f)).unwrap();
            let buffer = terminal.backend().buffer();
            let top: String = (0..140).map(|x| buffer[(x, 0)].symbol()).collect();
            assert!(top.starts_with(" ◈ MWT JSON VIEWER "));
            assert!(top.contains(&format!(
                "v{} · built {} (",
                build_info::VERSION,
                build_info::TIMESTAMP
            )));
            assert!(top.ends_with(") "));
            press(&mut app, KeyCode::Char('t'));
        }
    }

    #[test]
    fn navigating_changes_highlight_without_changing_row_text() {
        let mut app = App::new(
            Document::new(json!({"users": [{"name": "雪"}], "enabled": true})),
            "test".into(),
        );
        let mut terminal = Terminal::new(TestBackend::new(100, 25)).unwrap();
        terminal.draw(|f| app.draw(f)).unwrap();
        let original = terminal.backend().buffer().clone();
        let rows = app.rows.clone();
        for key in [KeyCode::Down, KeyCode::Down, KeyCode::Down, KeyCode::Up] {
            let previous_selection = app.selected;
            press(&mut app, key);
            terminal.draw(|f| app.draw(f)).unwrap();
            let current = terminal.backend().buffer();
            for y in app.body.y..app.body.bottom() {
                for x in app.body.x..app.body.right() {
                    assert_eq!(
                        original[(x, y)].symbol(),
                        current[(x, y)].symbol(),
                        "Navigation changed row content at ({x}, {y})"
                    );
                }
            }
            assert_eq!(app.rows, rows);
            assert_ne!(app.selected, previous_selection);
            assert_eq!(
                current[(0, app.body.y + app.selected as u16)].bg,
                app.palette().selected
            );
            assert_eq!(
                current[(0, app.body.y + previous_selection as u16)].bg,
                app.palette().bg
            );
        }
        // Container and leaf controls occupy exactly the same number of cells.
        for marker in [FOLDED, OPEN, LEAF] {
            assert_eq!(marker.width(), 3);
            assert!(!marker.contains('\u{fe0f}'));
        }
    }
}

use crate::{
    build_info,
    config::{Action, Configuration, Gesture},
    document::{Document, TableData, TreeRow, visible_rows},
    highlight,
    theme::{self, THEMES, Theme},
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
    pub horizontal: u16,
    pub table: Option<TableData>,
    pub table_selected: usize,
    pub table_top: usize,
    pub help: bool,
    pub theme_index: usize,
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
            help: false,
            theme_index: 0,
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

    fn palette(&self) -> Theme {
        THEMES[self.theme_index]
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
        let matches = theme::matching(&picker.filter);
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
        if let Some(index) = theme::matching(&picker.filter).get(picker.selected) {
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
        self.horizontal = 0;
        self.rebuild(id);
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
        } else {
            self.apply_action(action);
        }
        false
    }

    fn apply_action(&mut self, action: Action) {
        match action {
            Action::ShowHelp => self.help = true,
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
                    self.table = None;
                } else {
                    self.table = Some(TableData::new(&self.doc, self.current_id()));
                    self.table_selected = 0;
                    self.table_top = 0;
                }
                self.horizontal = 0;
            }
            Action::Back => {
                self.table = None;
                self.horizontal = 0;
            }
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
            return (row < theme::matching(&picker.filter).len())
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
                self.theme_index = theme::matching(&picker.filter)[row];
            }
            None => {}
        }
    }

    fn mouse_action(&mut self, action: Action, target: Option<ClickTarget>) {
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
            self.notice.as_deref().unwrap_or(self.palette().name)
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
                " {} / {} move · {} table · {} themes · {} help · {} quit",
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
            let mut spans = vec![Span::raw("  ".repeat(node.depth))];
            let expandable = !node.children.is_empty();
            let collapsed = self.collapsed.contains(&row.id);
            spans.push(Span::styled(
                if expandable && !row.closing {
                    if collapsed { FOLDED } else { OPEN }
                } else {
                    LEAF
                },
                self.palette().accent,
            ));
            if !row.closing
                && let Some(key) = &node.key
            {
                spans.push(Span::styled(
                    serde_json::to_string(key).unwrap(),
                    self.palette().key,
                ));
                spans.push(Span::raw(": "));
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
            spans.extend(highlight::json(&text, self.palette()).spans);
            if node.comma && (row.closing || collapsed || !expandable) {
                spans.push(Span::raw(","));
            }
            if expandable && collapsed {
                spans.push(Span::styled(
                    format!(
                        "  {} {}",
                        node.children.len(),
                        if value.is_array() { "items" } else { "keys" }
                    ),
                    self.palette().muted,
                ));
            }
            frame.render_widget(
                Paragraph::new(Line::from(spans)).scroll((0, self.horizontal)),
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

        // Flatten columns: a broken-out column contributes one leaf per sub-key.
        let mut leaf_parent = Vec::new();
        let mut leaf_sub: Vec<Option<String>> = Vec::new();
        for (col, sub) in table.sub_headers.iter().enumerate() {
            match sub {
                Some(keys) => {
                    for key in keys {
                        leaf_parent.push(col);
                        leaf_sub.push(Some(key.clone()));
                    }
                }
                None => {
                    leaf_parent.push(col);
                    leaf_sub.push(None);
                }
            }
        }
        // Keep full values; horizontal scrolling reveals even very long raw JSON cells.
        let widths: Vec<usize> = leaf_sub
            .iter()
            .enumerate()
            .map(|(leaf, sub)| {
                let cell = table
                    .rows
                    .iter()
                    .map(|r| r[leaf].width())
                    .max()
                    .unwrap_or(0);
                let header = match sub {
                    Some(key) => key.escape_debug().to_string().width(),
                    None => table.headers[leaf_parent[leaf]]
                        .escape_debug()
                        .to_string()
                        .width(),
                };
                cell.max(header).max(5)
            })
            .collect();
        let content_x = self.body.x + self.gutter;
        let content_width = self.body.width.saturating_sub(self.gutter);

        // First header row: top-level names spanning their nested sub-columns.
        let mut header = vec![];
        let mut leaf = 0;
        for (col, name) in table.headers.iter().enumerate() {
            let count = table.sub_headers[col].as_ref().map_or(1, Vec::len);
            let span_width = widths[leaf..leaf + count].iter().sum::<usize>() + 3 * (count - 1);
            let name = name.escape_debug().to_string();
            header.push(Span::styled(
                format!(
                    "{name}{} │ ",
                    " ".repeat(span_width.saturating_sub(name.width()))
                ),
                Style::default().fg(self.palette().accent).bold(),
            ));
            leaf += count;
        }

        // Second header row: nested keys, blank under unbroken columns.
        let sub_header: Vec<Span> = if table.has_sub_headers() {
            leaf_sub
                .iter()
                .zip(&widths)
                .map(|(sub, width)| {
                    let name = sub
                        .as_deref()
                        .map(|s| s.escape_debug().to_string())
                        .unwrap_or_default();
                    Span::styled(
                        format!(
                            "{name}{} │ ",
                            " ".repeat(width.saturating_sub(name.width()))
                        ),
                        Style::default().fg(self.palette().accent).bold(),
                    )
                })
                .collect()
        } else {
            vec![]
        };

        let mut divider = String::new();
        for width in &widths {
            divider.push_str(&format!("{}─┼─", "─".repeat(*width)));
        }

        if self.body.height > 0 {
            frame.render_widget(
                Paragraph::new("LINE  DEP │").style(Style::default().fg(self.palette().muted)),
                Rect::new(self.body.x, self.body.y, self.gutter, 1),
            );
            frame.render_widget(
                Paragraph::new(Line::from(header)).scroll((0, self.horizontal)),
                Rect::new(content_x, self.body.y, content_width, 1),
            );
        }
        if table.has_sub_headers() && self.body.height > 1 {
            frame.render_widget(
                Paragraph::new(Line::from(sub_header)).scroll((0, self.horizontal)),
                Rect::new(content_x, self.body.y + 1, content_width, 1),
            );
        }
        let divider_y = self.body.y + header_rows;
        if self.body.height > header_rows {
            frame.render_widget(
                Paragraph::new(divider)
                    .style(Style::default().fg(self.palette().selected))
                    .scroll((0, self.horizontal)),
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
            let mut spans = vec![];
            for (cell, width) in cells.iter().zip(&widths) {
                spans.extend(highlight::json(cell, self.palette()).spans);
                spans.push(Span::styled(
                    format!("{} │ ", " ".repeat(width.saturating_sub(cell.width()))),
                    self.palette().muted,
                ));
            }
            frame.render_widget(
                Paragraph::new(Line::from(spans)).scroll((0, self.horizontal)),
                Rect::new(content_x, y, content_width, 1),
            );
        }
    }

    fn draw_theme_picker(&mut self, frame: &mut Frame) {
        let palette = self.palette();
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
        let matches = theme::matching(&picker.filter);
        frame.render_widget(
            Paragraph::new(format!(" Search: {}", picker.filter))
                .style(Style::default().fg(palette.accent)),
            sections[0],
        );
        frame.render_widget(
            Paragraph::new(format!(
                " {} / {} themes · 256 colors",
                matches.len(),
                THEMES.len()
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
                    let theme = THEMES[*index];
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

    fn draw_help(&self, frame: &mut Frame) {
        let area = frame.area();
        let width = 72.min(area.width);
        let height = 21.min(area.height);
        let popup = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
            width,
            height,
        );
        frame.render_widget(Clear, popup);
        let hint = |context: &str, name: &str| self.configuration.key_hint(context, name);
        let text = vec![
            format!(
                "{} / {}  Move up / down",
                hint("viewer", "move_up"),
                hint("viewer", "move_down")
            ),
            format!(
                "{} / {}  Collapse / expand",
                hint("tree", "collapse"),
                hint("tree", "expand")
            ),
            format!("{}  Toggle container", hint("tree", "toggle_node")),
            format!(
                "{}  Select row",
                self.configuration.mouse_hint("tree", "select_row")
            ),
            format!(
                "{}  Toggle table (mouse)",
                self.configuration.mouse_hint("tree", "toggle_table")
            ),
            format!("{}  Toggle table", hint("viewer", "toggle_table")),
            format!("{}  Choose theme", hint("viewer", "choose_theme")),
            format!("{}  Inspect table row", hint("table", "inspect_row")),
            format!(
                "{} / {}  Horizontal scroll",
                hint("viewer", "scroll_left"),
                hint("viewer", "scroll_right")
            ),
            format!(
                "Depth: {}",
                (0..=9)
                    .map(|n| format!("{n}:{}", hint("viewer", &format!("expand_depth_{n}"))))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            format!(
                "{}  Reset horizontal scroll",
                hint("viewer", "reset_scroll")
            ),
            format!(
                "{} / {}  Page up / down",
                hint("viewer", "page_up"),
                hint("viewer", "page_down")
            ),
            format!(
                "{} / {}  First / last row",
                hint("viewer", "first_row"),
                hint("viewer", "last_row")
            ),
            format!(
                "{} / {}  Expand / collapse all",
                hint("tree", "expand_all"),
                hint("tree", "collapse_all")
            ),
            format!("{}  Return to tree / reset scroll", hint("viewer", "back")),
            format!("{}  Quit", hint("global", "quit")),
            "Lines refer to formatted JSON; root depth is 0.".into(),
            format!(
                "{} closes help. Edit configuration.json to remap.",
                hint("help", "close_help")
            ),
        ];
        frame.render_widget(
            Paragraph::new(text.into_iter().map(Line::from).collect::<Vec<_>>())
                .style(
                    Style::default()
                        .fg(self.palette().text)
                        .bg(self.palette().bg),
                )
                .block(
                    Block::default()
                        .title(" Keyboard & mouse ")
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(self.palette().accent)),
                ),
            popup,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};
    use serde_json::json;
    fn press(app: &mut App, key: KeyCode) {
        app.key(KeyEvent::new(key, KeyModifiers::NONE));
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
        let screen: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(screen.contains("x  Toggle container"));
        assert!(screen.contains("F4 help"));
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
        // Shift+left-clicking a table row exits table mode.
        let table_click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: app.body.x + app.gutter + 5,
            row: app.body.y + 2,
            modifiers: KeyModifiers::SHIFT,
        };
        app.mouse_at(table_click, start + Duration::from_millis(700));
        assert!(
            app.table.is_none(),
            "Shift+left-click in table exits table mode"
        );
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

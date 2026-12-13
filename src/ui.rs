use crate::markdown::render_markdown;
use crate::worker::{UiToWorker, WorkerToUi};
use crossterm::{
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event, KeyCode, KeyEventKind, KeyModifiers, KeyboardEnhancementFlags, MouseEventKind,
        PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
    },
    execute,
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Position},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{
        Block, BorderType, Borders, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState,
        Wrap,
    },
    Frame,
};
use std::io;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

const SPINNER_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

enum ChatEntry {
    User(String),
    Thought(String),
    ActionDecision { command: String, approved: bool },
    CommandOutput { command: String, output: String, success: bool },
    Question(String),
    Done(String),
    Assistant(String),
    Error(String),
}

struct InputLayout {
    lines: Vec<String>,
    line_starts: Vec<usize>,
    cursor_row: usize,
    cursor_col: usize,
}

pub struct App {
    cwd: String,
    status_text: String,
    connected: bool,
    busy: bool,
    busy_label: String,
    spinner_idx: usize,
    entries: Vec<ChatEntry>,
    input: String,
    cursor_pos: usize,
    last_input_width: usize,
    history: Vec<String>,
    history_idx: Option<usize>,
    pending_command: Option<String>,
    approval_selected: usize,
    scroll_offset: u16,
    auto_scroll: bool,
    input_scroll: u16,
}

impl App {
    pub fn new(cwd: String) -> Self {
        Self {
            cwd,
            status_text: "Initialisation...".to_string(),
            connected: false,
            busy: false,
            busy_label: String::new(),
            spinner_idx: 0,
            entries: Vec::new(),
            input: String::new(),
            cursor_pos: 0,
            last_input_width: 80,
            history: Vec::new(),
            history_idx: None,
            pending_command: None,
            approval_selected: 0,
            scroll_offset: 0,
            auto_scroll: true,
            input_scroll: 0,
        }
    }

    fn char_len(&self) -> usize {
        self.input.chars().count()
    }

    fn byte_idx(&self, char_idx: usize) -> usize {
        self.input
            .char_indices()
            .nth(char_idx)
            .map(|(i, _)| i)
            .unwrap_or(self.input.len())
    }

    fn insert_char(&mut self, c: char) {
        let b = self.byte_idx(self.cursor_pos);
        self.input.insert(b, c);
        self.cursor_pos += 1;
    }

    fn insert_str(&mut self, s: &str) {
        let normalized = s.replace("\r\n", "\n").replace('\r', "\n");
        let b = self.byte_idx(self.cursor_pos);
        self.input.insert_str(b, &normalized);
        self.cursor_pos += normalized.chars().count();
    }

    fn delete_char_before(&mut self) {
        if self.cursor_pos > 0 {
            let end = self.byte_idx(self.cursor_pos);
            let start = self.byte_idx(self.cursor_pos - 1);
            self.input.replace_range(start..end, "");
            self.cursor_pos -= 1;
        }
    }

    fn delete_char_at(&mut self) {
        if self.cursor_pos < self.char_len() {
            let start = self.byte_idx(self.cursor_pos);
            let end = self.byte_idx(self.cursor_pos + 1);
            self.input.replace_range(start..end, "");
        }
    }

    fn move_word_left(&mut self) {
        let chars: Vec<char> = self.input.chars().collect();
        let mut idx = self.cursor_pos;
        while idx > 0 && chars[idx - 1].is_whitespace() {
            idx -= 1;
        }
        while idx > 0 && !chars[idx - 1].is_whitespace() {
            idx -= 1;
        }
        self.cursor_pos = idx;
    }

    fn move_word_right(&mut self) {
        let chars: Vec<char> = self.input.chars().collect();
        let len = chars.len();
        let mut idx = self.cursor_pos;
        while idx < len && !chars[idx].is_whitespace() {
            idx += 1;
        }
        while idx < len && chars[idx].is_whitespace() {
            idx += 1;
        }
        self.cursor_pos = idx;
    }

    fn delete_word_before(&mut self) {
        let old = self.cursor_pos;
        self.move_word_left();
        let new = self.cursor_pos;
        if new < old {
            let start = self.byte_idx(new);
            let end = self.byte_idx(old);
            self.input.replace_range(start..end, "");
        }
    }

    fn delete_word_after(&mut self) {
        let start_char = self.cursor_pos;
        let chars: Vec<char> = self.input.chars().collect();
        let len = chars.len();
        let mut end_char = start_char;
        while end_char < len && chars[end_char].is_whitespace() {
            end_char += 1;
        }
        while end_char < len && !chars[end_char].is_whitespace() {
            end_char += 1;
        }
        if start_char < end_char {
            let start = self.byte_idx(start_char);
            let end = self.byte_idx(end_char);
            self.input.replace_range(start..end, "");
        }
    }

    fn layout_input(&self, inner_width: usize) -> InputLayout {
        let width = inner_width.max(1);
        let mut lines = Vec::new();
        let mut line_starts = Vec::new();
        let mut current = String::new();
        let mut row_start = 0;
        let mut col = 0;
        let mut cursor_row = 0;
        let mut cursor_col = 0;

        for (idx, ch) in self.input.chars().enumerate() {
            if ch == '\n' {
                if idx == self.cursor_pos {
                    cursor_row = lines.len();
                    cursor_col = col;
                }
                lines.push(std::mem::take(&mut current));
                line_starts.push(row_start);
                row_start = idx + 1;
                col = 0;
            } else {
                if col >= width {
                    lines.push(std::mem::take(&mut current));
                    line_starts.push(row_start);
                    row_start = idx;
                    col = 0;
                }
                if idx == self.cursor_pos {
                    cursor_row = lines.len();
                    cursor_col = col;
                }
                current.push(ch);
                col += 1;
            }
        }

        if self.cursor_pos == self.char_len() {
            if col >= width && !self.input.is_empty() && !self.input.ends_with('\n') {
                lines.push(std::mem::take(&mut current));
                line_starts.push(row_start);
                row_start = self.char_len();
                col = 0;
            }
            cursor_row = lines.len();
            cursor_col = col;
        }

        lines.push(current);
        line_starts.push(row_start);

        InputLayout {
            lines,
            line_starts,
            cursor_row,
            cursor_col,
        }
    }

    fn move_cursor_up(&mut self) -> bool {
        let layout = self.layout_input(self.last_input_width);
        if layout.cursor_row > 0 {
            let target_row = layout.cursor_row - 1;
            let target_len = layout.lines[target_row].chars().count();
            let target_col = layout.cursor_col.min(target_len);
            self.cursor_pos = layout.line_starts[target_row] + target_col;
            true
        } else {
            false
        }
    }

    fn move_cursor_down(&mut self) -> bool {
        let layout = self.layout_input(self.last_input_width);
        if layout.cursor_row + 1 < layout.lines.len() {
            let target_row = layout.cursor_row + 1;
            let target_len = layout.lines[target_row].chars().count();
            let target_col = layout.cursor_col.min(target_len);
            self.cursor_pos = layout.line_starts[target_row] + target_col;
            true
        } else {
            false
        }
    }

    fn move_visual_line_start(&mut self) {
        let layout = self.layout_input(self.last_input_width);
        self.cursor_pos = layout.line_starts[layout.cursor_row];
    }

    fn move_visual_line_end(&mut self) {
        let layout = self.layout_input(self.last_input_width);
        let len = layout.lines[layout.cursor_row].chars().count();
        self.cursor_pos = layout.line_starts[layout.cursor_row] + len;
    }

    fn handle_worker_msg(&mut self, msg: WorkerToUi) {
        match msg {
            WorkerToUi::Status(text, connected) => {
                self.status_text = text;
                self.connected = connected;
            }
            WorkerToUi::Busy(busy, label) => {
                self.busy = busy;
                self.busy_label = label;
            }
            WorkerToUi::Thought(t) => {
                self.entries.push(ChatEntry::Thought(t));
                self.auto_scroll = true;
            }
            WorkerToUi::ActionRequest { command } => {
                self.pending_command = Some(command);
                self.approval_selected = 0;
                self.auto_scroll = true;
            }
            WorkerToUi::CommandOutput {
                command,
                output,
                success,
            } => {
                self.entries.push(ChatEntry::CommandOutput {
                    command,
                    output,
                    success,
                });
                self.auto_scroll = true;
            }
            WorkerToUi::Question(q) => {
                self.entries.push(ChatEntry::Question(q));
                self.auto_scroll = true;
            }
            WorkerToUi::Done(s) => {
                self.entries.push(ChatEntry::Done(s));
                self.auto_scroll = true;
            }
            WorkerToUi::AssistantText(t) => {
                self.entries.push(ChatEntry::Assistant(t));
                self.auto_scroll = true;
            }
            WorkerToUi::Error(e) => {
                self.entries.push(ChatEntry::Error(e));
                self.auto_scroll = true;
            }
        }
    }

    fn build_history_lines(&self) -> Vec<Line<'static>> {
        let mut lines = Vec::new();
        let thought_color = Color::Rgb(192, 196, 204);
        let accent = Color::Rgb(110, 195, 255);
        let dim_border = Color::Rgb(75, 82, 95);

        if self.entries.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(vec![
                Span::styled("  ◆ ", Style::default().fg(accent)),
                Span::styled(
                    "Prêt. Saisis une instruction pour piloter le répertoire courant.",
                    Style::default().fg(Color::Rgb(160, 166, 178)),
                ),
            ]));
            lines.push(Line::from(vec![
                Span::raw("    "),
                Span::styled(
                    "Utilise Ctrl+Entrée (ou Alt+Entrée) pour écrire sur plusieurs lignes.",
                    Style::default().fg(Color::DarkGray),
                ),
            ]));
            lines.push(Line::from(""));
        }

        for entry in &self.entries {
            match entry {
                ChatEntry::User(text) => {
                    lines.push(Line::from(vec![
                        Span::styled("╭─ ", Style::default().fg(accent)),
                        Span::styled(
                            "VOUS",
                            Style::default()
                                .fg(accent)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ]));
                    for l in text.lines() {
                        lines.push(Line::from(vec![
                            Span::styled("│ ", Style::default().fg(accent)),
                            Span::styled(
                                l.to_string(),
                                Style::default()
                                    .fg(Color::White)
                                    .add_modifier(Modifier::BOLD),
                            ),
                        ]));
                    }
                    lines.push(Line::from(Span::styled("╰─", Style::default().fg(accent))));
                    lines.push(Line::from(""));
                }
                ChatEntry::Thought(text) => {
                    lines.push(Line::from(vec![
                        Span::styled("  ┆ ", Style::default().fg(dim_border)),
                        Span::styled(
                            "Réflexion",
                            Style::default()
                                .fg(thought_color)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ]));
                    for l in text.lines() {
                        lines.push(Line::from(vec![
                            Span::styled("  ┆ ", Style::default().fg(dim_border)),
                            Span::styled(
                                l.to_string(),
                                Style::default()
                                    .fg(thought_color)
                                    .add_modifier(Modifier::ITALIC),
                            ),
                        ]));
                    }
                    lines.push(Line::from(""));
                }
                ChatEntry::ActionDecision { command, approved } => {
                    if *approved {
                        lines.push(Line::from(vec![
                            Span::styled(
                                "  ✔ Exécution autorisée : ",
                                Style::default()
                                    .fg(Color::Green)
                                    .add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(
                                command.clone(),
                                Style::default().fg(Color::Rgb(200, 235, 205)),
                            ),
                        ]));
                    } else {
                        lines.push(Line::from(vec![
                            Span::styled(
                                "  ✘ Exécution refusée   : ",
                                Style::default()
                                    .fg(Color::Red)
                                    .add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(
                                command.clone(),
                                Style::default()
                                    .fg(Color::Rgb(235, 180, 180))
                                    .add_modifier(Modifier::CROSSED_OUT),
                            ),
                        ]));
                        lines.push(Line::from(""));
                    }
                }
                ChatEntry::CommandOutput {
                    command,
                    output,
                    success,
                } => {
                    let status_color = if *success { Color::Green } else { Color::Red };
                    let status_tag = if *success { "OK" } else { "ERR" };
                    lines.push(Line::from(vec![
                        Span::styled("  ┌─ ", Style::default().fg(dim_border)),
                        Span::styled(
                            format!("[{}] ", status_tag),
                            Style::default()
                                .fg(status_color)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            command.clone(),
                            Style::default()
                                .fg(Color::Yellow)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ]));
                    for l in output.lines() {
                        lines.push(Line::from(vec![
                            Span::styled("  │ ", Style::default().fg(dim_border)),
                            Span::styled(
                                l.to_string(),
                                Style::default().fg(Color::Rgb(178, 184, 196)),
                            ),
                        ]));
                    }
                    lines.push(Line::from(Span::styled(
                        "  └─",
                        Style::default().fg(dim_border),
                    )));
                    lines.push(Line::from(""));
                }
                ChatEntry::Question(q) => {
                    lines.push(Line::from(vec![
                        Span::styled("◆ ", Style::default().fg(Color::Magenta)),
                        Span::styled(
                            "Question de l'agent",
                            Style::default()
                                .fg(Color::Magenta)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ]));
                    lines.extend(render_markdown(q, "  "));
                    lines.push(Line::from(""));
                }
                ChatEntry::Done(summary) => {
                    lines.push(Line::from(vec![
                        Span::styled("╭─ ", Style::default().fg(Color::Green)),
                        Span::styled(
                            "✔ RÉSUMÉ FINAL",
                            Style::default()
                                .fg(Color::Green)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ]));
                    for md_line in render_markdown(summary, "") {
                        let mut row_spans =
                            vec![Span::styled("│ ", Style::default().fg(Color::Green))];
                        row_spans.extend(md_line.spans);
                        lines.push(Line::from(row_spans));
                    }
                    lines.push(Line::from(Span::styled(
                        "╰─",
                        Style::default().fg(Color::Green),
                    )));
                    lines.push(Line::from(""));
                }
                ChatEntry::Assistant(text) => {
                    lines.extend(render_markdown(text, "  "));
                    lines.push(Line::from(""));
                }
                ChatEntry::Error(err) => {
                    lines.push(Line::from(vec![
                        Span::styled(
                            "  ✘ Erreur : ",
                            Style::default()
                                .fg(Color::Red)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(err.clone(), Style::default().fg(Color::Red)),
                    ]));
                    lines.push(Line::from(""));
                }
            }
        }

        if self.busy {
            let frame = SPINNER_FRAMES[self.spinner_idx % SPINNER_FRAMES.len()];
            lines.push(Line::from(vec![
                Span::styled(
                    format!("  {} ", frame),
                    Style::default()
                        .fg(accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(self.busy_label.clone(), Style::default().fg(accent)),
            ]));
        }

        lines
    }

    fn render(&mut self, f: &mut Frame) {
        let area = f.area();
        let has_approval = self.pending_command.is_some();

        let inner_input_width = area.width.saturating_sub(5).max(1) as usize;
        self.last_input_width = inner_input_width;

        let layout = self.layout_input(inner_input_width);
        let max_input_lines = ((area.height / 3).max(3)).min(10);
        let visible_input_lines = (layout.lines.len() as u16).clamp(1, max_input_lines);
        let input_box_height = visible_input_lines + 2;
        let approval_height = if has_approval { 6 } else { 0 };

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Min(5),
                Constraint::Length(approval_height),
                Constraint::Length(input_box_height),
                Constraint::Length(1),
            ])
            .split(area);

        // 1. En-tête épuré
        let accent = Color::Rgb(110, 195, 255);
        let (dot, dot_color) = if self.connected {
            ("● ", Color::Green)
        } else {
            ("○ ", Color::Yellow)
        };
        let header = Paragraph::new(Line::from(vec![
            Span::styled(
                " ◆ OMNI-AGENT ",
                Style::default()
                    .fg(Color::Black)
                    .bg(accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(dot, Style::default().fg(dot_color)),
            Span::styled(&self.status_text, Style::default().fg(Color::White)),
            Span::styled("  │  ", Style::default().fg(Color::DarkGray)),
            Span::styled(&self.cwd, Style::default().fg(Color::Rgb(165, 172, 185))),
        ]))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(Color::Rgb(75, 82, 95))),
        );
        f.render_widget(header, chunks[0]);

        // 2. Fil de discussion + Scrollbar
        let history_lines = self.build_history_lines();
        let avail_width = chunks[1].width.saturating_sub(2).max(1) as usize;
        let estimated_total_rows: u16 = history_lines
            .iter()
            .map(|l| {
                let w = l.width();
                ((w.max(1) + avail_width - 1) / avail_width) as u16
            })
            .sum();

        let visible_height = chunks[1].height.saturating_sub(1);
        let max_scroll = estimated_total_rows.saturating_sub(visible_height);

        let next_scroll = if self.auto_scroll {
            max_scroll
        } else {
            self.scroll_offset.min(max_scroll)
        };

        let history_widget = Paragraph::new(Text::from(history_lines))
            .wrap(Wrap { trim: false })
            .scroll((next_scroll, 0));
        f.render_widget(history_widget, chunks[1]);
        self.scroll_offset = next_scroll;

        if max_scroll > 0 {
            let mut sb_state =
                ScrollbarState::new(max_scroll as usize).position(self.scroll_offset as usize);
            let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(Some("↑"))
                .end_symbol(Some("↓"));
            f.render_stateful_widget(scrollbar, chunks[1], &mut sb_state);
        }

        // 3. Carte d'approbation (boutons radio style HTML)
        if let Some(cmd) = &self.pending_command {
            let (radio_yes, yes_radio_style, yes_label_style) = if self.approval_selected == 0 {
                (
                    "  ◉  ",
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD),
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                (
                    "  ○  ",
                    Style::default().fg(Color::DarkGray),
                    Style::default().fg(Color::Rgb(160, 166, 178)),
                )
            };

            let (radio_no, no_radio_style, no_label_style) = if self.approval_selected == 1 {
                (
                    "  ◉  ",
                    Style::default()
                        .fg(Color::Red)
                        .add_modifier(Modifier::BOLD),
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                (
                    "  ○  ",
                    Style::default().fg(Color::DarkGray),
                    Style::default().fg(Color::Rgb(160, 166, 178)),
                )
            };

            let approval = Paragraph::new(vec![
                Line::from(vec![
                    Span::styled(
                        " Commande : ",
                        Style::default().fg(Color::Rgb(190, 190, 190)),
                    ),
                    Span::styled(
                        format!(" {} ", cmd),
                        Style::default()
                            .fg(Color::Yellow)
                            .bg(Color::Rgb(35, 39, 48))
                            .add_modifier(Modifier::BOLD),
                    ),
                ]),
                Line::from(""),
                Line::from(vec![
                    Span::styled(radio_yes, yes_radio_style),
                    Span::styled("Oui, exécuter cette commande", yes_label_style),
                    Span::styled("  (Entrée / o)", Style::default().fg(Color::DarkGray)),
                ]),
                Line::from(vec![
                    Span::styled(radio_no, no_radio_style),
                    Span::styled("Non, refuser la commande", no_label_style),
                    Span::styled("      (Échap / n)", Style::default().fg(Color::DarkGray)),
                ]),
            ])
            .block(
                Block::default()
                    .title(" Autorisation requise (↑/↓ pour choisir) ")
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(Style::default().fg(Color::Yellow)),
            );
            f.render_widget(approval, chunks[2]);
        }

        // 4. Zone de saisie multi-ligne avec curseur et scrollbar latérale
        let border_color = if self.pending_command.is_some() || self.busy {
            Color::Rgb(75, 82, 95)
        } else {
            accent
        };

        let total_input_rows = layout.lines.len() as u16;
        let cursor_row_u16 = layout.cursor_row as u16;
        if cursor_row_u16 < self.input_scroll {
            self.input_scroll = cursor_row_u16;
        } else if cursor_row_u16 >= self.input_scroll + visible_input_lines {
            self.input_scroll = cursor_row_u16 + 1 - visible_input_lines;
        }

        let input_render_lines: Vec<Line<'static>> = if self.input.is_empty() {
            vec![Line::from(vec![
                Span::styled(
                    "❯ ",
                    Style::default()
                        .fg(accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    "Écris ton prompt ici (Ctrl+Entrée pour nouvelle ligne)...",
                    Style::default().fg(Color::DarkGray),
                ),
            ])]
        } else {
            layout
                .lines
                .iter()
                .enumerate()
                .map(|(i, line_str)| {
                    let prefix = if i == 0 { "❯ " } else { "  " };
                    Line::from(vec![
                        Span::styled(
                            prefix.to_string(),
                            Style::default()
                                .fg(accent)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(line_str.clone(), Style::default().fg(Color::White)),
                    ])
                })
                .collect()
        };

        let title_hint = if total_input_rows > 1 {
            format!(" Ligne {}/{} ", layout.cursor_row + 1, total_input_rows)
        } else {
            String::new()
        };

        let input_widget = Paragraph::new(Text::from(input_render_lines))
            .scroll((self.input_scroll, 0))
            .block(
                Block::default()
                    .title(title_hint)
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(Style::default().fg(border_color)),
            );
        f.render_widget(input_widget, chunks[3]);

        if total_input_rows > visible_input_lines {
            let max_in_scroll = total_input_rows.saturating_sub(visible_input_lines);
            let mut in_sb_state =
                ScrollbarState::new(max_in_scroll as usize).position(self.input_scroll as usize);
            let in_scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None);
            f.render_stateful_widget(in_scrollbar, chunks[3], &mut in_sb_state);
        }

        if !self.busy && self.pending_command.is_none() {
            let cx = chunks[3].x + 3 + (layout.cursor_col as u16);
            let cy = chunks[3].y + 1 + (cursor_row_u16.saturating_sub(self.input_scroll));
            if cx < chunks[3].x + chunks[3].width.saturating_sub(1)
                && cy < chunks[3].y + chunks[3].height.saturating_sub(1)
            {
                f.set_cursor_position(Position::new(cx, cy));
            }
        }

        // 5. Barre de raccourcis
        let footer = Paragraph::new(Line::from(Span::styled(
            " Entrée: envoyer • Ctrl+Entrée / Alt+Entrée: ligne • ↑/↓: naviguer lignes • Ctrl+P/N: historique • Molette/PgUp/PgDn: défiler • Ctrl+C: quitter",
            Style::default().fg(Color::DarkGray),
        )));
        f.render_widget(footer, chunks[4]);
    }

    fn resolve_approval(&mut self, approved: bool, tx: &Sender<UiToWorker>) {
        if let Some(cmd) = self.pending_command.take() {
            self.entries.push(ChatEntry::ActionDecision {
                command: cmd,
                approved,
            });
            self.auto_scroll = true;
            let _ = tx.send(UiToWorker::ConfirmAction(approved));
        }
    }
}

pub fn run_tui(cwd: String, tx: Sender<UiToWorker>, rx: Receiver<WorkerToUi>) -> io::Result<()> {
    let mut terminal = ratatui::init();
    execute!(io::stdout(), EnableMouseCapture, EnableBracketedPaste)?;
    let enhanced_keys = execute!(
        io::stdout(),
        PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
    )
    .is_ok();

    let mut app = App::new(cwd);
    let mut last_tick = Instant::now();

    let res = loop {
        while let Ok(msg) = rx.try_recv() {
            app.handle_worker_msg(msg);
        }

        terminal.draw(|f| app.render(f))?;

        let timeout = Duration::from_millis(80).saturating_sub(last_tick.elapsed());
        if event::poll(timeout)? {
            match event::read()? {
                Event::Paste(pasted) => {
                    if !app.busy && app.pending_command.is_none() {
                        app.insert_str(&pasted);
                    }
                }
                Event::Mouse(mouse) => match mouse.kind {
                    MouseEventKind::ScrollUp => {
                        app.auto_scroll = false;
                        app.scroll_offset = app.scroll_offset.saturating_sub(3);
                    }
                    MouseEventKind::ScrollDown => {
                        app.scroll_offset = app.scroll_offset.saturating_add(3);
                    }
                    _ => {}
                },
                Event::Key(key) => {
                    if key.kind != KeyEventKind::Press {
                        continue;
                    }

                    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
                    let alt = key.modifiers.contains(KeyModifiers::ALT);
                    let shift = key.modifiers.contains(KeyModifiers::SHIFT);

                    if ctrl && key.code == KeyCode::Char('c') {
                        let _ = tx.send(UiToWorker::Quit);
                        break Ok(());
                    }

                    // Défilement du fil de discussion
                    match key.code {
                        KeyCode::PageUp => {
                            app.auto_scroll = false;
                            app.scroll_offset = app.scroll_offset.saturating_sub(6);
                            continue;
                        }
                        KeyCode::PageDown => {
                            app.scroll_offset = app.scroll_offset.saturating_add(6);
                            continue;
                        }
                        KeyCode::Up if ctrl => {
                            app.auto_scroll = false;
                            app.scroll_offset = app.scroll_offset.saturating_sub(2);
                            continue;
                        }
                        KeyCode::Down if ctrl => {
                            app.scroll_offset = app.scroll_offset.saturating_add(2);
                            continue;
                        }
                        _ => {}
                    }

                    // Mode approbation commande
                    if app.pending_command.is_some() {
                        match key.code {
                            KeyCode::Up | KeyCode::Down | KeyCode::Tab => {
                                app.approval_selected = 1 - app.approval_selected;
                            }
                            KeyCode::Enter => {
                                let approved = app.approval_selected == 0;
                                app.resolve_approval(approved, &tx);
                            }
                            KeyCode::Char('1') | KeyCode::Char('o') | KeyCode::Char('y') => {
                                app.resolve_approval(true, &tx);
                            }
                            KeyCode::Char('2') | KeyCode::Char('n') | KeyCode::Esc => {
                                app.resolve_approval(false, &tx);
                            }
                            _ => {}
                        }
                        continue;
                    }

                    if app.busy {
                        continue;
                    }

                    match key.code {
                        // Saut de ligne : Ctrl+Entrée, Alt+Entrée, Shift+Entrée ou Ctrl+J
                        KeyCode::Enter if ctrl || alt || shift => {
                            app.insert_char('\n');
                        }
                        KeyCode::Char('j') if ctrl => {
                            app.insert_char('\n');
                        }
                        KeyCode::Enter => {
                            let trimmed = app.input.trim().to_string();
                            if trimmed.is_empty() {
                                continue;
                            }
                            app.input.clear();
                            app.cursor_pos = 0;
                            app.input_scroll = 0;
                            app.history_idx = None;

                            if trimmed == "/quit" || trimmed == "/exit" {
                                let _ = tx.send(UiToWorker::Quit);
                                break Ok(());
                            }
                            if trimmed == "/clear" {
                                app.entries.clear();
                                app.scroll_offset = 0;
                                continue;
                            }

                            app.history.push(trimmed.clone());
                            app.entries.push(ChatEntry::User(trimmed.clone()));
                            app.auto_scroll = true;
                            let _ = tx.send(UiToWorker::UserPrompt(trimmed));
                        }
                        KeyCode::Left if ctrl => app.move_word_left(),
                        KeyCode::Right if ctrl => app.move_word_right(),
                        KeyCode::Left => {
                            app.cursor_pos = app.cursor_pos.saturating_sub(1);
                        }
                        KeyCode::Right => {
                            if app.cursor_pos < app.char_len() {
                                app.cursor_pos += 1;
                            }
                        }
                        KeyCode::Up => {
                            if !app.move_cursor_up()
                                && !app.history.is_empty()
                                && (app.input.is_empty() || app.history_idx.is_some())
                            {
                                let idx = match app.history_idx {
                                    Some(i) => i.saturating_sub(1),
                                    None => app.history.len() - 1,
                                };
                                app.history_idx = Some(idx);
                                app.input = app.history[idx].clone();
                                app.cursor_pos = app.char_len();
                            }
                        }
                        KeyCode::Down => {
                            if !app.move_cursor_down() {
                                if let Some(i) = app.history_idx {
                                    if i + 1 < app.history.len() {
                                        app.history_idx = Some(i + 1);
                                        app.input = app.history[i + 1].clone();
                                        app.cursor_pos = app.char_len();
                                    } else {
                                        app.history_idx = None;
                                        app.input.clear();
                                        app.cursor_pos = 0;
                                    }
                                }
                            }
                        }
                        KeyCode::Home => app.move_visual_line_start(),
                        KeyCode::End => app.move_visual_line_end(),
                        KeyCode::Backspace if ctrl || alt => app.delete_word_before(),
                        KeyCode::Backspace => app.delete_char_before(),
                        KeyCode::Delete if ctrl || alt => app.delete_word_after(),
                        KeyCode::Delete => app.delete_char_at(),
                        KeyCode::Char('w') if ctrl => app.delete_word_before(),
                        KeyCode::Char('u') if ctrl => {
                            app.input.clear();
                            app.cursor_pos = 0;
                            app.input_scroll = 0;
                        }
                        KeyCode::Char('p') if ctrl && !app.history.is_empty() => {
                            let idx = match app.history_idx {
                                Some(i) => i.saturating_sub(1),
                                None => app.history.len() - 1,
                            };
                            app.history_idx = Some(idx);
                            app.input = app.history[idx].clone();
                            app.cursor_pos = app.char_len();
                        }
                        KeyCode::Char('n') if ctrl && !app.history.is_empty() => {
                            if let Some(i) = app.history_idx {
                                if i + 1 < app.history.len() {
                                    app.history_idx = Some(i + 1);
                                    app.input = app.history[i + 1].clone();
                                    app.cursor_pos = app.char_len();
                                } else {
                                    app.history_idx = None;
                                    app.input.clear();
                                    app.cursor_pos = 0;
                                }
                            }
                        }
                        KeyCode::Char(c) if !ctrl => {
                            app.insert_char(c);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        if last_tick.elapsed() >= Duration::from_millis(80) {
            app.spinner_idx = app.spinner_idx.wrapping_add(1);
            last_tick = Instant::now();
        }
    };

    if enhanced_keys {
        let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
    }
    let _ = execute!(io::stdout(), DisableMouseCapture, DisableBracketedPaste);
    ratatui::restore();
    res
}
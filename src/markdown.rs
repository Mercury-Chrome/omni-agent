use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

const BODY_COLOR: Color = Color::Rgb(195, 202, 214);
const BOLD_COLOR: Color = Color::Rgb(255, 255, 255);
const ITALIC_COLOR: Color = Color::Rgb(170, 212, 255);
const CODE_FG: Color = Color::Rgb(255, 212, 110);
const CODE_BG: Color = Color::Rgb(36, 41, 52);

pub fn render_markdown(md: &str, indent: &str) -> Vec<Line<'static>> {
    let normalized = md
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', "    ")
        .replace('\u{00A0}', " ");

    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut in_code_block = false;
    let mut pending_blank = false;
    let mut prev_was_list_item = false;
    let base_style = Style::default().fg(BODY_COLOR);

    for raw_line in normalized.lines() {
        let trimmed = raw_line.trim_start();

        // Blocs de code ```
        if let Some(rest) = trimmed.strip_prefix("```") {
            if pending_blank && !lines.is_empty() {
                lines.push(Line::from(""));
            }
            pending_blank = false;
            prev_was_list_item = false;

            if !in_code_block {
                in_code_block = true;
                let lang = rest.trim();
                let label = if lang.is_empty() {
                    " code ".to_string()
                } else {
                    format!(" {} ", lang)
                };
                lines.push(Line::from(vec![
                    Span::raw(indent.to_string()),
                    Span::styled("┌─", Style::default().fg(Color::DarkGray)),
                    Span::styled(
                        label,
                        Style::default()
                            .fg(CODE_FG)
                            .bg(CODE_BG)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]));
            } else {
                in_code_block = false;
                lines.push(Line::from(vec![
                    Span::raw(indent.to_string()),
                    Span::styled("└─", Style::default().fg(Color::DarkGray)),
                ]));
            }
            continue;
        }

        if in_code_block {
            lines.push(Line::from(vec![
                Span::raw(indent.to_string()),
                Span::styled("│ ", Style::default().fg(Color::DarkGray)),
                Span::styled(
                    format!(" {} ", raw_line),
                    Style::default().fg(Color::Rgb(220, 228, 238)).bg(CODE_BG),
                ),
            ]));
            continue;
        }

        // Compresse les lignes vides et empêche les sauts entre items de liste
        if trimmed.is_empty() {
            if !lines.is_empty() {
                pending_blank = true;
            }
            continue;
        }

        // Listes à puces (- , * , + ) avec tabulations par niveau
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            if pending_blank && !prev_was_list_item && !lines.is_empty() {
                lines.push(Line::from(""));
            }
            pending_blank = false;
            prev_was_list_item = true;

            let leading_spaces = raw_line.len() - trimmed.len();
            let level = leading_spaces / 2;
            let tab_indent = "    ".repeat(level);
            let bullet = match level {
                0 => "• ",
                1 => "◦ ",
                _ => "▪ ",
            };

            let mut spans = vec![
                Span::raw(format!("{}{}", indent, tab_indent)),
                Span::styled(
                    bullet.to_string(),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
            ];
            spans.extend(parse_inline_spans(item, base_style));
            lines.push(Line::from(spans));
            continue;
        }

        // Listes numérotées (1. , 2. , 1) , 2) , ...) avec tabulations par niveau
        if let Some((num_prefix, rest)) = split_numbered_list(trimmed) {
            if pending_blank && !prev_was_list_item && !lines.is_empty() {
                lines.push(Line::from(""));
            }
            pending_blank = false;
            prev_was_list_item = true;

            let leading_spaces = raw_line.len() - trimmed.len();
            let level = leading_spaces / 2;
            let tab_indent = "    ".repeat(level);
            let mut spans = vec![
                Span::raw(format!("{}{}", indent, tab_indent)),
                Span::styled(
                    format!("{} ", num_prefix),
                    Style::default()
                        .fg(Color::LightCyan)
                        .add_modifier(Modifier::BOLD),
                ),
            ];
            spans.extend(parse_inline_spans(rest, base_style));
            lines.push(Line::from(spans));
            continue;
        }

        if pending_blank && !lines.is_empty() {
            lines.push(Line::from(""));
        }
        pending_blank = false;
        prev_was_list_item = false;

        // Titres Markdown
        if let Some(h) = trimmed.strip_prefix("### ") {
            let mut spans = vec![
                Span::raw(indent.to_string()),
                Span::styled("▸ ", Style::default().fg(Color::Cyan)),
            ];
            spans.extend(parse_inline_spans(
                h,
                Style::default()
                    .fg(Color::LightCyan)
                    .add_modifier(Modifier::BOLD),
            ));
            lines.push(Line::from(spans));
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("## ") {
            let mut spans = vec![Span::raw(indent.to_string())];
            spans.extend(parse_inline_spans(
                h,
                Style::default()
                    .fg(Color::LightCyan)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            ));
            lines.push(Line::from(spans));
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("# ") {
            let mut spans = vec![Span::raw(indent.to_string())];
            spans.extend(parse_inline_spans(
                &h.to_uppercase(),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ));
            lines.push(Line::from(spans));
            continue;
        }

        // Citations >
        if let Some(quote) = trimmed.strip_prefix("> ") {
            let mut spans = vec![
                Span::raw(indent.to_string()),
                Span::styled("▎ ", Style::default().fg(Color::Magenta)),
            ];
            spans.extend(parse_inline_spans(
                quote,
                Style::default()
                    .fg(ITALIC_COLOR)
                    .add_modifier(Modifier::ITALIC),
            ));
            lines.push(Line::from(spans));
            continue;
        }

        // Paragraphe standard
        let mut spans = vec![Span::raw(indent.to_string())];
        spans.extend(parse_inline_spans(trimmed, base_style));
        lines.push(Line::from(spans));
    }

    while matches!(lines.last(), Some(l) if l.width() == 0) {
        lines.pop();
    }

    lines
}

fn split_numbered_list(s: &str) -> Option<(&str, &str)> {
    let sep_pos = s.find(". ").or_else(|| s.find(") "))?;
    if sep_pos == 0 || !s[..sep_pos].chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((&s[..=sep_pos], &s[sep_pos + 2..]))
}

fn parse_inline_spans(text: &str, base_style: Style) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut buf = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        // Double backticks ``...``
        if i + 1 < chars.len() && chars[i] == '`' && chars[i + 1] == '`' {
            if let Some(end) = (i + 2..chars.len().saturating_sub(1))
                .find(|&j| chars[j] == '`' && chars[j + 1] == '`')
            {
                if !buf.is_empty() {
                    spans.push(Span::styled(std::mem::take(&mut buf), base_style));
                }
                let code_str: String = chars[i + 2..end].iter().collect();
                spans.push(Span::styled(
                    format!(" {} ", code_str.trim()),
                    Style::default()
                        .fg(CODE_FG)
                        .bg(CODE_BG)
                        .add_modifier(Modifier::BOLD),
                ));
                i = end + 2;
                continue;
            }
        }

        // Simple backtick `...`
        if chars[i] == '`' {
            if let Some(end) = chars[i + 1..].iter().position(|&c| c == '`') {
                if !buf.is_empty() {
                    spans.push(Span::styled(std::mem::take(&mut buf), base_style));
                }
                let code_str: String = chars[i + 1..i + 1 + end].iter().collect();
                spans.push(Span::styled(
                    format!(" {} ", code_str),
                    Style::default().fg(CODE_FG).bg(CODE_BG),
                ));
                i += end + 2;
                continue;
            }
        }

        // Gras + Italique ***...***
        if i + 2 < chars.len() && chars[i] == '*' && chars[i + 1] == '*' && chars[i + 2] == '*' {
            if let Some(end) = (i + 3..chars.len().saturating_sub(2))
                .find(|&j| chars[j] == '*' && chars[j + 1] == '*' && chars[j + 2] == '*')
            {
                if end > i + 3 {
                    if !buf.is_empty() {
                        spans.push(Span::styled(std::mem::take(&mut buf), base_style));
                    }
                    let inner: String = chars[i + 3..end].iter().collect();
                    let style = base_style
                        .fg(BOLD_COLOR)
                        .add_modifier(Modifier::BOLD | Modifier::ITALIC);
                    spans.extend(parse_inline_spans(&inner, style));
                    i = end + 3;
                    continue;
                }
            }
        }

        // Gras **...**
        if i + 1 < chars.len() && chars[i] == '*' && chars[i + 1] == '*' {
            if let Some(end) = (i + 2..chars.len().saturating_sub(1))
                .find(|&j| chars[j] == '*' && chars[j + 1] == '*')
            {
                if end > i + 2 {
                    if !buf.is_empty() {
                        spans.push(Span::styled(std::mem::take(&mut buf), base_style));
                    }
                    let inner: String = chars[i + 2..end].iter().collect();
                    let bold_style = base_style.fg(BOLD_COLOR).add_modifier(Modifier::BOLD);
                    spans.extend(parse_inline_spans(&inner, bold_style));
                    i = end + 2;
                    continue;
                }
            }
        }

        // Italique *...*
        if chars[i] == '*' {
            if let Some(end) = chars[i + 1..].iter().position(|&c| c == '*') {
                if end > 0 {
                    if !buf.is_empty() {
                        spans.push(Span::styled(std::mem::take(&mut buf), base_style));
                    }
                    let inner: String = chars[i + 1..i + 1 + end].iter().collect();
                    let italic_style = base_style.add_modifier(Modifier::ITALIC);
                    spans.extend(parse_inline_spans(&inner, italic_style));
                    i += end + 2;
                    continue;
                }
            }
        }

        // Italique _..._ aux frontières de mots
        if chars[i] == '_' {
            let prev_ok = i == 0 || !chars[i - 1].is_alphanumeric();
            if prev_ok {
                if let Some(end) = chars[i + 1..].iter().position(|&c| c == '_') {
                    let close_idx = i + 1 + end;
                    let next_ok =
                        close_idx + 1 >= chars.len() || !chars[close_idx + 1].is_alphanumeric();
                    if end > 0 && next_ok {
                        if !buf.is_empty() {
                            spans.push(Span::styled(std::mem::take(&mut buf), base_style));
                        }
                        let inner: String = chars[i + 1..close_idx].iter().collect();
                        let italic_style = base_style.add_modifier(Modifier::ITALIC);
                        spans.extend(parse_inline_spans(&inner, italic_style));
                        i = close_idx + 1;
                        continue;
                    }
                }
            }
        }

        buf.push(chars[i]);
        i += 1;
    }

    if !buf.is_empty() {
        spans.push(Span::styled(buf, base_style));
    }

    spans
}
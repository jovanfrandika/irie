//! Rendering.

use crate::api::{Device, Track, fmt_ms};
use crate::app::{App, Item, Page, PageKind, Pane, SaveForm, Tab};
use crate::explore::List;
use crate::i18n::{pad, tr, trf, width};
use crate::theme::{halftone_cell, th};
use crate::visualizer::Mode;
use ratatui::{
    Frame,
    buffer::{Buffer, CellDiffOption, CellWidth},
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Modifier, Style, Stylize},
    symbols::Marker,
    text::{Line, Span},
    widgets::{
        Block, BorderType, Borders, Cell, Clear, LineGauge, Paragraph, Row, Table, TableState,
        Tabs, Widget, Wrap,
        canvas::{Canvas, Line as CLine},
    },
};

fn block(title: impl std::fmt::Display) -> Block<'static> {
    Block::default()
        .style(Style::new().bg(th().bg).fg(th().fg))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(th().border))
        .title(Span::styled(
            format!(" {title} "),
            Style::new().fg(th().accent).bold(),
        ))
}

fn highlight() -> Style {
    Style::new()
        .bg(th().sel_bg)
        .fg(th().sel_fg)
        .add_modifier(Modifier::BOLD)
}

/// Green → gold → red, by height fraction 0..1.
fn rasta(t: f32) -> Color {
    if th().halftone {
        return th().fg;
    }
    let lerp = |a: Color, b: Color, t: f32| {
        let (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) = (a, b) else {
            return a;
        };
        let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
        Color::Rgb(m(r1, r2), m(g1, g2), m(b1, b2))
    };
    if t < 0.55 {
        lerp(th().accent, th().gold, t / 0.55)
    } else {
        lerp(th().gold, th().red, (t - 0.55) / 0.45)
    }
}

fn popup(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width.saturating_sub(4));
    let h = h.min(area.height.saturating_sub(2));
    Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    draw_screen(f, app);
    repaint_halves(f.buffer_mut(), &mut app.wide);
}

/// Covering half of a double-width character (Korean, Japanese, Chinese)
/// makes the terminal blank its other half in the terminal's own background
/// color. ratatui doesn't notice when that cell was meant to be blank anyway,
/// so have it painted again.
fn repaint_halves(buf: &mut Buffer, wide: &mut Vec<(u16, u16, String)>) {
    for (x, y, symbol) in wide.drain(..) {
        if buf.cell((x, y)).is_some_and(|c| c.symbol() != symbol)
            && let Some(half) = buf.cell_mut((x + 1, y))
        {
            half.diff_option = CellDiffOption::AlwaysUpdate;
        }
    }
    let area = buf.area;
    for y in area.top()..area.bottom() {
        let mut x = area.left();
        while x < area.right() {
            let cell = &buf[(x, y)];
            let width = cell.cell_width().max(1);
            if width > 1 {
                wide.push((x, y, cell.symbol().to_string()));
            }
            x += width;
        }
    }
}

fn draw_screen(f: &mut Frame, app: &mut App) {
    f.render_widget(
        Block::new().style(Style::new().bg(th().bg).fg(th().fg)),
        f.area(),
    );
    let banner = app.update_banner().is_some() && f.area().height >= 16;
    let [header, news, body, player, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(banner as u16),
        Constraint::Min(5),
        Constraint::Length(5),
        Constraint::Length(1),
    ])
    .areas(f.area());

    draw_header(f, app, header);
    if banner {
        draw_update(f, app, news);
    }
    let cur = current_uri(app);
    let tab = app.tab;
    if tab != Tab::Library
        && tab != Tab::Explore
        && tab != Tab::Podcasts
        && tab != Tab::Audiobooks
        && let Some(page) = app.pages.get_mut(&tab).and_then(|v| v.last_mut())
    {
        draw_page(f, page, cur.as_deref(), body);
        draw_player(f, app, player);
        draw_footer(f, app, footer);
        draw_overlays(f, app);
        return;
    }
    match app.tab {
        Tab::Now => draw_now(f, app, body),
        Tab::Explore => draw_explore(f, app, body),
        Tab::Library => draw_library(f, app, body),
        Tab::Search => draw_search(f, app, body),
        Tab::Queue => draw_queue(f, app, body),
        Tab::Profile => draw_profile(f, app, body),
        Tab::Podcasts => draw_podcasts(f, app, body),
        Tab::Audiobooks => draw_audiobooks(f, app, body),
    }
    draw_player(f, app, player);
    draw_footer(f, app, footer);

    draw_overlays(f, app);
}

fn draw_overlays(f: &mut Frame, app: &mut App) {
    let remote = app.is_remote();
    if let Some((devs, st)) = &mut app.devices {
        let area = popup(f.area(), 60, devs.len() as u16 + 4);
        f.render_widget(Clear, area);
        let other = &app.other_player;
        let rows = devs.iter().map(|d| {
            let name = match (other, &d.id) {
                (Some(o), Some(id)) if o == id => trf("{} (other window)", &[&d.name]),
                (_, None) if remote => trf("{} (this window)", &[&d.name]),
                _ => d.name.clone(),
            };
            // Not running yet, so it has no volume.
            let volume = match d.volume_percent {
                Some(v) => trf("volume {}%", &[&v]),
                None if remote && d.id.is_none() => String::new(),
                None => tr("volume fixed").into(),
            };
            Row::new(vec![
                Cell::from(if d.is_active { "●" } else { " " }).style(Style::new().fg(th().accent)),
                Cell::from(name),
                Cell::from(d.kind.to_lowercase()).style(Style::new().fg(th().dim)),
                Cell::from(volume).style(Style::new().fg(th().dim)),
            ])
        });
        let t = Table::new(
            rows,
            [
                Constraint::Length(2),
                Constraint::Min(10),
                Constraint::Length(12),
                Constraint::Length(12),
            ],
        )
        .block(block(tr("Devices · enter to switch")))
        .row_highlight_style(highlight());
        f.render_stateful_widget(t, area, st);
    }

    if let Some(form) = &app.save_form {
        draw_save_form(f, app, form);
    }

    if let Some(p) = &mut app.playlist_picker {
        draw_playlist_picker(f, p);
    }

    if let Some(p) = &mut app.picker {
        draw_picker(f, p);
    }

    if app.help {
        draw_help(f);
    }
}

/// Search LRCLIB and pick the lyrics a song should always use.
fn draw_playlist_picker(f: &mut Frame, p: &mut crate::app::PlaylistPicker) {
    if let Some(name) = &p.name {
        let area = popup(f.area(), 60, 4);
        f.render_widget(Clear, area);
        let lines = vec![
            Line::from(vec![
                Span::styled(format!(" {}: ", tr("Name")), Style::new().fg(th().accent)),
                Span::styled(format!("{name}▏"), Style::new().fg(th().strong)),
            ]),
            Line::from(Span::styled(
                format!(
                    " {}",
                    tr(if p.busy {
                        "Saving…"
                    } else {
                        "Only you can see it"
                    })
                ),
                Style::new().fg(th().dim),
            )),
        ];
        let title = tr("New playlist · enter to create · esc");
        return f.render_widget(Paragraph::new(lines).block(block(title)), area);
    }
    let area = popup(f.area(), 60, p.lists.len() as u16 + 3);
    f.render_widget(Clear, area);
    let new = Row::new([Cell::from(tr("New playlist…")).style(Style::new().fg(th().accent))]);
    let rows = std::iter::once(new).chain(p.lists.iter().map(|l| {
        Row::new(vec![
            Cell::from(l.name.clone()),
            Cell::from(l.total().to_string()).style(Style::new().fg(th().dim)),
        ])
    }));
    let song = p
        .track
        .as_ref()
        .map(|t| t.name.as_str())
        .unwrap_or_default();
    let title = if p.busy {
        tr("Saving…").to_string()
    } else {
        trf("Add {} to · enter · esc", &[&song])
    };
    let t = Table::new(rows, [Constraint::Min(10), Constraint::Length(6)])
        .block(block(title))
        .row_highlight_style(highlight());
    f.render_stateful_widget(t, area, &mut p.state);
}

fn draw_picker(f: &mut Frame, p: &mut crate::app::LyricsPicker) {
    let area = popup(f.area(), 100, 22);
    f.render_widget(Clear, area);
    let outer = block(tr("Find lyrics · enter to search or pick · esc"));
    let inner = outer.inner(area);
    f.render_widget(outer, area);
    let [input, status, list] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(inner);
    f.render_widget(
        Line::from(vec![
            Span::styled(
                format!(" {} ", tr("Search")),
                Style::new().fg(th().accent).bold(),
            ),
            Span::styled(p.query.clone(), Style::new().fg(th().strong)),
            Span::styled("▏", Style::new().fg(th().accent)),
        ]),
        input,
    );
    let dim = Style::new().fg(th().dim);
    let say = match &p.results {
        None => tr("Searching…").to_string(),
        Some(r) if r.is_empty() => {
            tr("Nothing found. Try fewer words, or just the title.").to_string()
        }
        Some(r) => trf(
            "{} results · the song is {} long",
            &[&r.len(), &fmt_ms(p.secs * 1000)],
        ),
    };
    f.render_widget(Line::from(Span::styled(format!(" {say}"), dim)), status);
    use crate::lyrics::Lyrics;
    let mut rows: Vec<Row> = p
        .results
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|r| {
            let (kind, color) = match r.lyrics {
                Lyrics::Synced(_) => (tr("synced"), th().accent),
                Lyrics::Plain(_) => (tr("plain"), th().gold),
                Lyrics::Instrumental => (tr("instrumental"), th().dim),
                _ => (tr("empty"), th().dim),
            };
            // Close to the song's length usually means the same recording.
            let len = r.secs.map(|s| s.round() as u64);
            let close = len.is_some_and(|s| s.abs_diff(p.secs) <= 3);
            Row::new(vec![
                Cell::from(kind).style(Style::new().fg(color)),
                Cell::from(r.track.clone()).style(Style::new().fg(th().fg)),
                Cell::from(r.artist.clone()).style(Style::new().fg(th().muted)),
                Cell::from(r.album.clone()).style(dim),
                Cell::from(len.map(|s| fmt_ms(s * 1000)).unwrap_or_default()).style(if close {
                    Style::new().fg(th().accent)
                } else {
                    dim
                }),
            ])
        })
        .collect();
    if p.bound {
        rows.push(Row::new(vec![
            Cell::from(""),
            Cell::from(tr("Use automatic lookup")).style(Style::new().fg(th().gold)),
        ]));
    }
    let t = Table::new(
        rows,
        [
            Constraint::Length(13),
            Constraint::Percentage(36),
            Constraint::Percentage(26),
            Constraint::Percentage(26),
            Constraint::Length(6),
        ],
    )
    .row_highlight_style(highlight());
    f.render_stateful_widget(t, list, &mut p.state);
}

/// Save a stretch of listening as a playlist, with a live count.
fn draw_save_form(f: &mut Frame, app: &App, form: &SaveForm) {
    let area = popup(f.area(), 66, 11);
    f.render_widget(Clear, area);
    let dim = Style::new().fg(th().dim);
    let mut lines = vec![Line::from("")];
    for (i, label) in SaveForm::LABELS.iter().enumerate() {
        let on = i == form.focus;
        let mut spans = vec![
            Span::styled(
                format!("  {}", pad(tr(label), 10)),
                if on {
                    Style::new().fg(th().accent).bold()
                } else {
                    dim
                },
            ),
            Span::styled(form.fields[i].clone(), Style::new().fg(th().fg)),
        ];
        if on {
            spans.push(Span::styled("▏", Style::new().fg(th().accent)));
        }
        lines.push(Line::from(spans));
    }
    lines.push(Line::from(""));
    let say = |s: String, c: Color| Line::from(Span::styled(format!("  {s}"), Style::new().fg(c)));
    match (&form.plays, form.range()) {
        _ if form.busy => lines.push(say(tr("Saving…").into(), th().accent)),
        (_, Err(e)) => lines.push(say(e.to_string(), th().red)),
        (None, _) => lines.push(say(tr("Loading your plays…").into(), th().dim)),
        (Some(plays), Ok(range)) => {
            let songs = crate::history::unique(&range.pick(plays));
            let ms: u64 = songs.iter().map(|s| s.ms).sum();
            lines.push(say(
                trf(
                    "{}: {} songs, {}",
                    &[&range.label(), &songs.len(), &fmt_ms(ms)],
                ),
                if songs.is_empty() {
                    th().red
                } else {
                    th().accent
                },
            ));
            // Say so when the range starts before the log does.
            if let Some(first) = plays.first()
                && first.at > range.from.timestamp_millis() + 60_000
            {
                let t = chrono::DateTime::from_timestamp_millis(first.at).unwrap_or_default();
                let t = t.with_timezone(&chrono::Local).format("%-d %b %H:%M");
                lines.push(say(trf("irie's record starts {}", &[&t]), th().dim));
            }
            let mine: Vec<_> = app
                .library
                .iter()
                .filter_map(|i| match i {
                    Item::Playlist(p) => Some(p.clone()),
                    _ => None,
                })
                .collect();
            let me = app.me.as_ref().map(|m| m.id.as_str()).unwrap_or_default();
            lines.push(say(
                match crate::history::find_own(&mine, me, &form.fields[2]) {
                    _ if form.fields[2].trim().is_empty() => tr("Give the playlist a name").into(),
                    Some(p) => trf("Adds to your playlist \"{}\"", &[&p.name]),
                    None => tr("Creates a new private playlist").into(),
                },
                th().dim,
            ));
        }
    }
    f.render_widget(
        Paragraph::new(lines).block(block(tr("Save what you played · enter to save · esc"))),
        area,
    );
}

/// One line about a newer irie.
fn draw_update(f: &mut Frame, app: &App, area: Rect) {
    let Some(new) = app.update_banner() else {
        return;
    };
    let line = Line::from(vec![
        Span::styled(
            format!(
                " {}",
                trf(
                    "irie {} is out (you have {})",
                    &[&new, &crate::update::VERSION]
                )
            ),
            Style::new().fg(th().gold).bold(),
        ),
        Span::styled(
            format!("  {}", crate::update::how()),
            Style::new().fg(th().accent),
        ),
        Span::styled(format!("  U {}", tr("hide")), Style::new().fg(th().dim)),
    ]);
    f.render_widget(line, area);
}

fn draw_header(f: &mut Frame, app: &App, area: Rect) {
    let device = app.playback.now.as_ref().and_then(|p| p.device.as_ref());
    let (txt, color) = match (device, &app.engine_error) {
        (_, Some(_)) => (tr("web player offline").to_string(), th().red),
        (Some(d), _) if app.is_local() => (format!("♪ {}", d.name), th().accent),
        (Some(d), _) => (format!("⇢ {}", d.name), th().gold),
        (None, _) if app.device_id.is_some() => (trf("♪ {} ready", &[&app.device_name]), th().dim),
        (None, _) if app.speaker.is_some() => {
            (trf("♪ starting {}…", &[&app.device_name]), th().dim)
        }
        (None, _) => (tr("no active device").to_string(), th().dim),
    };
    const LOGO: u16 = 8;
    let style = |pick: &dyn Fn(Tab) -> &'static str| -> Vec<String> {
        Tab::ALL
            .iter()
            .map(|t| {
                format!("{} {}", t.number(), tr(pick(*t)))
                    .trim_end()
                    .to_string()
            })
            .collect()
    };
    // Each title has a space either side, and a divider between.
    let fits = |t: &[String], dev: u16| {
        let room = area.width.saturating_sub(LOGO + dev) as usize;
        t.iter().map(|s| width(s) + 3).sum::<usize>() <= room
    };
    // Full titles if they fit, then short ones, then those without the device
    // (the volume line names it too), then only the open tab's.
    let dev_width = (Line::from(txt.as_str()).width() as u16).min(28);
    let (long, short) = (style(&Tab::title), style(&Tab::short_title));
    let (titles, dev_width) = if fits(&long, dev_width) {
        (long, dev_width)
    } else if fits(&short, dev_width) {
        (short, dev_width)
    } else if app.engine_error.is_none() && fits(&short, 0) {
        (short, 0)
    } else {
        let only_open = style(&|t| if t == app.tab { t.short_title() } else { "" });
        let keep = app.engine_error.is_some() || fits(&only_open, dev_width);
        (only_open, if keep { dev_width } else { 0 })
    };
    // The version, when nothing else needs the room.
    let version = format!("{}  ", crate::update::VERSION);
    let version = if fits(&titles, dev_width + version.len() as u16) {
        version
    } else {
        String::new()
    };
    let [logo, tabs, dev] = Layout::horizontal([
        Constraint::Length(LOGO + version.len() as u16),
        Constraint::Min(10),
        Constraint::Length(dev_width),
    ])
    .areas(area);
    f.render_widget(
        Line::from(vec![
            Span::styled(" i", Style::new().fg(th().accent).bold()),
            Span::styled("r", Style::new().fg(th().gold).bold()),
            Span::styled("i", Style::new().fg(th().red).bold()),
            Span::styled("e ", Style::new().fg(th().accent).bold()),
            Span::styled(version, Style::new().fg(th().dim)),
        ]),
        logo,
    );
    let idx = Tab::ALL.iter().position(|t| *t == app.tab).unwrap_or(0);
    f.render_widget(
        Tabs::new(titles)
            .select(idx)
            .style(Style::new().fg(th().dim))
            .highlight_style(Style::new().fg(th().accent).bold().underlined())
            .divider(Span::styled("│", Style::new().fg(th().faint))),
        tabs,
    );
    f.render_widget(
        Line::from(vec![Span::styled(txt, Style::new().fg(color))]).alignment(Alignment::Right),
        dev,
    );
}

fn draw_now(f: &mut Frame, app: &mut App, area: Rect) {
    let text = app.showing_text();
    let mode = if text && app.playing_chapter() {
        tr("audiobook")
    } else if text && app.playing_episode() {
        tr("podcast")
    } else if text && app.no_lyrics().is_none() {
        tr("lyrics")
    } else {
        tr(app.viz_mode.label())
    };
    let outer = block(trf("Now Playing · {}", &[&mode]));
    let inner = outer.inner(area);
    f.render_widget(outer, area);
    let [info, viz] = Layout::vertical([Constraint::Length(4), Constraint::Min(3)]).areas(inner);

    let lines = match app.playback.now.as_ref().and_then(|p| p.item.as_ref()) {
        Some(t) => vec![
            Line::from(Span::styled(
                t.name.clone(),
                Style::new().fg(th().strong).bold(),
            )),
            Line::from(Span::styled(t.artist_line(), Style::new().fg(th().accent))),
            Line::from(Span::styled(
                {
                    let album = t.album_name();
                    let year = t
                        .album
                        .as_ref()
                        .and_then(|a| a.release_date.as_deref())
                        .map(|d| &d[..d.len().min(4)]);
                    match year {
                        // Chapters carry the book's release date; not worth a line.
                        _ if t.is_chapter() => String::new(),
                        _ if t.is_episode() => t.release_date.clone().unwrap_or_default(),
                        Some(y) if !y.is_empty() => format!("{album} · {y}"),
                        _ => album.to_string(),
                    }
                },
                Style::new().fg(th().dim),
            )),
        ],
        None => vec![
            Line::from(Span::styled(
                tr("Nothing playing"),
                Style::new().fg(th().strong).bold(),
            )),
            Line::from(Span::styled(
                trf(
                    "Pick something from Library ({}), Podcasts ({}) or Search (/).",
                    &[&Tab::Library.number(), &Tab::Podcasts.number()],
                ),
                Style::new().fg(th().dim),
            )),
        ],
    };
    f.render_widget(Paragraph::new(lines).alignment(Alignment::Center), info);

    let viz = match app.no_lyrics().filter(|_| text) {
        // Nothing to read: say so, and show the visualizer below.
        Some(why) => {
            let [note, rest] =
                Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(viz);
            f.render_widget(
                Line::from(Span::styled(tr(why), Style::new().fg(th().dim)))
                    .alignment(Alignment::Center),
                note,
            );
            rest
        }
        None if text => return draw_lyrics(f, app, viz),
        None => viz,
    };
    if app.viz_mode == Mode::Cats {
        return draw_cats(f, app, viz);
    }
    let remote = app.playback.is_playing() && !app.is_local();
    if remote {
        let (what, how) = if app.plays_in_other_window() {
            (
                tr("Playing from irie in another window"),
                tr("To see the visualizer here, press d and pick this window."),
            )
        } else {
            (
                tr("Playing on another device"),
                tr("The visualizer reacts to audio played by irie. Press d to listen here."),
            )
        };
        let msg = Paragraph::new(vec![
            Line::from(""),
            Line::from(Span::styled(what, Style::new().fg(th().gold))),
            Line::from(Span::styled(how, Style::new().fg(th().dim))),
        ])
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true });
        f.render_widget(msg, viz);
        return;
    }
    if let Some(reason) = app.visualizer_unavailable() {
        let msg = Paragraph::new(vec![
            Line::from(""),
            Line::from(Span::styled(
                tr("♪ playing through irie's web player"),
                Style::new().fg(th().accent),
            )),
            Line::from(Span::styled(reason.to_string(), Style::new().fg(th().dim))),
        ])
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true });
        f.render_widget(msg, viz);
        return;
    }

    match app.viz_mode {
        Mode::Bars | Mode::Mirror => {
            let bands = ((viz.width as usize + 1) / 3).max(4);
            app.viz_bands = bands;
            f.render_widget(
                Spectrum {
                    bands: &app.analyzer.bands,
                    peaks: &app.analyzer.peaks,
                    mirror: app.viz_mode == Mode::Mirror,
                },
                viz,
            );
        }
        Mode::Wave => {
            let s = &app.analyzer.samples;
            let n = (viz.width as usize * 2).max(2);
            let span = s.len().min(2048);
            let start = s.len() - span;
            let pts: Vec<(f64, f64)> = (0..n)
                .map(|i| {
                    let idx = start + i * span / n;
                    (i as f64, (s[idx] as f64 * 2.5).clamp(-1.0, 1.0))
                })
                .collect();
            // A few color steps, not a new color for the whole wave each frame.
            let color = rasta((app.analyzer.level * 8.0).round() / 8.0);
            let canvas = Canvas::default()
                .background_color(th().bg)
                .marker(Marker::Braille)
                .x_bounds([0.0, n as f64])
                .y_bounds([-1.0, 1.0])
                .paint(move |ctx| {
                    for w in pts.windows(2) {
                        ctx.draw(&CLine {
                            x1: w[0].0,
                            y1: w[0].1,
                            x2: w[1].0,
                            y2: w[1].1,
                            color,
                        });
                    }
                });
            f.render_widget(canvas, viz);
            // Give the gaps the wave's color too: it can't be seen there, and
            // terminals then needn't be sent a color change at every edge.
            let buf = f.buffer_mut();
            for pos in viz.positions() {
                if let Some(c) = buf.cell_mut(pos) {
                    c.set_fg(color);
                }
            }
        }
        // Drawn above, before the remote-device message.
        Mode::Cats => {}
    }
}

/// Break text into lines of at most `width` columns, at spaces where possible.
/// Scripts without spaces (Japanese, Chinese) break anywhere.
fn wrap_text(text: &str, width: usize) -> Vec<String> {
    use unicode_width::UnicodeWidthChar;
    let mut out = Vec::new();
    let (mut line, mut cols) = (String::new(), 0);
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if cols + w > width && !line.is_empty() {
            if c == ' ' {
                out.push(std::mem::take(&mut line));
                cols = 0;
                continue;
            }
            let rest = match line.rfind(' ') {
                Some(i) => line.split_off(i + 1),
                None => String::new(),
            };
            out.push(std::mem::replace(&mut line, rest).trim_end().to_string());
            cols = line.chars().map(|c| c.width().unwrap_or(0)).sum();
        }
        line.push(c);
        cols += w;
    }
    out.push(line);
    out
}

/// The words for what's playing: lyrics, or a podcast's transcript or notes.
/// Follows the audio when they're time-synced.
/// Cats need no audio: on another device they dance to the clock.
fn draw_cats(f: &mut Frame, app: &App, area: Rect) {
    let (mood, step) = app.cat_mood();
    let [caption, stage] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(area);
    f.render_widget(
        Line::from(Span::styled(tr(mood.label()), Style::new().fg(th().dim)))
            .alignment(Alignment::Center),
        caption,
    );
    let colors = if th().halftone {
        vec![th().fg]
    } else {
        vec![th().accent, th().gold, th().red, th().blue]
    };
    // Drawn 15 times a second, not every frame: the 3D cats cost more than
    // the other visualizers, and that's still smooth enough for them.
    // Sleepers hardly move: fewer still.
    let rate = if mood == crate::cats::Mood::Sleep {
        6.0
    } else {
        15.0
    };
    let tick = (app.clock_secs() * rate) as u64;
    let mut cache = app.cats_cache.borrow_mut();
    if let Some((at, buf)) = cache.as_ref()
        && *at == tick
        && buf.area == stage
    {
        f.buffer_mut().merge(buf);
        return;
    }
    let mut buf = Buffer::empty(stage);
    ratatui::widgets::Widget::render(
        crate::cats::Cats {
            mood,
            step,
            jump: app.analyzer.pulse > 0.6,
            clock: step,
            colors: &colors,
            bg: th().bg,
            t: app.clock_secs(),
            pulse: app.analyzer.pulse,
            beats: app.analyzer.beats,
            // Dark eyes read on any fur.
            eye: match th().bg {
                Color::Rgb(r, g, b) if (r as u16 + g as u16 + b as u16) > 380 => th().strong,
                _ => Color::Rgb(12, 12, 14),
            },
            nose: th().red,
            prop: th().muted,
        },
        stage,
        &mut buf,
    );
    f.buffer_mut().merge(&buf);
    *cache = Some((tick, buf));
}

fn draw_lyrics(f: &mut Frame, app: &App, area: Rect) {
    use crate::lyrics::{Lyrics, current_line};
    let note = |text: &str| {
        Paragraph::new(vec![
            Line::from(""),
            Line::from(Span::styled(text.to_string(), Style::new().fg(th().dim))),
        ])
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true })
    };
    let Some(track) = app.playback.now.as_ref().and_then(|p| p.item.as_ref()) else {
        return f.render_widget(note(tr("Play something to see its lyrics.")), area);
    };
    let episode = track.is_episode();
    let chapter = track.is_chapter();
    let looking = if chapter {
        tr("Loading…")
    } else if episode {
        tr("Looking for a transcript…")
    } else {
        tr("Looking up lyrics…")
    };
    let lyrics = match app.lyrics.get(&track.uri) {
        Some(Some(l)) => l,
        None if app.lyrics_failed_for(&track.uri) => {
            return f.render_widget(
                note(tr(
                    "Couldn't reach the lyrics service. Press L twice to retry.",
                )),
                area,
            );
        }
        _ => return f.render_widget(note(looking), area),
    };
    // Comfortable reading width for prose; the last row is for the credit.
    let width = area.width.min(if episode { 84 } else { u16::MAX }).max(1);
    let [text_area, credit] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(area);
    let column = Rect {
        x: text_area.x + (text_area.width - width) / 2,
        width,
        ..text_area
    };
    let align = if episode {
        Alignment::Left
    } else {
        Alignment::Center
    };
    let h = column.height as usize;
    let plain = |lines: &[String]| -> Vec<Line<'static>> {
        lines
            .iter()
            .flat_map(|l| wrap_text(l, width as usize))
            .map(|l| Line::from(Span::styled(l, Style::new().fg(th().fg))))
            .collect()
    };
    let source = match lyrics {
        Lyrics::Synced(lines) => {
            let cur = current_line(lines, app.progress_ms());
            let mut out: Vec<Line> = Vec::new();
            // Not following: the line held when following stopped stays put.
            let anchor = if app.lyrics_follow {
                cur
            } else {
                app.held_line.or(cur)
            };
            let mut cur_row = 0;
            for (i, (_, text)) in lines.iter().enumerate() {
                let style = match cur {
                    Some(c) if i == c => Style::new().fg(th().accent).add_modifier(Modifier::BOLD),
                    Some(c) if i < c => Style::new().fg(th().dim),
                    _ => Style::new().fg(th().fg),
                };
                if anchor == Some(i) {
                    cur_row = out.len();
                }
                let text = if text.is_empty() { "♪" } else { text };
                out.extend(
                    wrap_text(text, width as usize)
                        .into_iter()
                        .map(|l| Line::from(Span::styled(l, style))),
                );
            }
            // Keep the current line a third of the way down, unless the
            // user is scrolling.
            let last = out.len().saturating_sub(1) as i32;
            let top = (cur_row as i32 - (h / 3) as i32 + app.synced_scroll()).clamp(0, last) as u16;
            f.render_widget(
                Paragraph::new(out).alignment(align).scroll((top, 0)),
                column,
            );
            if !app.lyrics_follow {
                tr("not following the song · f to follow")
            } else if app.synced_scroll() != 0 {
                tr("back to the song in a few seconds")
            } else if episode {
                tr("transcript: from the podcast")
            } else {
                tr("lyrics: lrclib.net")
            }
        }
        Lyrics::Plain(lines) => {
            let mut out = vec![Line::from(Span::styled(
                tr("(not time-synced)"),
                Style::new().fg(th().dim),
            ))];
            out.extend(plain(lines));
            // Scroll in proportion to progress; the arrow keys nudge it.
            let dur = track.duration_ms.max(1);
            let total = out.len().saturating_sub(h) as u64;
            let follow = app.progress_ms().min(dur) * total / dur;
            let top = (follow as i64 + app.text_scroll as i64).clamp(0, total as i64) as u16;
            f.render_widget(
                Paragraph::new(out).alignment(align).scroll((top, 0)),
                column,
            );
            if episode {
                tr("transcript: from the podcast")
            } else {
                tr("lyrics: lrclib.net")
            }
        }
        Lyrics::Notes(lines) => {
            let mut out = vec![
                Line::from(Span::styled(
                    if chapter {
                        tr("Audiobooks have no transcript. About this book (↑ ↓ to scroll):")
                    } else {
                        tr("No published transcript. Episode notes (↑ ↓ to scroll):")
                    },
                    Style::new().fg(th().dim),
                )),
                Line::from(""),
            ];
            out.extend(plain(lines));
            let top = app.text_scroll.clamp(0, out.len().saturating_sub(h) as i32) as u16;
            f.render_widget(
                Paragraph::new(out).alignment(align).scroll((top, 0)),
                column,
            );
            if chapter {
                tr("description: Spotify")
            } else {
                tr("notes: Spotify")
            }
        }
        Lyrics::Instrumental => {
            f.render_widget(note(tr("♪ Instrumental")), column);
            tr("lyrics: lrclib.net")
        }
        Lyrics::NotFound if chapter => {
            f.render_widget(note(tr("Spotify has no description of this book.")), column);
            ""
        }
        Lyrics::NotFound if episode => {
            f.render_widget(note(tr("No transcript or notes for this episode.")), column);
            ""
        }
        Lyrics::NotFound => {
            f.render_widget(note(tr("No lyrics found for this track.")), column);
            tr("lyrics: lrclib.net")
        }
    };
    if area.height > 4 {
        f.render_widget(
            Line::from(Span::styled(source, Style::new().fg(th().faint)))
                .alignment(Alignment::Right),
            credit,
        );
    }
}

struct Spectrum<'a> {
    bands: &'a [f32],
    peaks: &'a [f32],
    mirror: bool,
}

impl Widget for Spectrum<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        const EIGHTHS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
        let h = area.height as usize;
        if h == 0 || self.bands.is_empty() {
            return;
        }
        let used = self.bands.len() * 3 - 1;
        let x0 = area.x + (area.width.saturating_sub(used as u16)) / 2;
        for (i, (&b, &p)) in self.bands.iter().zip(self.peaks).enumerate() {
            let x = x0 + i as u16 * 3;
            if x + 1 >= area.right() {
                break;
            }
            if self.mirror {
                let half = h / 2;
                let cells = (b * half as f32).round() as usize;
                let mid = area.y as usize + half;
                for r in 0..cells.min(half) {
                    let frac = r as f32 / half.max(1) as f32;
                    let color = rasta(frac);
                    let sym = if th().halftone {
                        halftone_cell(frac)
                    } else {
                        "█"
                    };
                    for dx in 0..2 {
                        if let Some(c) = buf.cell_mut((x + dx, (mid - 1 - r) as u16)) {
                            c.set_symbol(sym).set_fg(color);
                        }
                        if mid + r < area.bottom() as usize
                            && let Some(c) = buf.cell_mut((x + dx, (mid + r) as u16))
                        {
                            c.set_symbol(if th().halftone { "░" } else { "▀" })
                                .set_fg(color)
                                .set_bg(th().bg);
                            c.modifier = Modifier::DIM;
                        }
                    }
                }
                continue;
            }
            let units = (b * (h * 8) as f32).round() as usize;
            for r in 0..h {
                let filled = units.saturating_sub(r * 8).min(8);
                if filled == 0 {
                    break;
                }
                let y = area.bottom() - 1 - r as u16;
                let frac = r as f32 / h as f32;
                let color = rasta(frac);
                let sym = if th().halftone && filled == 8 {
                    halftone_cell(frac)
                } else {
                    EIGHTHS[filled]
                };
                for dx in 0..2 {
                    if let Some(c) = buf.cell_mut((x + dx, y)) {
                        c.set_symbol(sym).set_fg(color);
                    }
                }
            }
            // Peak marker.
            let pr = (p * h as f32) as usize;
            if p > 0.02 && pr < h && pr * 8 >= units {
                let y = area.bottom() - 1 - pr as u16;
                for dx in 0..2 {
                    if let Some(c) = buf.cell_mut((x + dx, y)) {
                        c.set_symbol("▔").set_fg(th().peak);
                    }
                }
            }
        }
    }
}

fn track_rows<'a>(tracks: &'a [Track], current: Option<&'a str>) -> impl Iterator<Item = Row<'a>> {
    tracks.iter().enumerate().map(move |(i, t)| {
        let playing = current == Some(t.uri.as_str());
        let num = if playing {
            Span::styled("♪", Style::new().fg(th().accent))
        } else {
            Span::styled(format!("{}", i + 1), Style::new().fg(th().dim))
        };
        let name_style = if playing {
            Style::new().fg(th().accent).bold()
        } else {
            Style::new().fg(th().fg)
        };
        let mut name = vec![Span::styled(t.name.clone(), name_style)];
        if t.explicit {
            name.push(Span::styled(" 🅴", Style::new().fg(th().dim)));
        }
        Row::new(vec![
            Cell::from(num),
            Cell::from(Line::from(name)),
            Cell::from(t.artist_line()).style(Style::new().fg(th().muted)),
            Cell::from(t.album_name().to_string()).style(Style::new().fg(th().dim)),
            Cell::from(Line::from(fmt_ms(t.duration_ms)).alignment(Alignment::Right))
                .style(Style::new().fg(th().dim)),
        ])
    })
}

fn track_table<'a>(tracks: &'a [Track], current: Option<&'a str>, title: String) -> Table<'a> {
    Table::new(
        track_rows(tracks, current),
        [
            Constraint::Length(4),
            Constraint::Percentage(40),
            Constraint::Percentage(28),
            Constraint::Percentage(32),
            Constraint::Length(7),
        ],
    )
    .header(
        Row::new(["#", "Title", "Artist", "Album", "Time"].map(tr))
            .style(Style::new().fg(th().dim).add_modifier(Modifier::ITALIC)),
    )
    .block(block(title))
    .row_highlight_style(highlight())
    .column_spacing(1)
}

fn current_uri(app: &App) -> Option<String> {
    app.playback
        .now
        .as_ref()
        .and_then(|p| p.item.as_ref())
        .map(|t| t.uri.clone())
}

fn draw_library(f: &mut Frame, app: &mut App, area: Rect) {
    let [left, right] =
        Layout::horizontal([Constraint::Percentage(32), Constraint::Min(20)]).areas(area);
    let focus_left = app.page().is_none();
    let rows = app.library.iter().map(|it| match it {
        Item::Liked => Row::new(vec![Line::from(vec![
            Span::styled("♥ ", Style::new().fg(th().red)),
            Span::styled(tr("Liked Songs"), Style::new().fg(th().fg).bold()),
        ])]),
        Item::Playlist(p) => Row::new(vec![Line::from(vec![
            Span::styled(p.name.clone(), Style::new().fg(th().fg)),
            Span::styled(format!("  {}", p.total()), Style::new().fg(th().dim)),
        ])]),
        _ => Row::new(vec![""]),
    });
    let mut lb = block(trf(
        "Playlists ({})",
        &[&app.library.len().saturating_sub(1)],
    ));
    if focus_left {
        lb = lb.border_style(Style::new().fg(th().accent));
    }
    let t = Table::new(rows, [Constraint::Min(5)])
        .block(lb)
        .row_highlight_style(highlight());
    f.render_stateful_widget(t, left, &mut app.library_state);

    let cur = current_uri(app);
    match app.pages.get_mut(&Tab::Library).and_then(|v| v.last_mut()) {
        Some(page) => draw_page(f, page, cur.as_deref(), right),
        None => {
            let p = Paragraph::new(vec![
                Line::from(""),
                Line::from(Span::styled(
                    tr("Enter  open playlist"),
                    Style::new().fg(th().dim),
                )),
                Line::from(Span::styled(
                    tr("P      play playlist"),
                    Style::new().fg(th().dim),
                )),
                Line::from(Span::styled(
                    tr("R      refresh"),
                    Style::new().fg(th().dim),
                )),
            ])
            .alignment(Alignment::Center)
            .block(block(tr("Tracks")));
            f.render_widget(p, right);
        }
    }
}

fn draw_podcasts(f: &mut Frame, app: &mut App, area: Rect) {
    let list = app.shows.as_ref().map(|shows| {
        shows
            .iter()
            .map(|s| (s.name.clone(), s.publisher.clone()))
            .collect()
    });
    draw_saved(
        f,
        app,
        area,
        Tab::Podcasts,
        list,
        Saved {
            empty: " No podcasts yet. Follow some in Spotify, or find one with /.",
            page: "Episodes",
            hints: &[
                "Enter  open podcast",
                "R      refresh",
                "/      find new podcasts",
            ],
        },
    );
}

fn draw_explore(f: &mut Frame, app: &mut App, area: Rect) {
    let list = List::ALL
        .iter()
        .map(|l| (tr(l.title()).to_string(), tr(l.about()).to_string()))
        .collect();
    draw_saved(
        f,
        app,
        area,
        Tab::Explore,
        Some(list),
        Saved {
            empty: "",
            page: "Songs",
            hints: &[
                "Enter  open a list, then P plays it",
                "",
                "irie makes these from the artists you play. Spotify",
                "doesn't share Discover Weekly with apps like irie.",
            ],
        },
    );
}

fn draw_audiobooks(f: &mut Frame, app: &mut App, area: Rect) {
    let list = app.books.as_ref().map(|books| {
        books
            .iter()
            .map(|b| (b.name.clone(), b.author_line()))
            .collect()
    });
    draw_saved(
        f,
        app,
        area,
        Tab::Audiobooks,
        list,
        Saved {
            empty: " No audiobooks yet. Save some in Spotify, or find one with /.",
            page: "Chapters",
            hints: &[
                "Enter  open audiobook",
                "R      refresh",
                "/      find audiobooks",
                "",
                "Spotify only plays chapters you've bought or your plan",
                "includes, plus samples. irie marks the rest as locked.",
            ],
        },
    );
}

struct Saved {
    empty: &'static str,
    page: &'static str,
    hints: &'static [&'static str],
}

/// Saved shows or books (name, by whom) on the left, the open one on the right.
fn draw_saved(
    f: &mut Frame,
    app: &mut App,
    area: Rect,
    tab: Tab,
    list: Option<Vec<(String, String)>>,
    text: Saved,
) {
    let [left, right] =
        Layout::horizontal([Constraint::Percentage(32), Constraint::Min(20)]).areas(area);
    let loading = list.is_none();
    let list = list.unwrap_or_default();
    let mut lb = block(format!("{} ({})", tr(tab.title()), list.len()));
    if app.page().is_none() {
        lb = lb.border_style(Style::new().fg(th().accent));
    }
    if list.is_empty() {
        let text = if loading {
            format!(" {}", tr("Loading…"))
        } else {
            tr(text.empty).to_string()
        };
        let p = Paragraph::new(text).fg(th().dim).wrap(Wrap { trim: false });
        f.render_widget(p.block(lb), left);
    } else {
        let rows = list.into_iter().map(|(name, by)| {
            Row::new(vec![Line::from(vec![
                Span::styled(name, Style::new().fg(th().fg)),
                Span::styled(format!("  {by}"), Style::new().fg(th().dim)),
            ])])
        });
        let t = Table::new(rows, [Constraint::Min(5)])
            .block(lb)
            .row_highlight_style(highlight());
        let state = match tab {
            Tab::Audiobooks => &mut app.books_state,
            Tab::Explore => &mut app.explore_state,
            _ => &mut app.shows_state,
        };
        f.render_stateful_widget(t, left, state);
    }

    let cur = current_uri(app);
    match app.pages.get_mut(&tab).and_then(|v| v.last_mut()) {
        Some(page) => draw_page(f, page, cur.as_deref(), right),
        None => {
            let mut lines = vec![Line::from("")];
            lines.extend(
                text.hints
                    .iter()
                    .map(|s| Line::from(Span::styled(tr(s), Style::new().fg(th().dim)))),
            );
            let p = Paragraph::new(lines)
                .alignment(Alignment::Center)
                .block(block(tr(text.page)));
            f.render_widget(p, right);
        }
    }
}

/// A playlist, album or artist page.
fn draw_page(f: &mut Frame, page: &mut Page, current: Option<&str>, area: Rect) {
    let outer =
        block(tr(page.kind.label()).to_lowercase()).border_style(Style::new().fg(th().accent));
    let inner = outer.inner(area);
    f.render_widget(outer, area);
    let [head, body] = Layout::vertical([Constraint::Length(3), Constraint::Min(1)]).areas(inner);
    let tag_color = match page.kind {
        PageKind::Album => th().blue,
        PageKind::Artist => th().gold,
        _ => th().red,
    };
    f.render_widget(
        Paragraph::new(vec![
            Line::from(vec![
                Span::styled(
                    format!(" {} ", tr(page.kind.label())),
                    Style::new().fg(th().on_tag).bg(tag_color).bold(),
                ),
                Span::raw("  "),
                Span::styled(page.title.clone(), Style::new().fg(th().strong).bold()),
            ]),
            Line::from(Span::styled(
                format!(" {}", page.subtitle),
                Style::new().fg(th().dim),
            )),
        ]),
        head,
    );
    if page.loading {
        f.render_widget(
            Paragraph::new(format!(" {}", tr("Loading…"))).fg(th().dim),
            body,
        );
        return;
    }
    if page.rows.is_empty() {
        f.render_widget(
            Paragraph::new(format!(" {}", tr("Nothing here."))).fg(th().dim),
            body,
        );
        return;
    }
    let artist_page = page.kind == PageKind::Artist;
    let mix = page.kind == PageKind::Mix;
    let mut n = 0;
    let rows = page.rows.iter().map(|it| match it {
        Item::Track(t) => {
            n += 1;
            let playing = current == Some(t.uri.as_str());
            let book = page.kind == PageKind::Book;
            let show_page = book || page.kind == PageKind::Show;
            let locked = t.is_locked();
            let num = if playing {
                Span::styled("♪", Style::new().fg(th().accent))
            } else {
                Span::styled(n.to_string(), Style::new().fg(th().dim))
            };
            Row::new(vec![
                Cell::from(num),
                Cell::from(t.name.clone()).style(if playing {
                    Style::new().fg(th().accent).bold()
                } else if locked {
                    Style::new().fg(th().dim)
                } else {
                    Style::new().fg(th().fg)
                }),
                Cell::from(if book {
                    String::new()
                } else if show_page {
                    t.release_date.clone().unwrap_or_default()
                } else {
                    t.artist_line()
                })
                .style(Style::new().fg(th().muted)),
                Cell::from(if show_page {
                    match &t.resume_point {
                        _ if locked => tr("locked").to_string(),
                        Some(r) if r.fully_played => tr("played").to_string(),
                        _ if t.resume_ms() > 0 => trf(
                            "{} left",
                            &[&fmt_ms(t.duration_ms.saturating_sub(t.resume_ms()))],
                        ),
                        _ => String::new(),
                    }
                } else if artist_page || page.kind != PageKind::Album {
                    t.album_name().to_string()
                } else {
                    String::new()
                })
                .style(Style::new().fg(th().dim)),
                Cell::from(Line::from(fmt_ms(t.duration_ms)).alignment(Alignment::Right))
                    .style(Style::new().fg(th().dim)),
            ])
        }
        Item::Album(a) => Row::new(vec![
            Cell::from("◎").style(Style::new().fg(th().blue)),
            Cell::from(a.name.clone()).style(Style::new().fg(th().fg)),
            if mix {
                Cell::from(a.artist_line()).style(Style::new().fg(th().muted))
            } else {
                Cell::from(tr(a.album_type.as_deref().unwrap_or("album")).to_string())
                    .style(Style::new().fg(th().blue))
            },
            Cell::from(match (&a.album_type, &a.release_date) {
                (Some(kind), Some(date)) if mix => format!("{}, {date}", tr(kind)),
                _ => a.year().to_string(),
            })
            .style(Style::new().fg(th().dim)),
            Cell::from(
                Line::from(
                    a.total_tracks
                        .map(|t| trf("{} tr", &[&t]))
                        .unwrap_or_default(),
                )
                .alignment(Alignment::Right),
            )
            .style(Style::new().fg(th().dim)),
        ]),
        _ => Row::new(vec![""]),
    });
    let header = if artist_page {
        vec![
            "#",
            tr("Popular tracks, then albums"),
            tr("Artist"),
            tr("Album / year"),
            "",
        ]
    } else if page.kind == PageKind::Show {
        vec![
            "#",
            tr("Episode"),
            tr("Released"),
            tr("Progress"),
            tr("Time"),
        ]
    } else if page.kind == PageKind::Book {
        vec!["#", tr("Chapter"), "", tr("Progress"), tr("Time")]
    } else {
        vec![
            "#",
            tr("Title"),
            tr("Artist"),
            if page.kind == PageKind::Album {
                ""
            } else {
                tr("Album")
            },
            tr("Time"),
        ]
    };
    // Episode titles are long; their other columns are short and fixed.
    let widths = if matches!(page.kind, PageKind::Show | PageKind::Book) {
        [
            Constraint::Length(4),
            Constraint::Min(8),
            Constraint::Length(if page.kind == PageKind::Book { 0 } else { 10 }),
            Constraint::Length(13),
            Constraint::Length(7),
        ]
    } else {
        [
            Constraint::Length(4),
            Constraint::Percentage(40),
            Constraint::Percentage(28),
            Constraint::Percentage(32),
            Constraint::Length(7),
        ]
    };
    let t = Table::new(rows, widths)
        .header(Row::new(header).style(Style::new().fg(th().dim).add_modifier(Modifier::ITALIC)))
        .row_highlight_style(highlight())
        .column_spacing(1);
    f.render_stateful_widget(t, body, &mut page.state);
}

fn draw_search(f: &mut Frame, app: &mut App, area: Rect) {
    let [input, results] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(3)]).areas(area);
    let mut ib = block(tr("Search"));
    if app.search_editing {
        ib = ib.border_style(Style::new().fg(th().accent));
    }
    let mut spans = vec![
        Span::styled(" ⌕ ", Style::new().fg(th().accent)),
        Span::raw(app.search_input.clone()),
    ];
    if app.search_editing {
        spans.push(Span::styled("▏", Style::new().fg(th().accent)));
    } else if app.search_input.is_empty() {
        spans.push(Span::styled(
            tr("press / or i to type"),
            Style::new().fg(th().dim),
        ));
    }
    f.render_widget(Paragraph::new(Line::from(spans)).block(ib), input);

    if app.searching {
        f.render_widget(
            Paragraph::new(tr("Searching…"))
                .fg(th().dim)
                .block(block(tr("Results"))),
            results,
        );
        return;
    }
    let cur = current_uri(app);
    let rows = app.search_results.iter().map(|it| {
        let (kind, color, name, sub, extra) = match it {
            Item::Track(t) => (
                if t.is_chapter() {
                    "chapter"
                } else if t.is_episode() {
                    "episode"
                } else {
                    "track"
                },
                th().accent,
                t.name.clone(),
                t.artist_line(),
                fmt_ms(t.duration_ms),
            ),
            Item::Artist(a) => (
                "artist",
                th().gold,
                a.name.clone(),
                a.genres
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", "),
                String::new(),
            ),
            Item::Album(a) => (
                "album",
                th().blue,
                a.name.clone(),
                a.artists
                    .iter()
                    .map(|x| x.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                a.release_date
                    .clone()
                    .map(|d| d.chars().take(4).collect())
                    .unwrap_or_default(),
            ),
            Item::Playlist(p) => (
                "playlist",
                th().red,
                p.name.clone(),
                p.owner
                    .as_ref()
                    .map(|o| o.name().to_string())
                    .unwrap_or_default(),
                trf("{} tracks", &[&p.total()]),
            ),
            Item::Show(s) => (
                "podcast",
                th().gold,
                s.name.clone(),
                s.publisher.clone(),
                trf("{} eps", &[&s.total_episodes]),
            ),
            Item::Book(b) => (
                "audiobook",
                th().gold,
                b.name.clone(),
                b.author_line(),
                b.total_chapters
                    .map(|n| trf("{} ch", &[&n]))
                    .unwrap_or_default(),
            ),
            Item::Liked => ("", th().dim, String::new(), String::new(), String::new()),
        };
        let playing = matches!(it, Item::Track(t) if Some(&t.uri) == cur.as_ref());
        Row::new(vec![
            Cell::from(tr(kind)).style(Style::new().fg(color)),
            Cell::from(name).style(if playing {
                Style::new().fg(th().accent).bold()
            } else {
                Style::new().fg(th().fg)
            }),
            Cell::from(sub).style(Style::new().fg(th().muted)),
            Cell::from(Line::from(extra).alignment(Alignment::Right))
                .style(Style::new().fg(th().dim)),
        ])
    });
    let t = Table::new(
        rows,
        [
            Constraint::Length(9),
            Constraint::Percentage(45),
            Constraint::Percentage(40),
            Constraint::Length(10),
        ],
    )
    .block(block(trf("Results ({})", &[&app.search_results.len()])))
    .row_highlight_style(highlight());
    f.render_stateful_widget(t, results, &mut app.search_state);
}

fn draw_queue(f: &mut Frame, app: &mut App, area: Rect) {
    let [now, rest] = Layout::vertical([Constraint::Length(3), Constraint::Min(3)]).areas(area);
    let cur = app.queue.as_ref().and_then(|q| q.currently_playing.clone());
    let (mine, list) = (app.up_next.mine.clone(), app.spotify_next());
    let now_line = match &cur {
        Some(t) => Line::from(vec![
            Span::styled(" ♪ ", Style::new().fg(th().accent)),
            Span::styled(t.name.clone(), Style::new().fg(th().strong).bold()),
            Span::styled(format!("  {}", t.artist_line()), Style::new().fg(th().dim)),
        ]),
        None => Line::from(Span::styled(
            format!(" {}", tr("Nothing playing")),
            Style::new().fg(th().dim),
        )),
    };
    f.render_widget(Paragraph::new(now_line).block(block(tr("Now"))), now);
    // Your songs, then Spotify's; one selection runs through both.
    let at = app.queue_state.selected();
    let mine_h = match mine.len() as u16 {
        0 => 0,
        n => (n + 3).min(rest.height / 2),
    };
    let [top, bottom] =
        Layout::vertical([Constraint::Length(mine_h), Constraint::Min(3)]).areas(rest);
    if !mine.is_empty() {
        let t = track_table(&mine, None, trf("Your queue ({})", &[&mine.len()]));
        let mut st = TableState::default().with_selected(at.filter(|i| *i < mine.len()));
        f.render_stateful_widget(t, top, &mut st);
    }
    let title = if mine.is_empty() {
        trf("Up next ({})", &[&list.len()])
    } else {
        trf("Then, from Spotify ({})", &[&list.len()])
    };
    let t = track_table(&list, None, title);
    let mut st = TableState::default().with_selected(at.and_then(|i| i.checked_sub(mine.len())));
    f.render_stateful_widget(t, bottom, &mut st);
}

fn draw_profile(f: &mut Frame, app: &mut App, area: Rect) {
    let [left, right] =
        Layout::horizontal([Constraint::Percentage(38), Constraint::Min(30)]).areas(area);
    let keys = [
        "username",
        "plan",
        "country",
        "followers",
        "email",
        "playlists",
        "liked songs",
        "albums",
        "shows",
        "following",
    ];
    let key_w = keys.iter().map(|k| width(tr(k))).max().unwrap_or(0) + 1;
    let kv = |k: &str, v: String| {
        Line::from(vec![
            Span::styled(pad(tr(k), key_w), Style::new().fg(th().dim)),
            Span::styled(v, Style::new().fg(th().fg)),
        ])
    };
    // Only show what Spotify actually returns: development-mode apps no
    // longer get plan, country, followers or email.
    let mut lines = match &app.me {
        Some(u) => {
            let mut l = vec![
                Line::from(Span::styled(
                    u.name().to_string(),
                    Style::new().fg(th().strong).bold(),
                )),
                Line::from(""),
                kv("username", u.id.clone()),
            ];
            let opt = [
                ("plan", u.product.clone()),
                ("country", u.country.clone()),
                (
                    "followers",
                    u.followers.as_ref().map(|f| f.total.to_string()),
                ),
                ("email", u.email.clone()),
            ];
            l.extend(opt.into_iter().filter_map(|(k, v)| v.map(|v| kv(k, v))));
            l
        }
        None => vec![Line::from(Span::styled(
            tr("Loading…"),
            Style::new().fg(th().dim),
        ))],
    };
    if let Some(c) = &app.counts {
        lines.push(Line::from(""));
        let rows = [
            ("playlists", c.playlists),
            ("liked songs", c.liked),
            ("albums", c.albums),
            ("shows", c.shows),
            ("following", c.following.filter(|n| *n > 0)),
        ];
        lines.extend(
            rows.into_iter()
                .filter_map(|(k, v)| v.map(|n| kv(k, n.to_string()))),
        );
    }
    if let Some(url) = app
        .me
        .as_ref()
        .and_then(|u| u.external_urls.as_ref()?.spotify.clone())
    {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            url.trim_start_matches("https://").to_string(),
            Style::new().fg(th().dim).underlined(),
        )));
    }
    let card_h = (lines.len() as u16 + 2).max(5);
    let [card, artists] =
        Layout::vertical([Constraint::Length(card_h), Constraint::Min(3)]).areas(left);
    f.render_widget(Paragraph::new(lines).block(block(tr("Profile"))), card);

    let rows = app.top_artists.iter().enumerate().map(|(i, a)| {
        Row::new(vec![
            Cell::from(format!("{}", i + 1)).style(Style::new().fg(th().dim)),
            Cell::from(a.name.clone()).style(Style::new().fg(th().fg)),
            Cell::from(a.genres.first().cloned().unwrap_or_default())
                .style(Style::new().fg(th().dim)),
        ])
    });
    let t = Table::new(
        rows,
        [
            Constraint::Length(3),
            Constraint::Percentage(55),
            Constraint::Percentage(45),
        ],
    );
    let title = trf("Top artists · {}", &[&tr(app.top_range.label())]);
    let t = pane(t, title, app.pane == Pane::Artists);
    f.render_stateful_widget(t, artists, &mut app.artists_state);

    let [top, recent] =
        Layout::vertical([Constraint::Percentage(60), Constraint::Min(4)]).areas(right);
    let cur = current_uri(app);
    let t = track_table(&app.top_tracks, cur.as_deref(), String::new());
    let title = trf(
        "Top tracks · {} · t to change",
        &[&tr(app.top_range.label())],
    );
    let t = pane(t, title, app.pane == Pane::Tracks);
    f.render_stateful_widget(t, top, &mut app.profile_state);
    let t = track_table(&app.recent, cur.as_deref(), String::new());
    let t = pane(t, tr("Recently played").into(), app.pane == Pane::Recent);
    f.render_stateful_widget(t, recent, &mut app.recent_state);
}

/// One of several lists on screen: only the one keys act on is marked.
fn pane(t: Table<'_>, title: String, focused: bool) -> Table<'_> {
    let b = block(title);
    if focused {
        t.block(b.border_style(Style::new().fg(th().accent)))
            .row_highlight_style(highlight())
    } else {
        t.block(b).row_highlight_style(Style::new())
    }
}

/// The volume in words, a small bar, and which device it belongs to.
fn volume_line(d: &Device) -> Line<'static> {
    const CELLS: usize = 10;
    let dim = Style::new().fg(th().dim);
    let name = Span::styled(format!(" {} ", trf("on {}", &[&d.name])), dim);
    let Some(v) = d.volume_percent else {
        return Line::from(vec![Span::styled(tr("Volume can't be changed"), dim), name]);
    };
    // Any sound at all shows at least one cell.
    let on = (v as usize * CELLS).div_ceil(100).min(CELLS);
    let value = if v == 0 {
        tr("muted").to_string()
    } else {
        format!("{v}%")
    };
    Line::from(vec![
        Span::styled(format!("{} ", tr("Volume")), dim),
        Span::styled("━".repeat(on), Style::new().fg(th().accent)),
        Span::styled("─".repeat(CELLS - on), Style::new().fg(th().faint)),
        Span::styled(format!(" {value}"), Style::new().fg(th().strong).bold()),
        name,
    ])
}

fn draw_player(f: &mut Frame, app: &App, area: Rect) {
    let b = Block::default()
        .style(Style::new().bg(th().bg).fg(th().fg))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(th().border));
    let inner = b.inner(area);
    f.render_widget(b, area);
    let [l1, l2, l3] = Layout::vertical([Constraint::Length(1); 3]).areas(inner);

    let pb = app.playback.now.as_ref();
    let playing = pb.is_some_and(|p| p.is_playing);
    let track = pb.and_then(|p| p.item.as_ref());
    let icon = if playing { "▶" } else { "⏸" };

    let mut left = vec![Span::styled(
        format!(" {icon} "),
        Style::new().fg(th().accent).bold(),
    )];
    match track {
        Some(t) => {
            left.push(Span::styled(
                t.name.clone(),
                Style::new().fg(th().strong).bold(),
            ));
            if app.liked.get(&t.uri) == Some(&true) {
                left.push(Span::styled(" ♥", Style::new().fg(th().red)));
            }
            left.push(Span::styled(
                format!("  {}", t.artist_line()),
                Style::new().fg(th().muted),
            ));
        }
        None => left.push(Span::styled(tr("Not playing"), Style::new().fg(th().dim))),
    }
    let shuffle = pb.is_some_and(|p| p.shuffle_state);
    let repeat = pb.map(|p| p.repeat_state.as_str()).unwrap_or("off");
    let on = |b: bool| {
        if b {
            Style::new().fg(th().accent).bold()
        } else {
            Style::new().fg(th().dim)
        }
    };
    let right = Line::from(vec![
        Span::styled(format!("⇄ {}  ", tr("shuffle")), on(shuffle)),
        Span::styled(
            format!(
                "↻ {} ",
                tr(if repeat == "track" { "track" } else { "repeat" })
            ),
            on(repeat != "off"),
        ),
    ])
    .alignment(Alignment::Right);
    let [ll, lr] = Layout::horizontal([
        Constraint::Min(10),
        Constraint::Length(right.width() as u16 + 1),
    ])
    .areas(l1);
    f.render_widget(Line::from(left), ll);
    f.render_widget(right, lr);

    let dur = track.map(|t| t.duration_ms).unwrap_or(0);
    let pos = app.progress_ms();
    let ratio = if dur > 0 {
        (pos as f64 / dur as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let [t0, gauge, t1] = Layout::horizontal([
        Constraint::Length(9),
        Constraint::Min(5),
        Constraint::Length(9),
    ])
    .areas(l2);
    f.render_widget(Line::from(format!("{:>8}", fmt_ms(pos))).fg(th().dim), t0);
    f.render_widget(
        LineGauge::default()
            .ratio(ratio)
            .label("")
            .filled_style(Style::new().fg(th().accent))
            .unfilled_style(Style::new().fg(th().faint))
            .filled_symbol("━")
            .unfilled_symbol("─"),
        gauge,
    );
    f.render_widget(Line::from(format!(" {}", fmt_ms(dur))).fg(th().dim), t1);

    // Tiny level meter + context.
    let level = (app.analyzer.level * 12.0).round() as usize;
    let meter: Vec<Span> = (0..12)
        .map(|i| {
            Span::styled(
                if i < level { "▮" } else { "▯" },
                Style::new().fg(if i < level {
                    rasta(i as f32 / 12.0)
                } else {
                    th().faint
                }),
            )
        })
        .collect();
    let ctx = pb
        .and_then(|p| p.context.as_ref())
        .map(|c| c.uri.split(':').nth(1).unwrap_or("").to_string())
        .unwrap_or_default();
    let mut l3s = vec![Span::raw(" ")];
    l3s.extend(meter);
    if !ctx.is_empty() {
        l3s.push(Span::styled(
            format!("   {}", trf("from {}", &[&tr(&ctx)])),
            Style::new().fg(th().dim),
        ));
    }
    // Volume matters more than where the music comes from, so it gets its
    // full width and the rest is cut.
    let volume = pb
        .and_then(|p| p.device.as_ref())
        .map(volume_line)
        .unwrap_or_default();
    let [ll, lr] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length((volume.width() as u16).min(l3.width)),
    ])
    .areas(l3);
    f.render_widget(Line::from(l3s), ll);
    f.render_widget(volume, lr);
}

fn draw_footer(f: &mut Frame, app: &App, area: Rect) {
    if let Some(typed) = &app.volume_input {
        let line = Line::from(vec![
            Span::styled(
                format!(" {}: ", tr("Volume (0-100)")),
                Style::new().fg(th().accent),
            ),
            Span::styled(format!("{typed}▏"), Style::new().fg(th().strong)),
            Span::styled(
                format!("  {}", tr("enter to set, esc to cancel")),
                Style::new().fg(th().dim),
            ),
        ]);
        return f.render_widget(line, area);
    }
    if let Some((msg, err, _)) = &app.status {
        let style = if *err {
            Style::new().fg(th().red)
        } else {
            Style::new().fg(th().gold)
        };
        f.render_widget(Line::from(Span::styled(format!(" {msg}"), style)), area);
        return;
    }
    let hints: &[(&str, &str)] = match app.tab {
        Tab::Now if app.showing_text() && !app.playing_episode() => &[
            ("↑/↓", "scroll"),
            (
                "f",
                if app.lyrics_follow {
                    "stop following"
                } else {
                    "follow"
                },
            ),
            ("c", "copy"),
            ("F", "find lyrics"),
            ("L", "visualizer"),
            ("space", "play/pause"),
            ("←/→", "seek"),
        ],
        Tab::Now => &[
            ("space", "play/pause"),
            ("n/p", "next/prev"),
            ("←/→", "seek"),
            ("+/-", "volume"),
            ("v", "visual"),
            (
                "L",
                if app.playing_chapter() {
                    "about"
                } else if app.playing_episode() {
                    "transcript"
                } else {
                    "lyrics"
                },
            ),
            ("d", "devices"),
            ("F", "find lyrics"),
        ],
        _ if app.page().is_some_and(|p| p.kind == PageKind::Mix) => &[
            ("enter", "play/open"),
            ("P", "play"),
            ("a", "queue"),
            ("A/B", "artist/album"),
            ("R", "new list"),
            ("esc", "back"),
        ],
        Tab::Explore if app.page().is_none() => &[("enter", "open")],
        Tab::Podcasts if app.page().is_some() => &[
            ("enter", "play/resume"),
            ("P", "play latest"),
            ("a", "queue"),
            ("esc", "back"),
        ],
        _ if app.page().is_some_and(|p| p.kind == PageKind::Book) => &[
            ("enter", "play/resume"),
            ("P", "continue book"),
            ("a", "queue"),
            ("esc", "back"),
        ],
        Tab::Podcasts | Tab::Audiobooks => &[("enter", "open"), ("R", "refresh"), ("/", "find")],
        _ if app.page().is_some() => &[
            ("enter", "play/open"),
            ("P", "play all"),
            ("a", "queue"),
            ("A/B", "artist/album"),
            ("esc", "back"),
        ],
        Tab::Library | Tab::Explore => {
            &[("enter", "open"), ("P", "play playlist"), ("R", "refresh")]
        }
        Tab::Search => &[
            ("/", "type"),
            ("enter", "play/open"),
            ("P", "play"),
            ("a", "queue"),
            ("A/B", "artist/album"),
        ],
        Tab::Queue => &[
            ("enter", "skip to"),
            ("x", "remove"),
            ("K/J", "move up/down"),
            ("R", "refresh"),
        ],
        Tab::Profile => &[
            ("←/→", "switch list"),
            ("enter", "play/open"),
            ("a", "queue"),
            ("t", "time range"),
            ("S", "save played songs"),
        ],
    };
    let mut spans = vec![Span::raw(" ")];
    for (k, d) in hints.iter().chain(&[("?", "help"), ("q", "quit")]) {
        spans.push(Span::styled(*k, Style::new().fg(th().accent)));
        spans.push(Span::styled(
            format!(" {}  ", tr(d)),
            Style::new().fg(th().dim),
        ));
    }
    f.render_widget(Line::from(spans), area);
}

fn draw_help(f: &mut Frame) {
    let rows = [
        ("Global", ""),
        ("1-8 / tab", "switch view"),
        ("space", "play / pause"),
        ("n / p", "next / previous track"),
        ("← → , .", "seek 10s"),
        ("+ / -", "volume by 5"),
        ("[ / ]", "volume by 1"),
        ("V", "type an exact volume"),
        ("s / r", "shuffle / repeat"),
        ("d", "pick a playback device"),
        ("v", "cycle visualizer style"),
        ("L", "show lyrics / transcript"),
        ("F", "find and pick the right lyrics"),
        ("c", "copy the lyrics"),
        ("f", "lyrics follow the song, or stay put"),
        ("T", "cycle color theme"),
        ("S", "save played songs as a playlist"),
        ("/", "search"),
        ("q / ctrl-c", "quit"),
        ("", ""),
        ("Lists", ""),
        ("j k ↑ ↓ g G", "move"),
        ("enter", "play / open"),
        ("a", "add to queue"),
        ("*", "add to Liked Songs, or remove"),
        ("m", "add to a playlist"),
        ("C", "create a playlist"),
        ("← → h l", "switch list (Profile)"),
        ("x", "remove from the queue (Queue)"),
        ("K / J", "move up / down (Queue)"),
        ("A / B", "go to artist / album"),
        ("P", "play the whole page"),
        ("esc", "back"),
    ];
    let wide = rows.iter().map(|(_, d)| width(tr(d))).max().unwrap_or(0);
    let area = popup(f.area(), (wide as u16 + 20).max(50), rows.len() as u16 + 2);
    f.render_widget(Clear, area);
    let lines: Vec<Line> = rows
        .iter()
        .map(|(k, d)| {
            if d.is_empty() {
                Line::from(Span::styled(tr(k), Style::new().fg(th().gold).bold()))
            } else {
                Line::from(vec![
                    Span::styled(format!("  {k:<14}"), Style::new().fg(th().accent)),
                    Span::styled(tr(d), Style::new().fg(th().fg)),
                ])
            }
        })
        .collect();
    f.render_widget(
        Paragraph::new(lines).block(
            block(tr("Keys · any key to close"))
                .title_bottom(format!(" irie {} ", crate::update::VERSION)),
        ),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Api, Device, PlaybackState, Track};
    use crate::app::Msg;
    use ratatui::{Terminal, backend::TestBackend};
    use std::sync::Arc;

    /// A terminal that, like real ones, blanks the other half of a wide
    /// character in its own background when one half is covered.
    #[test]
    fn wide_characters_leave_no_holes() {
        let area = Rect::new(0, 0, 12, 1);
        let paper = Color::Rgb(240, 235, 225);
        let frame = |text: &str| {
            let mut buf = Buffer::empty(area);
            let style = Style::new().bg(paper);
            ratatui::widgets::Widget::render(
                Paragraph::new(text.to_string()).style(style),
                area,
                &mut buf,
            );
            buf
        };
        let holes = |fix: bool| {
            // Each column: its background, and where its wide character starts.
            let mut term = [(Color::Reset, None::<usize>); 12];
            let mut prev = Buffer::empty(area);
            let mut wide = vec![];
            let mut holes = 0;
            for text in [
                "  사랑해 널",
                " 이 느낌",
                "  a 이대로",
                "슬픔 이젠",
                " 안녕",
                "",
                "  사랑해 널",
            ] {
                let mut next = frame(text);
                if fix {
                    repaint_halves(&mut next, &mut wide);
                }
                for (x, _, cell) in prev.diff(&next) {
                    let (x, w) = (x as usize, cell.cell_width() as usize);
                    for i in x..x + w {
                        if let Some(start) = term[i].1 {
                            term[start] = (Color::Reset, None);
                            term[start + 1] = (Color::Reset, None);
                        }
                    }
                    for t in &mut term[x..x + w] {
                        *t = (cell.bg, (w == 2).then_some(x));
                    }
                }
                holes += term.iter().filter(|t| t.0 != paper).count();
                prev = next;
            }
            holes
        };
        assert!(
            holes(false) > 0,
            "ratatui handles this now: drop repaint_halves"
        );
        assert_eq!(holes(true), 0);
    }

    #[tokio::test]
    async fn says_when_a_newer_irie_is_out() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let api = Api::new(Arc::new(crate::auth::Auth::for_test()));
        let mut app = App::new(api, None, "irie".into(), false, tx);
        let mut term = Terminal::new(TestBackend::new(140, 30)).unwrap();
        let mut screen = |app: &mut App| {
            term.draw(|f| draw(f, app)).unwrap();
            format!("{}", term.backend())
        };
        let shown = screen(&mut app);
        assert!(shown.contains(crate::update::VERSION));
        assert!(!shown.contains("is out"));
        app.on_msg(Msg::Update(Some("99.0.0".into())));
        assert!(screen(&mut app).contains("irie 99.0.0 is out"));
        let hide = KeyEvent::new(KeyCode::Char('U'), KeyModifiers::NONE);
        app.on_event(Event::Key(hide));
        assert!(!screen(&mut app).contains("is out"));
        // The next one shows again.
        app.on_msg(Msg::Update(Some("99.0.1".into())));
        assert!(screen(&mut app).contains("irie 99.0.1 is out"));
    }

    #[test]
    fn wraps_words_and_japanese() {
        assert_eq!(
            wrap_text("the quick brown fox", 10),
            ["the quick", "brown fox"]
        );
        assert_eq!(wrap_text("日本語の勉強", 6), ["日本語", "の勉強"]);
        assert_eq!(wrap_text("", 10), [""]);
        assert_eq!(wrap_text("abcdefgh", 3), ["abc", "def", "gh"]);
    }

    #[tokio::test]
    async fn podcasts_open_resume_and_show_transcripts() {
        use crate::api::{Named, ResumePoint, Show};
        use crate::lyrics::Lyrics;
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let api = Api::new(Arc::new(crate::auth::Auth::for_test()));
        let mut app = App::new(api, None, "irie".into(), false, tx);
        let ep = Track {
            name: "Tea in Japanese".into(),
            uri: "spotify:episode:1".into(),
            duration_ms: 600_000,
            show: Some(Named {
                name: "Tea Talk".into(),
                uri: "spotify:show:1".into(),
                ..Default::default()
            }),
            release_date: Some("2026-12-01".into()),
            resume_point: Some(ResumePoint {
                fully_played: false,
                resume_position_ms: 60_000,
            }),
            ..Default::default()
        };
        assert_eq!(ep.resume_ms(), 60_000);
        app.on_msg(Msg::Shows(vec![Show {
            id: "1".into(),
            name: "Tea Talk".into(),
            uri: "spotify:show:1".into(),
            publisher: "Ann".into(),
            total_episodes: 12,
        }]));
        app.tab = Tab::Podcasts;
        app.pages.entry(Tab::Podcasts).or_default().push(Page {
            kind: PageKind::Show,
            key: "spotify:show:1".into(),
            title: "Tea Talk".into(),
            subtitle: "Ann".into(),
            rows: vec![Item::Track(ep.clone())],
            state: TableState::default().with_selected(Some(0)),
            loading: false,
        });
        let screen = |app: &mut App, w, h| {
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| draw(f, app)).unwrap();
            let buf = term.backend().buffer().clone();
            let text: String = (0..buf.area.height)
                .map(|y| {
                    (0..buf.area.width)
                        .map(|x| buf[(x, y)].symbol())
                        .collect::<String>()
                        + "\n"
                })
                .collect();
            if std::env::var_os("IRIE_DUMP").is_some() {
                println!("{text}");
            }
            text
        };
        let s = screen(&mut app, 120, 20);
        assert!(
            s.contains("Podcasts (1)") && s.contains("2026-12-01") && s.contains("9:00 left"),
            "{s}"
        );
        screen(&mut app, 24, 9);

        // Playing the episode shows its transcript without pressing anything.
        app.on_msg(Msg::Playback(Some(PlaybackState {
            is_playing: false,
            progress_ms: Some(65_000),
            item: Some(ep.clone()),
            ..Default::default()
        })));
        app.lyrics.insert(
            ep.uri.clone(),
            Some(Lyrics::Synced(vec![
                (0, "Welcome to the show.".into()),
                (64_000, "Green tea is called ryokucha.".into()),
                (70_000, "Let's begin.".into()),
            ])),
        );
        app.tab = Tab::Now;
        assert!(app.showing_text());
        let s = screen(&mut app, 100, 24);
        assert!(
            s.contains("Green tea is called ryokucha.") && s.contains("from the podcast"),
            "{s}"
        );
        app.on_event(Event::Key(KeyEvent::new(
            KeyCode::Char('L'),
            KeyModifiers::NONE,
        )));
        assert!(!app.showing_text(), "L switches to the visualizer");
        assert!(!app.show_lyrics, "songs keep their own setting");
    }

    #[tokio::test]
    async fn audiobooks_mark_locked_chapters_and_describe_the_book() {
        use crate::api::{Audiobook, Named, Person};
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let api = Api::new(Arc::new(crate::auth::Auth::for_test()));
        let mut app = App::new(api, None, "irie".into(), false, tx);
        // As playback reports a chapter: an episode of a "show".
        let chapter = |n: u32, playable: bool| Track {
            name: format!("Chapter {n}"),
            uri: format!("spotify:episode:{n}"),
            duration_ms: 600_000,
            is_playable: Some(playable),
            show: Some(Named {
                name: "The Tea Book".into(),
                uri: "spotify:show:b".into(),
                description: Some("Author(s): Ann Lee\nA book about tea.".into()),
            }),
            ..Default::default()
        };
        app.on_msg(Msg::Books(vec![Audiobook {
            name: "The Tea Book".into(),
            uri: "spotify:show:b".into(),
            authors: vec![Person {
                name: "Ann Lee".into(),
            }],
            ..Default::default()
        }]));
        app.tab = Tab::Audiobooks;
        app.pages.entry(Tab::Audiobooks).or_default().push(Page {
            kind: PageKind::Book,
            key: "spotify:show:b".into(),
            title: "The Tea Book".into(),
            subtitle: "by Ann Lee".into(),
            rows: vec![
                Item::Track(chapter(1, false)),
                Item::Track(chapter(2, true)),
            ],
            state: TableState::default().with_selected(Some(0)),
            loading: false,
        });
        let screen = |app: &mut App, w, h| {
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| draw(f, app)).unwrap();
            let buf = term.backend().buffer().clone();
            let text: String = (0..buf.area.height)
                .map(|y| {
                    (0..buf.area.width)
                        .map(|x| buf[(x, y)].symbol())
                        .collect::<String>()
                        + "\n"
                })
                .collect();
            if std::env::var_os("IRIE_DUMP").is_some() {
                println!("{text}");
            }
            text
        };
        let s = screen(&mut app, 130, 20);
        assert!(
            s.contains("8 Audiobooks") && s.contains("Audiobooks (1)") && s.contains("AUDIOBOOK "),
            "{s}"
        );
        assert_eq!(s.matches("locked").count(), 1, "{s}");
        assert!(screen(&mut app, 100, 20).contains("8 Books"));
        assert!(screen(&mut app, 60, 20).contains("7 │ 8 Books"));

        // A locked chapter explains itself instead of playing.
        app.on_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        assert!(screen(&mut app, 130, 20).contains("need to buy this book"));

        let playing = chapter(2, true);
        let about = crate::transcript::fetch(&playing).await.unwrap();
        app.lyrics.insert(playing.uri.clone(), Some(about));
        app.on_msg(Msg::Playback(Some(PlaybackState {
            item: Some(playing),
            ..Default::default()
        })));
        app.tab = Tab::Now;
        app.status = None;
        let s = screen(&mut app, 100, 24);
        assert!(
            s.contains("Now Playing · audiobook") && s.contains("A book about tea."),
            "{s}"
        );
    }

    #[tokio::test]
    async fn renders_every_view_at_several_sizes() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let api = Api::new(Arc::new(crate::auth::Auth::for_test()));
        let mut app = App::new(api, None, "irie".into(), false, tx);
        let track = Track {
            name: "Three Little Birds".into(),
            uri: "spotify:track:1".into(),
            duration_ms: 180_000,
            ..Default::default()
        };
        app.on_msg(Msg::Playback(Some(PlaybackState {
            is_playing: true,
            progress_ms: Some(42_000),
            item: Some(track.clone()),
            repeat_state: "off".into(),
            device: Some(Device {
                id: Some("d".into()),
                name: "Phone".into(),
                is_active: true,
                ..Default::default()
            }),
            ..Default::default()
        })));
        app.on_msg(Msg::Top {
            artists: vec![],
            tracks: vec![track.clone(); 30],
            recent: vec![track.clone(); 5],
        });
        app.analyzer.bands = (0..40)
            .map(|i| ((i as f32) * 0.37).sin().abs() * 0.9)
            .collect();
        app.analyzer.peaks = vec![0.9; 40];

        if let Some(pb) = &mut app.playback.now {
            pb.is_playing = false;
        }
        for (n, (w, h)) in [(200, 60), (100, 30), (60, 16), (20, 8)]
            .into_iter()
            .enumerate()
        {
            crate::theme::set(crate::theme::ThemeName::ALL[n * 2 % 9]);
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            for tab in Tab::ALL {
                app.tab = tab;
                for mode in [Mode::Bars, Mode::Mirror, Mode::Wave, Mode::Cats] {
                    app.viz_mode = mode;
                    term.draw(|f| draw(f, &mut app)).unwrap();
                }
            }
            app.tab = Tab::Now;
            app.help = true;
            app.devices = Some((
                vec![Device {
                    name: "irie".into(),
                    ..Default::default()
                }],
                TableState::default(),
            ));
            term.draw(|f| draw(f, &mut app)).unwrap();
            app.help = false;
            app.devices = None;
        }
        // A theme that paints its own background must cover every cell: any
        // left at the terminal's default shows up as a black box.
        let mut holes = std::collections::BTreeSet::new();
        for theme in crate::theme::ThemeName::ALL {
            crate::theme::set(theme);
            if th().bg == Color::Reset {
                continue;
            }
            for tab in Tab::ALL {
                for mode in [Mode::Bars, Mode::Mirror, Mode::Wave, Mode::Cats] {
                    for popup in ["", "help", "devices"] {
                        app.tab = tab;
                        app.viz_mode = mode;
                        app.help = popup == "help";
                        app.devices = (popup == "devices").then(|| {
                            (
                                vec![Device {
                                    name: "irie".into(),
                                    ..Default::default()
                                }],
                                TableState::default(),
                            )
                        });
                        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
                        term.draw(|f| draw(f, &mut app)).unwrap();
                        let n = term
                            .backend()
                            .buffer()
                            .content
                            .iter()
                            .filter(|c| c.bg == Color::Reset)
                            .count();
                        if n > 0 {
                            holes.insert(format!(
                                "{} / {} / {} / {popup}: {n} cells",
                                theme.label(),
                                tab.title(),
                                mode.label()
                            ));
                        }
                    }
                }
            }
        }
        app.help = false;
        app.devices = None;
        assert!(
            holes.is_empty(),
            "unpainted cells:\n{}",
            holes.into_iter().collect::<Vec<_>>().join("\n")
        );

        // Pages: artist (tracks + albums), album and playlist, on several tabs.
        use crate::api::{Album, Named};
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        let album = Album {
            name: "Exodus".into(),
            uri: "spotify:album:x".into(),
            release_date: Some("1977-06-03".into()),
            total_tracks: Some(10),
            album_type: Some("album".into()),
            ..Default::default()
        };
        let t = Track {
            name: "Jamming".into(),
            uri: "spotify:track:j".into(),
            duration_ms: 211_000,
            artists: vec![Named {
                name: "Bob Marley".into(),
                uri: "spotify:artist:b".into(),
                ..Default::default()
            }],
            album: Some(album.clone()),
            ..Default::default()
        };
        let mk = |kind, rows: Vec<Item>| Page {
            kind,
            key: "spotify:x".into(),
            title: "Bob Marley & The Wailers".into(),
            subtitle: "1977 · album · 10 tracks".into(),
            rows,
            state: TableState::default().with_selected(Some(0)),
            loading: false,
        };
        for (tab, kind) in [
            (Tab::Search, PageKind::Artist),
            (Tab::Library, PageKind::Playlist),
            (Tab::Now, PageKind::Album),
            (Tab::Queue, PageKind::Artist),
        ] {
            app.tab = tab;
            app.pages.entry(tab).or_default().push(mk(
                kind,
                vec![Item::Track(t.clone()), Item::Album(album.clone())],
            ));
            for (w, h) in [(160, 45), (80, 24), (40, 12)] {
                let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
                term.draw(|f| draw(f, &mut app)).unwrap();
            }
        }
        app.tab = Tab::Search;
        app.pages
            .get_mut(&Tab::Search)
            .unwrap()
            .push(mk(PageKind::Album, vec![]));
        let esc = Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        app.on_event(esc.clone());
        assert_eq!(app.pages[&Tab::Search].len(), 1, "esc goes back one page");
        assert_eq!(app.page().unwrap().kind, PageKind::Artist);
        app.on_event(esc);
        assert!(app.page().is_none(), "esc again returns to search results");
        assert_eq!(
            app.pages[&Tab::Library].len(),
            1,
            "other tabs keep their pages"
        );

        // Profile: only the fields Spotify returns, plus library counts.
        app.me = Some(crate::api::User {
            id: "8f3qasq4layqcxin5yd6i6bx2".into(),
            display_name: Some("Jovan".into()),
            external_urls: Some(crate::api::ExternalUrls {
                spotify: Some("https://open.spotify.com/user/8f3qasq4layqcxin5yd6i6bx2".into()),
            }),
            ..Default::default()
        });
        app.counts = Some(crate::api::LibraryCounts {
            playlists: Some(12),
            liked: Some(39),
            albums: Some(162),
            shows: Some(2),
            following: Some(0),
        });
        app.pages.clear();
        app.tab = Tab::Profile;
        let mut term = Terminal::new(TestBackend::new(110, 26)).unwrap();
        term.draw(|f| draw(f, &mut app)).unwrap();
        let buf = term.backend().buffer().clone();
        let screen: String = (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
                    + "\n"
            })
            .collect();
        assert!(screen.contains("liked songs 39") && screen.contains("albums      162"));
        assert!(
            !screen.contains("email") && !screen.contains("following"),
            "hides missing and zero fields"
        );
        if std::env::var_os("IRIE_DUMP").is_some() {
            println!("{screen}");
        }

        // Lyrics view: synced, plain, not found and loading, at several sizes.
        {
            use crate::lyrics::{Lyrics, parse_lrc};
            app.pages.clear();
            app.tab = Tab::Now;
            app.show_lyrics = true;
            let uri = app
                .playback
                .now
                .as_ref()
                .and_then(|p| p.item.as_ref())
                .map(|t| t.uri.clone())
                .unwrap();
            let synced = Lyrics::Synced(parse_lrc(
                "[00:05.00]Don't worry\n[00:10.00]\n[00:42.00]about a thing\n[01:30.00]last line",
            ));
            for l in [
                Some(synced),
                Some(Lyrics::Notes(
                    vec!["notes are long enough to wrap at small sizes".into(); 40],
                )),
                Some(Lyrics::Plain(vec!["one".into(); 80])),
                Some(Lyrics::NotFound),
                Some(Lyrics::Instrumental),
                None,
            ] {
                app.lyrics.insert(uri.clone(), l);
                for (w, h) in [(120, 40), (60, 16), (24, 9)] {
                    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
                    term.draw(|f| draw(f, &mut app)).unwrap();
                }
            }
            app.show_lyrics = false;
        }

        // IRIE_DUMP_HTML=<dir>: write a colored HTML preview of every theme.
        if let Some(dir) = std::env::var_os("IRIE_DUMP_HTML") {
            app.pages.clear();
            app.tab = Tab::Now;
            app.viz_mode = Mode::Bars;
            app.analyzer.bands = (0..36)
                .map(|i| {
                    (0.95 - (i as f32 / 36.0) * 0.6)
                        * (0.75 + 0.25 * ((i as f32) * 0.9).sin().abs())
                })
                .collect();
            app.analyzer.peaks = app
                .analyzer
                .bands
                .iter()
                .map(|b| (b + 0.06).min(1.0))
                .collect();
            app.analyzer.level = 0.7;
            for theme in crate::theme::ThemeName::ALL {
                crate::theme::set(theme);
                let mut term = Terminal::new(TestBackend::new(110, 28)).unwrap();
                term.draw(|f| draw(f, &mut app)).unwrap();
                let buf = term.backend().buffer().clone();
                let css = |c: Color, dflt: &str| match c {
                    Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
                    Color::White => "#ffffff".into(),
                    Color::Black => "#000000".into(),
                    _ => dflt.into(),
                };
                let (dfg, dbg) = if matches!(
                    theme,
                    crate::theme::ThemeName::Dark | crate::theme::ThemeName::HalftoneDark
                ) {
                    ("#e1e1e6", "#16171a")
                } else {
                    ("#1c1c1a", "#f4f0e6")
                };
                let mut html = String::new();
                for y in 0..buf.area.height {
                    for x in 0..buf.area.width {
                        let c = &buf[(x, y)];
                        let sym = c
                            .symbol()
                            .replace('&', "&amp;")
                            .replace('<', "&lt;")
                            .replace('>', "&gt;");
                        let bold = if c.modifier.contains(Modifier::BOLD) {
                            "font-weight:700;"
                        } else {
                            ""
                        };
                        html.push_str(&format!(
                            "<span style=\"color:{};background:{};{bold}\">{}</span>",
                            css(c.fg, dfg),
                            css(c.bg, dbg),
                            if sym.is_empty() { " ".into() } else { sym }
                        ));
                    }
                    html.push('\n');
                }
                let path = std::path::Path::new(&dir).join(format!("{}.html", theme.label()));
                std::fs::write(
                    &path,
                    format!("<pre style=\"background:{dbg};\">{html}</pre>"),
                )
                .unwrap();
            }
        }
    }

    #[tokio::test]
    async fn profile_lists_explore_and_volume() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let api = Api::new(Arc::new(crate::auth::Auth::for_test()));
        let mut app = App::new(api, None, "irie".into(), false, tx);
        let press = |app: &mut App, c| {
            app.on_event(Event::Key(KeyEvent::new(c, KeyModifiers::NONE)));
        };
        let show = |app: &mut App, w| {
            let mut term = Terminal::new(TestBackend::new(w, 24)).unwrap();
            term.draw(|f| draw(f, app)).unwrap();
            let buf = term.backend().buffer().clone();
            (buf.content.chunks(w as usize))
                .map(|r| r.iter().map(|c| c.symbol()).collect::<String>() + "\n")
                .collect::<String>()
        };
        let song = |n: &str| Track {
            name: n.into(),
            uri: format!("spotify:track:{n}"),
            ..Default::default()
        };
        app.tab = Tab::Profile;
        app.on_msg(Msg::Top {
            artists: vec![crate::api::Artist {
                name: "Dennis Brown".into(),
                uri: "spotify:artist:x".into(),
                ..Default::default()
            }],
            tracks: vec![song("t1"), song("t2")],
            recent: vec![song("r1"), song("r2"), song("r3")],
        });
        assert_eq!(app.pane, Pane::Tracks);
        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::Char('j'));
        assert_eq!(app.recent_state.selected(), Some(1));
        assert_eq!(app.profile_state.selected(), Some(0), "others stay put");
        press(&mut app, KeyCode::Char('l'));
        assert_eq!(app.pane, Pane::Artists, "wraps around");
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.page().unwrap().title, "Dennis Brown");
        press(&mut app, KeyCode::Esc);

        press(&mut app, KeyCode::Char('3'));
        assert_eq!(app.tab, Tab::Explore);
        assert!(show(&mut app, 110).contains("Weekly mix"));
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.page().unwrap().kind, PageKind::Mix);

        let device = |volume| crate::api::Device {
            name: "Kitchen".into(),
            volume_percent: volume,
            ..Default::default()
        };
        for (v, want) in [
            (Some(65), "Volume ━━━━━━━─── 65% on Kitchen"),
            (Some(1), "Volume ━───────── 1% on Kitchen"),
            (Some(0), "Volume ────────── muted on Kitchen"),
            (None, "Volume can't be changed on Kitchen"),
        ] {
            app.on_msg(Msg::Playback(Some(crate::api::PlaybackState {
                device: Some(device(v)),
                ..Default::default()
            })));
            for w in [110, 60] {
                assert!(show(&mut app, w).contains(want), "{want} at {w}");
            }
            show(&mut app, 20);
        }
    }

    #[tokio::test]
    async fn save_form_counts_songs_and_types_into_fields() {
        use crate::history::Play;
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let api = Api::new(Arc::new(crate::auth::Auth::for_test()));
        let mut app = App::new(api, None, "irie".into(), false, tx);
        assert_eq!(Tab::ALL[0], Tab::Profile);
        assert_eq!(app.tab, Tab::Now, "still opens on Now Playing");
        let now = chrono::Local::now().timestamp_millis();
        let play = |min: i64, uri: &str| Play {
            at: now - min * 60_000,
            uri: uri.into(),
            name: uri.into(),
            artist: String::new(),
            ms: 180_000,
        };
        app.save_form = Some(SaveForm {
            fields: ["1h".into(), "now".into(), "Tea".into()],
            focus: 0,
            plays: Some(vec![
                play(90, "a"),
                play(30, "b"),
                play(20, "c"),
                play(10, "b"),
            ]),
            busy: false,
        });
        let screen = |app: &mut App| {
            let mut term = Terminal::new(TestBackend::new(100, 24)).unwrap();
            term.draw(|f| draw(f, app)).unwrap();
            let buf = term.backend().buffer().clone();
            (0..buf.area.height)
                .map(|y| {
                    (0..buf.area.width)
                        .map(|x| buf[(x, y)].symbol())
                        .collect::<String>()
                        + "\n"
                })
                .collect::<String>()
        };
        let s = screen(&mut app);
        assert!(
            s.contains("2 songs, 6:00") && s.contains("Creates a new private playlist"),
            "{s}"
        );
        if std::env::var_os("IRIE_DUMP").is_some() {
            println!("{s}");
        }
        // Typing goes to the form: q and 2 must not quit or switch tabs.
        for c in [
            KeyCode::Backspace,
            KeyCode::Backspace,
            KeyCode::Char('2'),
            KeyCode::Char('h'),
            KeyCode::Tab,
            KeyCode::Tab,
            KeyCode::Char('q'),
        ] {
            app.on_event(Event::Key(KeyEvent::new(c, KeyModifiers::NONE)));
        }
        let form = app.save_form.as_ref().unwrap();
        assert_eq!(form.fields, ["2h", "now", "Teaq"]);
        assert!(app.running && app.tab == Tab::Now);
        assert!(screen(&mut app).contains("3 songs, 9:00"));
        app.on_event(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        assert!(app.save_form.is_none());
    }

    /// `cargo test --release frame_cost -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn frame_cost() {
        use std::cell::Cell;
        use std::rc::Rc;
        struct Count(Rc<Cell<usize>>);
        impl std::io::Write for Count {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.set(self.0.get() + b.len());
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let api = Api::new(Arc::new(crate::auth::Auth::for_test()));
        let mut app = App::new(api, None, "irie".into(), false, tx);
        app.on_msg(Msg::Playback(Some(PlaybackState {
            is_playing: false,
            item: Some(Track {
                name: "Song".into(),
                uri: "spotify:track:1".into(),
                duration_ms: 180_000,
                ..Default::default()
            }),
            ..Default::default()
        })));
        app.tab = Tab::Now;
        // Kick drum at 120 bpm under a chord with some noise.
        let (rate, size) = (48_000.0f32, crate::visualizer::FFT_SIZE);
        let mut seed = 1u32;
        let signal: Vec<f32> = (0..(rate * 11.0) as usize)
            .map(|i| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let t = i as f32 / rate;
                let k = t % 0.5;
                let tau = std::f32::consts::TAU;
                0.5 * (-k * 18.0).exp() * (tau * 60.0 * k).sin()
                    + 0.1 * (tau * 440.0 * t).sin() * (1.0 + (t * 5.0).sin())
                    + 0.08 * (-((t % 0.25) * 20.0)).exp() * (seed as f32 / u32::MAX as f32 - 0.5)
            })
            .collect();
        for theme in crate::theme::ThemeName::ALL {
            for mode in [Mode::Bars, Mode::Mirror, Mode::Wave, Mode::Cats] {
                crate::theme::set(theme);
                app.viz_mode = mode;
                app.analyzer = Default::default();
                app.analyzer.sample_rate = rate;
                let bytes = Rc::new(Cell::new(0));
                let mut term = Terminal::with_options(
                    ratatui::backend::CrosstermBackend::new(Count(bytes.clone())),
                    ratatui::TerminalOptions {
                        viewport: ratatui::Viewport::Fixed(Rect::new(0, 0, 200, 50)),
                    },
                )
                .unwrap();
                let (mut spent, mut worst) = (std::time::Duration::ZERO, 0);
                for n in 0..300 {
                    let end = size + n * 1600;
                    app.analyzer
                        .samples
                        .copy_from_slice(&signal[end - size..end]);
                    let before = bytes.get();
                    let at = std::time::Instant::now();
                    app.analyzer.update(app.viz_bands, true);
                    crate::theme::tick(app.analyzer.pulse);
                    term.draw(|f| draw(f, &mut app)).unwrap();
                    spent += at.elapsed();
                    if n > 0 {
                        worst = worst.max(bytes.get() - before);
                    }
                }
                println!(
                    "{:15} {:12} {:5} us/frame {:6} bytes/frame, worst {:6}",
                    theme.label(),
                    mode.label(),
                    spent.as_micros() / 300,
                    bytes.get() / 300,
                    worst
                );
            }
        }
        crate::theme::set(crate::theme::ThemeName::Dark);
    }
}

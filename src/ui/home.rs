//! The home page: a run-first control column alongside a fixed traffic card.
//!
//! Wide terminals place four vertically separated cards beside the traffic
//! card with no horizontal gutter; narrow terminals stack all five. The first
//! card keeps state and `(s)` start/stop, `(S)` restart, `(p)` system proxy,
//! `(t)` TUN, and `(m)` mode visible before any scrolling. The subscription
//! and network cards retain `(u)` / `(U)` and `(i)` respectively.
//! To add a subscription, switch to Profiles with `3`, then press `a`.
//!
//! The page is drawn into an off-screen buffer and then blitted to preserve
//! the existing scrolling and resize behavior.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};

use crate::app::App;
use crate::model::{Mode, format_date, humanize_bytes, humanize_rate, unix_now};
use crate::protocol::CoreState;
use crate::ui::block;
use crate::ui::text;
use crate::ui::text::{compact_bytes, ellipsize, pad};
use crate::ui::theme::Theme;

/// From this width the panels are laid out in two columns.
pub const WIDE: u16 = 96;
/// A single empty column separates side-by-side cards; stacked cards touch.
const HORIZONTAL_GAP: u16 = 1;
/// Width of the label column inside a panel.
const LABEL: usize = 9;
/// Content rows of the traffic panel when it is stacked in one column.
const STACKED_TRAFFIC: u16 = 12;

pub fn draw(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    if area.width < 24 || area.height < 3 {
        return;
    }
    let wide = area.width >= WIDE;
    let left_card_width = if wide {
        (area.width - HORIZONTAL_GAP) / 2
    } else {
        area.width
    };
    let right_card_width = if wide {
        area.width - HORIZONTAL_GAP - left_card_width
    } else {
        0
    };
    let left_width = usize::from(left_card_width.saturating_sub(2));
    let traffic_width = usize::from(if wide {
        right_card_width.saturating_sub(2)
    } else {
        area.width.saturating_sub(2)
    });

    let mut left = vec![
        panel(
            crate::i18n::t("home.panel.run"),
            run_lines(app, theme, left_width),
        ),
        panel(
            crate::i18n::t("home.panel.subscription"),
            subscription_lines(app, theme, left_width),
        ),
        panel(
            crate::i18n::t("home.panel.core"),
            core_info_lines(app, theme, left_width),
        ),
        panel(
            crate::i18n::t("home.panel.network"),
            network_info_lines(app, theme, left_width),
        ),
    ];

    // A stacked traffic card must fit in the scroll viewport as one complete
    // card even at the 60×16 minimum: reserve one row for the scroll cue and
    // two for its own borders before sizing its graph.
    let traffic_height = if wide {
        area.height.saturating_sub(2)
    } else {
        STACKED_TRAFFIC.min(area.height.saturating_sub(3))
    };
    // Include the traffic card before allocating genuinely spare information rows.
    let natural = stack_height(&left) + if wide { 0 } else { traffic_height + 2 };
    let capacity = u16::try_from(extras(app, theme, left_width).len()).unwrap_or(0);
    let grow_by = area.height.saturating_sub(natural).min(capacity);
    left = grow(app, theme, left, left_width, grow_by);

    let page_height = stack_height(&left) + if wide { 0 } else { traffic_height + 2 };
    let traffic = Panel {
        title: crate::i18n::t("home.panel.traffic"),
        height: traffic_height,
        lines: traffic_lines(app, theme, traffic_width, usize::from(traffic_height)),
    };

    let scrollable = page_height > area.height;
    let viewport = if scrollable {
        area.height.saturating_sub(1).max(3)
    } else {
        area.height
    };
    let max_scroll = page_height.saturating_sub(viewport);
    let scroll = app.home_scroll.min(max_scroll);
    app.home_scroll = scroll;

    let mut page = Buffer::empty(Rect::new(0, 0, area.width, page_height));
    let mut y = 0u16;
    for card in &left {
        draw_card(
            &mut page,
            Rect::new(0, y, left_card_width, card.height + 2),
            card,
            theme,
        );
        y = y.saturating_add(card.height + 2);
    }
    if !wide {
        draw_card(
            &mut page,
            Rect::new(0, y, area.width, traffic.height + 2),
            &traffic,
            theme,
        );
    }

    let target = frame.buffer_mut();
    for row in 0..viewport {
        let source = row + scroll;
        if source >= page_height {
            break;
        }
        for x in 0..if wide { left_card_width } else { area.width } {
            target[(area.x + x, area.y + row)] = page[(x, source)].clone();
        }
    }
    if wide {
        // The traffic chart stays visible while the control cards scroll.
        draw_card(
            frame.buffer_mut(),
            Rect::new(
                area.x + left_card_width + HORIZONTAL_GAP,
                area.y,
                right_card_width,
                area.height,
            ),
            &traffic,
            theme,
        );
    }

    if scrollable && area.width > 12 {
        let percent = if max_scroll == 0 {
            100
        } else {
            ((scroll as u32 * 100) / max_scroll as u32).min(100)
        };
        let above = if scroll > 0 { theme.up() } else { " " };
        let below = if scroll < max_scroll {
            theme.down()
        } else {
            " "
        };
        let label = format!("{above}{below} {percent}% ");
        let width = u16::try_from(text::width(&label))
            .unwrap_or(0)
            .min(left_card_width);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(label, theme.dim()))),
            Rect {
                x: area.x + left_card_width - width,
                y: area.bottom().saturating_sub(1),
                width,
                height: 1,
            },
        );
    }
}

/// One card: a title for its own border and the lines inside it.
struct Panel {
    title: &'static str,
    height: u16,
    lines: Vec<Line<'static>>,
}

/// A panel sized to its content: no hidden clipping, no padded rows.
fn panel(title: &'static str, lines: Vec<Line<'static>>) -> Panel {
    Panel {
        title,
        height: u16::try_from(lines.len()).unwrap_or(1).max(1),
        lines,
    }
}

fn stack_height(panels: &[Panel]) -> u16 {
    panels.iter().map(|panel| panel.height + 2).sum()
}

fn draw_card(page: &mut Buffer, area: Rect, card: &Panel, theme: &Theme) {
    let title = Line::from(Span::styled(
        format!(" {} ", card.title),
        theme.accent_bold(),
    ));
    let border = block(theme, false).title(title);
    let inner = border.inner(area);
    border.render(area, page);
    Paragraph::new(card.lines.clone()).render(inner, page);
}

// ----- card content --------------------------------------------------------

fn run_lines(app: &App, theme: &Theme, width: usize) -> Vec<Line<'static>> {
    let (symbol, style) = match &app.core.state {
        CoreState::Starting => (theme.spinner(app.spinner), theme.warn()),
        CoreState::Running => ("", theme.ok()),
        CoreState::External => ("", theme.warn()),
        CoreState::Stopped => ("", theme.dim()),
        CoreState::Error(_) => ("", theme.error()),
    };
    let status = if symbol.is_empty() {
        app.core.state.label().to_string()
    } else {
        format!("{symbol} {}", app.core.state.label())
    };
    let proxy = match &app.sysproxy {
        // The layer matters: on Linux "session" means terminals are covered but
        // GUI apps only see it after the next login.
        Some(state) => crate::i18n::t_args(
            "home.proxy_on",
            &[("server", &state.server), ("layer", state.layer_label())],
        ),
        None => crate::i18n::t("home.off").to_string(),
    };
    let tun = if app.settings.tun {
        crate::i18n::t("home.on").to_string()
    } else if crate::privilege::is_elevated() {
        crate::i18n::t("home.off").to_string()
    } else {
        crate::i18n::t("home.needs_admin").to_string()
    };
    // Keep all five operational rows ahead of optional diagnostics so that
    // start/stop, mode, proxy and TUN are visible even at 60×16.
    let mut lines = vec![
        row(
            crate::i18n::t("home.row.status"),
            vec![Span::styled(status, style)],
            theme,
            width,
        ),
        row(
            crate::i18n::t("home.row.mode"),
            mode_spans(app, theme),
            theme,
            width,
        ),
        row(
            crate::i18n::t("home.row.system"),
            vec![
                key(theme, "p"),
                Span::raw(format!(" {} ", crate::i18n::t("home.row.proxy"))),
                Span::styled(
                    proxy,
                    if app.sysproxy.is_some() {
                        theme.ok()
                    } else {
                        theme.dim()
                    },
                ),
            ],
            theme,
            width,
        ),
        row(
            crate::i18n::t("home.row.tun"),
            vec![
                key(theme, "t"),
                Span::raw(" "),
                Span::styled(
                    tun,
                    if app.settings.tun {
                        theme.ok()
                    } else {
                        theme.dim()
                    },
                ),
            ],
            theme,
            width,
        ),
    ];
    match &app.core.state {
        CoreState::External => lines.push(text_row(
            crate::i18n::t("home.row.owner"),
            crate::i18n::t("home.external_core").to_string(),
            theme,
            width,
        )),
        CoreState::Starting => lines.push(text_row(
            crate::i18n::t("home.row.action"),
            crate::i18n::t("home.starting_wait").to_string(),
            theme,
            width,
        )),
        CoreState::Running => lines.push(row(
            crate::i18n::t("home.row.action"),
            action_spans(
                &[
                    ("s", crate::i18n::t("home.action.stop")),
                    ("S", crate::i18n::t("home.action.restart")),
                ],
                theme,
            ),
            theme,
            width,
        )),
        CoreState::Stopped | CoreState::Error(_) => lines.push(row(
            crate::i18n::t("home.row.action"),
            action_spans(&[("s", crate::i18n::t("home.action.start"))], theme),
            theme,
            width,
        )),
    }
    if app.runtime_stale {
        lines.push(text_row(
            crate::i18n::t("home.row.config"),
            match &app.core.state {
                CoreState::External => crate::i18n::t("home.disk_newer_external"),
                CoreState::Running => crate::i18n::t("home.disk_newer_s"),
                CoreState::Stopped | CoreState::Error(_) => crate::i18n::t("home.disk_newer_start"),
                CoreState::Starting => crate::i18n::t("home.disk_newer_startup"),
            }
            .to_string(),
            theme,
            width,
        ));
    }
    if let Some(error) = &app.core.error {
        for line in error.lines().take(2) {
            lines.push(Line::from(Span::styled(
                ellipsize(line, width),
                theme.error(),
            )));
        }
    }
    lines
}

fn core_info_lines(app: &App, theme: &Theme, width: usize) -> Vec<Line<'static>> {
    let mut lines = vec![
        text_row(
            crate::i18n::t("home.row.version"),
            app.core.version.clone().unwrap_or_else(|| "-".to_string()),
            theme,
            width,
        ),
        text_row(
            crate::i18n::t("home.row.runtime"),
            match (app.core.started_at, app.core.pid) {
                (Some(started), pid) => crate::i18n::t_args(
                    "home.uptime",
                    &[
                        ("up", &duration(started.elapsed().as_secs())),
                        (
                            "pid",
                            &pid.map(|pid| pid.to_string())
                                .unwrap_or_else(|| "-".to_string()),
                        ),
                        ("rules", &app.core.rules.to_string()),
                    ],
                ),
                (None, Some(pid)) => crate::i18n::t_args(
                    "home.started_earlier",
                    &[
                        ("pid", &pid.to_string()),
                        ("rules", &app.core.rules.to_string()),
                    ],
                ),
                (None, None) => "-".to_string(),
            },
            theme,
            width,
        ),
        text_row(
            crate::i18n::t("home.row.inbound"),
            format!(
                "{} :{}",
                crate::i18n::t("home.mixed"),
                app.settings.mixed_port
            ),
            theme,
            width,
        ),
        text_row(
            crate::i18n::t("home.row.api"),
            format!("{}:{}", app.settings.api_host, app.settings.api_port),
            theme,
            width,
        ),
    ];
    if app.core.state != CoreState::External
        && app.core.started_at.is_none()
        && app.core.pid.is_some()
    {
        lines.push(text_row(
            crate::i18n::t("home.row.owner"),
            crate::i18n::t("home.detached").to_string(),
            theme,
            width,
        ));
    }
    lines
}

fn subscription_lines(app: &App, theme: &Theme, width: usize) -> Vec<Line<'static>> {
    let selected = app.profiles.selected.as_ref().and_then(|uid| {
        app.profiles
            .items
            .iter()
            .find(|profile| &profile.uid == uid)
    });
    let Some(profile) = selected else {
        return vec![
            text_row(
                crate::i18n::t("home.row.profile"),
                crate::i18n::t("home.none_selected").to_string(),
                theme,
                width,
            ),
            row(
                crate::i18n::t("home.row.action"),
                action_spans(
                    &[(
                        if theme.unicode { "3→a" } else { "3>a" },
                        crate::i18n::t("home.action.add"),
                    )],
                    theme,
                ),
                theme,
                width,
            ),
        ];
    };
    let traffic = &profile.traffic;
    let mut quota = Vec::new();
    if traffic.total > 0 {
        let percent = traffic.used() as f64 / traffic.total as f64 * 100.0;
        let percent_label = format!("{percent:.1}%");
        let emphasis = if percent >= 90.0 {
            theme.warn()
        } else {
            theme.ok()
        };
        quota.push(text_row(
            crate::i18n::t("home.row.quota"),
            format!(
                "{} / {}",
                compact_bytes(traffic.used()),
                compact_bytes(traffic.total)
            ),
            theme,
            width,
        ));
        let indent = LABEL + 1;
        let cells = width
            .saturating_sub(indent + text::width(&percent_label) + 1)
            .min(48);
        quota.push(row(
            "",
            vec![
                Span::raw(" ".repeat(indent)),
                Span::styled(bar(percent, cells, theme), emphasis),
                Span::styled(format!(" {percent_label}"), emphasis),
            ],
            theme,
            width,
        ));
    } else {
        quota.push(text_row(
            crate::i18n::t("home.row.quota"),
            format!("{} used", humanize_bytes(traffic.used())),
            theme,
            width,
        ));
    }
    let expires = if traffic.expire == 0 {
        crate::i18n::t("home.unlimited").to_string()
    } else if traffic.expired() {
        "expired".to_string()
    } else {
        format!(
            "{} · {} days",
            format_date(traffic.expire as i64),
            ((traffic.expire as i64 - unix_now()) / 86_400).max(0)
        )
    };
    let mut lines = vec![text_row(
        crate::i18n::t("home.row.profile"),
        format!("{} · updated {}", profile.name, profile.updated_age()),
        theme,
        width,
    )];
    lines.extend(quota);
    lines.push(text_row(
        crate::i18n::t("home.row.expires"),
        expires,
        theme,
        width,
    ));
    lines.push(row(
        crate::i18n::t("home.row.action"),
        action_spans(
            &[
                ("u", crate::i18n::t("home.action.update")),
                ("U", crate::i18n::t("home.action.update_all")),
            ],
            theme,
        ),
        theme,
        width,
    ));
    lines
}

fn network_info_lines(app: &App, theme: &Theme, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    if !app.settings.ip_lookup {
        lines.push(text_row(
            crate::i18n::t("home.row.lookup"),
            crate::i18n::t("home.disabled_in_settings").to_string(),
            theme,
            width,
        ));
    } else if app.ip.pending {
        lines.push(text_row(
            crate::i18n::t("home.row.lookup"),
            crate::i18n::t_args(
                "home.through_node",
                &[("state", theme.spinner(app.spinner))],
            ),
            theme,
            width,
        ));
    } else if let Some(error) = &app.ip.error {
        lines.push(row(
            crate::i18n::t("home.row.lookup"),
            vec![Span::styled(ellipsize(error, width), theme.error())],
            theme,
            width,
        ));
    } else if let Some(info) = &app.ip.info {
        lines.push(text_row(
            crate::i18n::t("home.row.egress"),
            info.ip.clone(),
            theme,
            width,
        ));
        lines.push(text_row(
            crate::i18n::t("home.row.place"),
            format!("{} · {}", info.country_label(), info.location()),
            theme,
            width,
        ));
        lines.push(text_row(
            crate::i18n::t("home.row.network"),
            info.network_label(),
            theme,
            width,
        ));
        lines.push(text_row(
            crate::i18n::t("home.row.zone"),
            if info.timezone.is_empty() {
                "-".to_string()
            } else {
                info.timezone.clone()
            },
            theme,
            width,
        ));
    } else {
        lines.push(text_row(
            crate::i18n::t("home.row.lookup"),
            crate::i18n::t("home.press_i").to_string(),
            theme,
            width,
        ));
    }
    // Say which path the traffic actually takes: a local egress IP is the
    // normal result of `global` while the GLOBAL selector sits on DIRECT, and
    // that is not obvious from the address alone.
    if let Some((route, unproxied)) = route_line(app) {
        let style = if unproxied {
            theme.warn()
        } else {
            theme.text()
        };
        lines.push(row(
            crate::i18n::t("home.row.route"),
            vec![Span::styled(route, style)],
            theme,
            width,
        ));
    }
    lines.push(row(
        crate::i18n::t("home.row.action"),
        action_spans(&[("i", crate::i18n::t("home.action.refresh"))], theme),
        theme,
        width,
    ));
    lines
}

/// The path traffic takes for the current mode, and whether it is bypassing the
/// proxy. `None` for rule mode, where the answer depends on the matched rule.
fn route_line(app: &App) -> Option<(String, bool)> {
    match app.mode {
        Mode::Direct => Some((crate::i18n::t("home.direct").to_string(), true)),
        Mode::Global => {
            let now = app
                .proxies
                .catalog
                .as_ref()
                .and_then(|catalog| catalog.groups.iter().find(|group| group.name == "GLOBAL"))
                .and_then(|group| group.now.clone());
            match now {
                Some(now) => {
                    let bypass = matches!(now.as_str(), "DIRECT" | "REJECT");
                    let text = crate::i18n::t_args(
                        "home.global",
                        &[
                            ("now", &now),
                            (
                                "suffix",
                                if bypass {
                                    crate::i18n::t("home.not_proxied")
                                } else {
                                    ""
                                },
                            ),
                        ],
                    );
                    Some((text, bypass))
                }
                None => Some((
                    format!("{} GLOBAL", crate::i18n::t("home.row.route")),
                    false,
                )),
            }
        }
        Mode::Rule => None,
    }
}

/// The traffic panel: current rates, session totals and two dot-matrix charts.
fn traffic_lines(app: &App, theme: &Theme, width: usize, height: usize) -> Vec<Line<'static>> {
    let mut lines = vec![
        row(
            crate::i18n::t("home.row.now"),
            vec![
                Span::styled(format!("↓ {}", humanize_rate(app.traffic.down)), theme.ok()),
                Span::styled("   ", theme.dim()),
                Span::styled(
                    format!("↑ {}", humanize_rate(app.traffic.up)),
                    theme.accent(),
                ),
            ],
            theme,
            width,
        ),
        text_row(
            crate::i18n::t("home.row.session"),
            format!(
                "↓ {} · ↑ {}{}",
                humanize_bytes(app.traffic.total_down),
                humanize_bytes(app.traffic.total_up),
                if app.traffic.memory > 0 {
                    crate::i18n::t_args(
                        "home.conns_mem",
                        &[
                            ("conns", &app.traffic.connections.to_string()),
                            ("mem", &humanize_bytes(app.traffic.memory)),
                        ],
                    )
                } else {
                    crate::i18n::t_args(
                        "home.conns",
                        &[("n", &app.traffic.connections.to_string())],
                    )
                }
            ),
            theme,
            width,
        ),
    ];
    let graph = height.saturating_sub(4).max(2);
    let down_rows = graph / 2;
    let up_rows = graph - down_rows;
    let down: Vec<u64> = app.rates.iter().map(|(down, _)| *down).collect();
    let up: Vec<u64> = app.rates.iter().map(|(_, up)| *up).collect();
    let peak_down = down.iter().copied().max().unwrap_or(0);
    let peak_up = up.iter().copied().max().unwrap_or(0);

    let chart_width = width.saturating_sub(LABEL + 1);
    let idle = if app.rates.is_empty() {
        crate::i18n::t("home.waiting_sample").to_string()
    } else if peak_down == 0 && peak_up == 0 {
        crate::i18n::t_args("home.idle", &[("n", &app.rates.len().to_string())])
    } else {
        String::new()
    };

    lines.push(text_row(
        crate::i18n::t("home.row.down"),
        format!(
            "{}{idle}",
            crate::i18n::t_args("home.peak", &[("value", &humanize_rate(peak_down))])
        ),
        theme,
        width,
    ));
    for line in graph_rows(&down, chart_width, down_rows, theme) {
        lines.push(row("", vec![Span::styled(line, theme.ok())], theme, width));
    }
    lines.push(text_row(
        crate::i18n::t("home.row.up"),
        crate::i18n::t_args("home.peak", &[("value", &humanize_rate(peak_up))]),
        theme,
        width,
    ));
    for line in graph_rows(&up, chart_width, up_rows, theme) {
        lines.push(row(
            "",
            vec![Span::styled(line, theme.accent())],
            theme,
            width,
        ));
    }
    lines
}

/// Dot-matrix rows: braille sub-cells give 2 samples and 4 levels per row.
fn graph_rows(series: &[u64], width: usize, height: usize, theme: &Theme) -> Vec<String> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    if !theme.unicode {
        return ascii_rows(series, width, height);
    }
    // Braille dot bits, indexed by `dot_row * 2 + dot_column`.
    const BITS: [u8; 8] = [0x01, 0x08, 0x02, 0x10, 0x04, 0x20, 0x40, 0x80];
    let columns = width * 2;
    let levels = height * 4;
    let mut values = vec![0u64; columns];
    let taken = series.len().min(columns);
    let offset = columns - taken;
    values[offset..].copy_from_slice(&series[series.len() - taken..]);
    let peak = values.iter().copied().max().unwrap_or(0);
    let filled: Vec<usize> = values
        .iter()
        .map(|value| {
            if *value == 0 || peak == 0 {
                0
            } else {
                (((*value as f64 / peak as f64) * (levels as f64 - 1.0)).round() as usize + 1)
                    .min(levels)
            }
        })
        .collect();
    let mut rows = vec![String::with_capacity(width); height];
    for (row, line) in rows.iter_mut().enumerate() {
        for col in 0..width {
            let mut bits = 0u8;
            for dx in 0..2 {
                let sample = col * 2 + dx;
                for dy in 0..4 {
                    let from_bottom = (height - row - 1) * 4 + (3 - dy);
                    if from_bottom < filled[sample] {
                        bits |= BITS[dy * 2 + dx];
                    }
                }
            }
            // Ground the chart: an axis of dots even where the series is zero.
            if bits == 0 && row + 1 == height {
                bits = 0xc0;
            }
            line.push(char::from_u32(0x2800 + u32::from(bits)).unwrap_or(' '));
        }
    }
    rows
}

fn ascii_rows(series: &[u64], width: usize, height: usize) -> Vec<String> {
    let mut values = vec![0u64; width];
    let taken = series.len().min(width);
    let offset = width - taken;
    values[offset..].copy_from_slice(&series[series.len() - taken..]);
    let peak = values.iter().copied().max().unwrap_or(0).max(1);
    let mut rows = vec![String::with_capacity(width); height];
    for (row, line) in rows.iter_mut().enumerate() {
        for value in &values {
            let filled = if *value == 0 {
                0
            } else {
                (((*value as f64 / peak as f64) * (height as f64 - 1.0)).round() as usize + 1)
                    .min(height)
            };
            let level = height - row;
            line.push(if level <= filled { '#' } else { ' ' });
        }
    }
    rows
}

// ----- spare rows ----------------------------------------------------------

/// Lines that can fill the panels when the terminal is taller than the natural
/// layout: all of them are real information, none are padding.
fn extras(app: &App, theme: &Theme, width: usize) -> Vec<(usize, Line<'static>)> {
    let host = app
        .profiles
        .selected
        .as_ref()
        .and_then(|uid| {
            app.profiles
                .items
                .iter()
                .find(|profile| &profile.uid == uid)
        })
        .and_then(|profile| profile.url.clone())
        .map(|url| {
            url.trim_start_matches("https://")
                .trim_start_matches("http://")
                .split('/')
                .next()
                .unwrap_or("-")
                .to_string()
        })
        .unwrap_or_else(|| "-".to_string());
    vec![
        (
            2,
            text_row(
                crate::i18n::t("home.row.test"),
                app.settings.test_url.clone(),
                theme,
                width,
            ),
        ),
        (
            3,
            text_row(
                crate::i18n::t("home.row.source"),
                app.settings.ip_lookup_url.clone(),
                theme,
                width,
            ),
        ),
        (
            2,
            text_row(
                crate::i18n::t("home.row.root"),
                app.data_root.clone(),
                theme,
                width,
            ),
        ),
        (
            1,
            text_row(crate::i18n::t("home.row.host"), host, theme, width),
        ),
        (
            3,
            text_row(
                crate::i18n::t("home.row.allow_lan"),
                if app.settings.allow_lan {
                    crate::i18n::t("home.on").to_string()
                } else {
                    crate::i18n::t("home.off").to_string()
                },
                theme,
                width,
            ),
        ),
        (
            1,
            text_row(
                crate::i18n::t("home.row.expires_in"),
                app.profiles
                    .selected
                    .as_ref()
                    .and_then(|uid| {
                        app.profiles
                            .items
                            .iter()
                            .find(|profile| &profile.uid == uid)
                    })
                    .map(|profile| {
                        if profile.traffic.expire == 0 {
                            crate::i18n::t("home.unlimited").to_string()
                        } else {
                            format!(
                                "{} h",
                                profile.traffic.expire.saturating_sub(unix_now() as u64) / 3_600
                            )
                        }
                    })
                    .unwrap_or_else(|| "-".to_string()),
                theme,
                width,
            ),
        ),
        (
            2,
            text_row(
                crate::i18n::t("home.row.log"),
                app.app_log.clone(),
                theme,
                width,
            ),
        ),
    ]
}

fn grow(app: &App, theme: &Theme, mut left: Vec<Panel>, width: usize, spare: u16) -> Vec<Panel> {
    if spare == 0 {
        return left;
    }
    for (index, line) in extras(app, theme, width)
        .into_iter()
        .take(usize::from(spare))
    {
        if let Some(panel) = left.get_mut(index) {
            panel.height += 1;
            panel.lines.push(line);
        }
    }
    left
}

// ----- small builders ------------------------------------------------------

fn mode_spans(app: &App, theme: &Theme) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    for (index, mode) in Mode::ALL.iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled("  ", theme.dim()));
        }
        if *mode == app.mode {
            spans.push(Span::styled(
                format!("[{}]", mode.label()),
                theme.accent_bold(),
            ));
        } else {
            spans.push(Span::styled(mode.label().to_string(), theme.dim()));
        }
    }
    spans.push(Span::styled("  ", theme.dim()));
    spans.push(key(theme, "m"));
    spans
}

fn key(theme: &Theme, letter: &str) -> Span<'static> {
    Span::styled(format!("({letter})"), theme.hint_key())
}

fn action_spans(keys: &[(&str, &str)], theme: &Theme) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    for (index, (letter, label)) in keys.iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled(" · ", theme.dim()));
        }
        spans.push(key(theme, letter));
        spans.push(Span::styled(format!(" {label}"), theme.text()));
    }
    spans
}

fn text_row(label: &str, value: String, theme: &Theme, width: usize) -> Line<'static> {
    row(label, vec![Span::styled(value, theme.text())], theme, width)
}

fn row(label: &str, value: Vec<Span<'static>>, theme: &Theme, width: usize) -> Line<'static> {
    let mut spans = Vec::new();
    let budget = if label.is_empty() {
        width
    } else {
        let label_width = LABEL.min(width.saturating_sub(2));
        spans.push(Span::styled(pad(label, label_width), theme.dim()));
        spans.push(Span::raw(" "));
        width.saturating_sub(label_width + 1)
    };
    spans.extend(clip_spans(value, budget));
    Line::from(spans)
}

/// Cut styled spans to `width` cells without splitting a wide character.
fn clip_spans(spans: Vec<Span<'static>>, width: usize) -> Vec<Span<'static>> {
    let mut out = Vec::new();
    let mut remaining = width;
    for span in spans {
        if remaining == 0 {
            break;
        }
        let content = ellipsize(&span.content, remaining);
        if content.is_empty() && !span.content.is_empty() {
            break;
        }
        remaining = remaining.saturating_sub(text::width(&content));
        out.push(Span::styled(content, span.style));
    }
    out
}

fn bar(percent: f64, cells: usize, theme: &Theme) -> String {
    // The visual track is capped at 100%; the numeric percentage remains
    // truthful when the subscription has exceeded its nominal quota.
    let (full, empty) = if theme.unicode {
        ("━", "─")
    } else {
        ("=", "-")
    };
    let filled = ((percent.clamp(0.0, 100.0) * cells as f64 / 100.0).round() as usize).min(cells);
    format!("{}{}", full.repeat(filled), empty.repeat(cells - filled))
}

fn duration(seconds: u64) -> String {
    match seconds {
        0..=59 => format!("{seconds}s"),
        60..=3599 => format!("{}m {}s", seconds / 60, seconds % 60),
        3600..=86_399 => format!("{}h {}m", seconds / 3600, (seconds % 3600) / 60),
        _ => format!("{}d {}h", seconds / 86_400, (seconds % 86_400) / 3600),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::new(
            crate::settings::Settings::default(),
            Vec::new(),
            None,
            true,
            false,
        )
    }

    fn theme() -> Theme {
        Theme::new(false, true)
    }

    fn line_text(line: &Line<'_>) -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<Vec<_>>()
            .concat()
    }

    #[test]
    fn durations_are_compact() {
        assert_eq!(duration(0), "0s");
        assert_eq!(duration(60), "1m 0s");
        assert_eq!(duration(3661), "1h 1m");
        assert_eq!(duration(90_000), "1d 1h");
    }

    #[test]
    fn bars_scale_with_the_unicode_flag() {
        let mut theme = Theme::new(false, true);
        assert_eq!(bar(0.0, 4, &theme), "────");
        assert_eq!(bar(50.0, 4, &theme), "━━──");
        assert_eq!(bar(100.0, 4, &theme), "━━━━");
        assert_eq!(bar(105.0, 4, &theme), "━━━━");
        theme.unicode = false;
        assert_eq!(bar(25.0, 4, &theme), "=---");
    }

    #[test]
    fn graph_rows_are_dot_matrix() {
        let series: Vec<u64> = (0..40).map(|index| index * 100).collect();
        let rows = graph_rows(&series, 20, 3, &theme());
        assert_eq!(rows.len(), 3);
        for row in &rows {
            assert_eq!(row.chars().count(), 20);
            assert!(
                row.chars()
                    .all(|ch| ('\u{2800}'..='\u{28ff}').contains(&ch)),
                "not braille: {row}"
            );
        }
        assert!(
            rows[2].chars().any(|ch| ch != '\u{2800}'),
            "the graph should have ink: {rows:?}"
        );
    }

    #[test]
    fn ascii_fallback_uses_hashes() {
        let series: Vec<u64> = (0..10).map(|index| index * 10).collect();
        let rows = ascii_rows(&series, 10, 2);
        assert_eq!(rows.len(), 2);
        assert!(rows[1].contains('#'), "{rows:?}");
        assert!(rows[0].chars().all(|ch| ch == ' ' || ch == '#'));
    }

    #[test]
    fn short_history_is_left_padded() {
        let rows = graph_rows(&[1000], 10, 2, &theme());
        // 20 dot columns, only the last one carries a sample; the bottom row
        // keeps its axis dots.
        assert!(
            rows[0].chars().take(9).all(|ch| ch == '\u{2800}'),
            "{rows:?}"
        );
    }

    #[test]
    fn idle_graph_keeps_the_axis() {
        let rows = graph_rows(&[0, 0, 0], 5, 2, &theme());
        assert!(
            rows[0].chars().all(|ch| ch == '\u{2800}'),
            "the top row of an idle graph is empty"
        );
        assert!(
            rows[1].chars().all(|ch| ch == '\u{28c0}'),
            "the bottom row is the zero axis: {rows:?}"
        );
    }

    #[test]
    fn rows_never_exceed_the_panel_width() {
        let theme = Theme::new(false, true);
        assert!(
            text_row(
                crate::i18n::t("home.row.status"),
                "x".repeat(400),
                &theme,
                30
            )
            .width()
                <= 30
        );
        assert!(row("", vec![Span::raw("y".repeat(400))], &theme, 20).width() <= 20);
        assert!(
            row(
                crate::i18n::t("home.row.action"),
                action_spans(
                    &[
                        ("s", crate::i18n::t("home.action.stop")),
                        ("S", crate::i18n::t("home.action.restart"))
                    ],
                    &theme
                ),
                &theme,
                12
            )
            .width()
                <= 12,
            "action hints must be clipped"
        );
        assert!(
            text_row(
                crate::i18n::t("home.row.profile"),
                "香港节点".repeat(20),
                &theme,
                20
            )
            .width()
                <= 20
        );
    }

    #[test]
    fn run_card_keeps_all_core_controls_ahead_of_diagnostics() {
        let mut app = app();
        let theme = theme();
        let stopped = run_lines(&app, &theme, 46);
        assert!(line_text(&stopped[0]).contains("stopped"));
        assert!(line_text(&stopped[1]).contains("(m)"));
        assert!(line_text(&stopped[2]).starts_with("system    (p) proxy off"));
        assert!(line_text(&stopped[3]).starts_with("tun       (t) off"));
        assert_eq!(line_text(&stopped[4]), "action    (s) start");

        app.core.state = CoreState::Running;
        app.runtime_stale = true;
        app.core.error = Some("a very long diagnostic\nsecond line".to_string());
        let running = run_lines(&app, &theme, 46);
        assert_eq!(line_text(&running[4]), "action    (s) stop · (S) restart");
        assert!(line_text(&running[5]).contains("press S to restart"));
        assert!(line_text(&running[6]).contains("a very long diagnostic"));
        assert!(line_text(&core_info_lines(&app, &theme, 46)[2]).contains("mixed"));
    }

    #[test]
    fn external_core_does_not_advertise_disabled_stop_or_restart() {
        let mut app = app();
        app.core.state = CoreState::External;
        app.core.pid = Some(123);
        app.runtime_stale = true;
        let content = run_lines(&app, &theme(), 90)
            .iter()
            .map(line_text)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(content.contains("manage it outside the app"), "{content}");
        assert!(content.contains("restart it outside app"), "{content}");
        assert!(!content.contains("(s) stop") && !content.contains("(S) restart"));
    }

    #[test]
    fn subscription_hints_distinguish_add_current_and_all() {
        let mut app = app();
        let theme = theme();
        assert_eq!(
            line_text(&subscription_lines(&app, &theme, 46)[1]),
            "action    (3→a) add"
        );

        let ascii = Theme::new(false, false);
        assert_eq!(
            line_text(&subscription_lines(&app, &ascii, 46)[1]),
            "action    (3>a) add"
        );

        app.profiles.selected = Some("example".to_string());
        app.profiles.items.push(crate::profile::Profile {
            uid: "example".to_string(),
            name: "example".to_string(),
            ..Default::default()
        });
        let selected = subscription_lines(&app, &theme, 46);
        assert_eq!(
            line_text(&selected[3]),
            "action    (u) update · (U) update all"
        );
    }

    #[test]
    fn quota_has_a_long_adaptive_track_and_precise_numerical_fallback() {
        let mut app = app();
        app.profiles.selected = Some("香港".to_string());
        app.profiles.items.push(crate::profile::Profile {
            uid: "香港".to_string(),
            name: "香港订阅".to_string(),
            ..Default::default()
        });
        app.profiles.items[0].traffic.total = 100 * 1024 * 1024;
        for (used, expected) in [(0, "0.0%"), (14, "14.0%"), (50, "50.0%"), (105, "105.0%")] {
            app.profiles.items[0].traffic.download = used * 1024 * 1024;
            let lines = subscription_lines(&app, &theme(), 46);
            assert!(line_text(&lines[0]).contains("香港订阅"));
            assert!(line_text(&lines[1]).contains("/ 100M"));
            let track = line_text(&lines[2]);
            assert!(track.starts_with("          "), "{track}");
            assert!(track.contains(expected), "{track}");
            assert!(
                track.chars().filter(|ch| *ch == '━' || *ch == '─').count() >= 28,
                "{track}"
            );
            assert!(lines.iter().all(|line| line.width() <= 46));
        }
        app.profiles.items[0].traffic.download = 14 * 1024 * 1024 + 512 * 1024;
        assert!(line_text(&subscription_lines(&app, &theme(), 46)[2]).contains("14.5%"));
        let ascii = Theme::new(false, false);
        let track = line_text(&subscription_lines(&app, &ascii, 46)[2]);
        assert!(track.contains("====") && track.contains("14.5%"), "{track}");
        app.profiles.items[0].traffic.total = 0;
        let unknown = subscription_lines(&app, &theme(), 46);
        assert!(line_text(&unknown[1]).contains("used"));
        assert!(!unknown.iter().any(|line| line_text(line).contains('━')));
    }

    #[test]
    fn starting_and_error_states_keep_run_card_honest() {
        let mut app = app();
        app.core.state = CoreState::Starting;
        let starting = run_lines(&app, &theme(), 46);
        assert!(line_text(&starting[4]).contains("please wait"));
        assert!(!starting.iter().any(|line| line_text(line).contains("(s)")));

        app.core.state = CoreState::Error("failure".into());
        app.core.error = Some("could not start".into());
        let error = run_lines(&app, &theme(), 46);
        assert_eq!(line_text(&error[4]), "action    (s) start");
        assert!(line_text(&error[5]).contains("could not start"));
    }

    #[test]
    fn ip_refresh_hint_is_lowercase() {
        let app = app();
        let lines = network_info_lines(&app, &theme(), 46);
        assert_eq!(line_text(lines.last().unwrap()), "action    (i) refresh");
    }

    #[test]
    fn extra_rows_are_real_information() {
        let app = app();
        let left = vec![
            Panel {
                title: "Run",
                height: 6,
                lines: Vec::new(),
            },
            Panel {
                title: "Subscription",
                height: 3,
                lines: Vec::new(),
            },
            Panel {
                title: "Core Info",
                height: 3,
                lines: Vec::new(),
            },
            Panel {
                title: "Network Info",
                height: 5,
                lines: Vec::new(),
            },
        ];
        let mut left = left;
        for panel in &mut left {
            panel.lines = vec![Line::from("x"); usize::from(panel.height)];
        }
        let grown = grow(&app, &theme(), left, 50, 3);
        let total: u16 = grown.iter().map(|panel| panel.height).sum();
        assert_eq!(total, 17 + 3);
        assert_eq!(
            grown.iter().map(|p| p.height).collect::<Vec<_>>(),
            [6, 3, 5, 6]
        );
        for panel in &grown {
            assert_eq!(panel.lines.len(), usize::from(panel.height));
        }
    }

    #[test]
    fn stack_height_counts_independent_borders_without_blank_rows() {
        let panels = vec![
            Panel {
                title: "a",
                height: 3,
                lines: Vec::new(),
            },
            Panel {
                title: "b",
                height: 2,
                lines: Vec::new(),
            },
        ];
        // Five content rows, two borders per card, with no empty row.
        assert_eq!(stack_height(&panels), 3 + 2 + 4);
    }
}

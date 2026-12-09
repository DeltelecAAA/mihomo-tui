//! Key hints and the help screen.
//!
//! Both are written from the same tables so the footer and `?` can never
//! disagree about which key does what.

use crate::app::App;
use crate::protocol::Tab;

pub struct Hint {
    pub keys: &'static str,
    pub label: &'static str,
}

pub struct Section {
    pub title: &'static str,
    pub rows: &'static [(&'static str, &'static str)],
}

pub const HELP: &[Section] = &[
    Section {
        title: "help.home.title",
        rows: &[
            ("j k", "help.home.r1"),
            ("g G", "help.home.r2"),
            ("t", "help.home.r3"),
            ("i", "help.home.r4"),
            ("u U", "help.home.r5"),
        ],
    },
    Section {
        title: "help.global.title",
        rows: &[
            ("1..6", "help.global.r1"),
            ("[ ]", "help.global.r2"),
            ("h l", "help.global.r3"),
            ("Tab", "help.global.r4"),
            ("m", "help.global.r5"),
            ("M", "help.global.r6"),
            ("p", "help.global.r7"),
            ("s", "help.global.r8"),
            ("S", "help.global.r9"),
            ("r", "help.global.r10"),
            ("j k", "help.global.r11"),
            ("paste", "help.global.r12"),
            ("y", "help.global.r15"),
            ("Ctrl+P :", "help.global.r16"),
            ("?", "help.global.r13"),
            ("q", "help.global.r14"),
        ],
    },
    Section {
        title: "help.proxies.title",
        rows: &[
            ("j k ↑ ↓", "help.proxies.r1"),
            ("g G", "help.proxies.r2"),
            ("Ctrl+d Ctrl+u", "help.proxies.r3"),
            ("Enter", "help.proxies.r4"),
            ("t", "help.proxies.r5"),
            ("T", "help.proxies.r6"),
            ("o", "help.proxies.r7"),
            (". Space", "help.proxies.r8"),
            ("/", "help.proxies.r9"),
            ("Esc", "help.proxies.r10"),
        ],
    },
    Section {
        title: "help.profiles.title",
        rows: &[
            ("Enter", "help.profiles.r1"),
            ("a", "help.profiles.r2"),
            ("u", "help.profiles.r3"),
            ("U", "help.profiles.r4"),
            ("d", "help.profiles.r5"),
            ("R", "help.profiles.r6"),
        ],
    },
    Section {
        title: "help.connections.title",
        rows: &[
            ("j k g G", "help.connections.r1"),
            ("/", "help.connections.r2"),
            ("x", "help.connections.r3"),
            ("X", "help.connections.r4"),
            ("o", "help.connections.r5"),
            ("Enter", "help.connections.r6"),
        ],
    },
    Section {
        title: "help.rules.title",
        rows: &[
            ("j k g G", "help.rules.r1"),
            ("/", "help.rules.r2"),
            ("t", "help.rules.r3"),
            ("r", "help.rules.r4"),
        ],
    },
    Section {
        title: "help.logs.title",
        rows: &[
            ("j k ↑ ↓", "help.logs.r1"),
            ("PgUp PgDn", "help.logs.r2"),
            ("g G", "help.logs.r3"),
            ("f", "help.logs.r4"),
            ("Enter", "help.logs.r5"),
            ("/", "help.logs.r6"),
            ("c", "help.logs.r7"),
        ],
    },
    Section {
        title: "help.settings.title",
        rows: &[
            ("h l", "help.settings.r1"),
            ("j k", "help.settings.r2"),
            ("Enter", "help.settings.r3"),
            ("i", "help.settings.r4"),
            ("Esc", "help.settings.r5"),
        ],
    },
];

/// Hints for the footer, already ordered by usefulness.
pub fn footer_hints(app: &App) -> Vec<Hint> {
    if app.overlay.is_some() {
        return match app.overlay {
            Some(crate::app::Overlay::Input(_)) => vec![
                Hint {
                    keys: "Enter",
                    label: "hint.confirm",
                },
                Hint {
                    keys: "Esc",
                    label: "hint.cancel",
                },
            ],
            Some(crate::app::Overlay::Confirm(_)) => vec![
                Hint {
                    keys: "Enter",
                    label: "hint.confirm",
                },
                Hint {
                    keys: "Esc",
                    label: "hint.cancel",
                },
            ],
            Some(crate::app::Overlay::Info { .. }) => vec![
                Hint {
                    keys: "j/k PgUp/Dn",
                    label: "hint.scroll",
                },
                Hint {
                    keys: "Esc",
                    label: "hint.back",
                },
            ],
            _ => vec![Hint {
                keys: "Esc",
                label: "hint.close",
            }],
        };
    }
    if app.searching() {
        return vec![
            Hint {
                keys: "Enter",
                label: "hint.done",
            },
            Hint {
                keys: "Esc",
                label: "hint.clear",
            },
            Hint {
                keys: "Ctrl+U",
                label: "hint.erase",
            },
        ];
    }
    let mut hints = match app.tab {
        // The cards carry their own key hints, so the footer only explains how
        // to move around.
        Tab::Home => vec![
            Hint {
                keys: "j/k",
                label: "hint.scroll",
            },
            Hint {
                keys: "1-6",
                label: "hint.tabs",
            },
        ],
        // The search row hides itself while idle, so `/` leads the hints: at 60
        // columns the footer drops everything after the first few entries.
        Tab::Proxies => vec![
            Hint {
                keys: "/",
                label: "hint.filter",
            },
            Hint {
                keys: "Enter",
                label: "hint.select",
            },
            Hint {
                keys: "t",
                label: "hint.test",
            },
            Hint {
                keys: "T",
                label: "hint.test_group",
            },
            Hint {
                keys: "m",
                label: "hint.mode",
            },
            Hint {
                keys: "o",
                label: "hint.sort",
            },
            Hint {
                keys: ".",
                label: "hint.current_node",
            },
        ],
        Tab::Profiles => vec![
            Hint {
                keys: "Enter",
                label: "hint.apply",
            },
            Hint {
                keys: "a",
                label: "hint.add",
            },
            Hint {
                keys: "u",
                label: "hint.update",
            },
            Hint {
                keys: "U",
                label: "hint.update_all",
            },
            Hint {
                keys: "d",
                label: "hint.delete",
            },
        ],
        Tab::Connections => vec![
            Hint {
                keys: "/",
                label: "hint.filter",
            },
            Hint {
                keys: "x",
                label: "hint.close",
            },
            Hint {
                keys: "X",
                label: "hint.close_all",
            },
            Hint {
                keys: "o",
                label: "hint.sort",
            },
            Hint {
                keys: "v",
                label: "hint.group_by",
            },
            Hint {
                keys: "Enter",
                label: "hint.details",
            },
        ],
        Tab::Rules => vec![
            Hint {
                keys: "/",
                label: "hint.filter",
            },
            Hint {
                keys: "t",
                label: "hint.test_rule",
            },
            Hint {
                keys: "r",
                label: "hint.refresh",
            },
        ],
        Tab::Logs => vec![
            Hint {
                keys: "/",
                label: "hint.filter",
            },
            Hint {
                keys: "j/k PgUp/Dn",
                label: "hint.move",
            },
            Hint {
                keys: "Enter",
                label: "hint.details",
            },
            Hint {
                keys: "g/G",
                label: "hint.first_tail",
            },
            Hint {
                keys: "f",
                label: "hint.pause_follow",
            },
            Hint {
                keys: "c",
                label: "hint.clear",
            },
        ],
        Tab::Settings => {
            // Enter and `i` are the two keys that do something a newcomer cannot
            // guess; `h/l` and `j/k` are navigation the help screen covers, so
            // they are the ones dropped when the line is short.
            let mut hints = vec![Hint {
                keys: "Enter",
                label: "hint.open",
            }];
            // Only advertise `i` while the cursor is on a row that has something
            // to say: a hint for a key that does nothing is worse than none.
            if app
                .settings_tab
                .field()
                .is_some_and(|field| field.explain().is_some())
            {
                hints.push(Hint {
                    keys: "i",
                    label: "hint.explain",
                });
            }
            hints.push(Hint {
                keys: "h/l",
                label: "hint.card",
            });
            hints.push(Hint {
                keys: "j/k",
                label: "hint.row",
            });
            hints
        }
    };
    // A saved core setting only takes effect after a restart; say so in the
    // footer instead of spending a body row on it.
    if app.tab == Tab::Settings && app.core_active() {
        hints.insert(
            0,
            Hint {
                keys: "S",
                label: "hint.restart_core",
            },
        );
    }
    // Lifecycle, TUN and the IP lookup are advertised by the home cards, so the
    // footer stays about the tab you are on.
    hints.push(Hint {
        keys: "?",
        label: "hint.help",
    });
    hints.push(Hint {
        keys: "q",
        label: "hint.quit",
    });
    hints
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::settings::Settings;

    fn app() -> App {
        let mut app = App::new(Settings::default(), Vec::new(), None, true, true);
        app.tab = Tab::Proxies;
        app
    }

    #[test]
    fn help_covers_every_tab() {
        // One section per tab, keyed as `help.<tab id>.title`.
        let keys: Vec<&str> = HELP.iter().map(|section| section.title).collect();
        for tab in Tab::ALL {
            let wanted = format!("help.{}.title", tab.id());
            assert!(keys.contains(&wanted.as_str()), "missing {wanted}");
        }
    }

    #[test]
    fn every_help_text_exists_in_the_catalog() {
        // A typo in a key would render as the key itself, which the screenshots
        // would show but the compiler cannot.
        for section in HELP {
            assert_ne!(
                crate::i18n::t(section.title),
                section.title,
                "{}",
                section.title
            );
            for (_, label) in section.rows {
                assert_ne!(crate::i18n::t(label), *label, "{}", label);
            }
        }
        for tab in Tab::ALL {
            assert_ne!(
                crate::i18n::t(tab.title_key()),
                tab.title_key(),
                "{}",
                tab.title_key()
            );
        }
    }

    #[test]
    fn every_hint_label_exists_in_the_catalog() {
        for tab in Tab::ALL {
            let mut app = app();
            app.tab = tab;
            for hint in footer_hints(&app) {
                assert_ne!(
                    crate::i18n::t(hint.label),
                    hint.label,
                    "{}: {}",
                    tab.id(),
                    hint.label
                );
            }
        }
    }

    #[test]
    fn footer_always_offers_help_and_quit() {
        let app = app();
        let hints = footer_hints(&app);
        assert!(hints.iter().any(|hint| hint.keys == "?"));
        assert!(hints.iter().any(|hint| hint.keys == "q"));
        // Lifecycle keys live on the home cards, not in every footer.
        assert!(!hints.iter().any(|hint| hint.keys == "s"));
    }

    #[test]
    fn footer_switches_with_the_tab() {
        let mut app = app();
        app.tab = Tab::Profiles;
        let hints = footer_hints(&app);
        assert!(hints.iter().any(|hint| hint.label == "hint.add"));
        assert!(!hints.iter().any(|hint| hint.label == "hint.test_group"));
    }

    #[test]
    fn footer_shrinks_in_filter_mode() {
        let mut app = app();
        app.tab = Tab::Proxies;
        app.proxies.filter_editing = true;
        let hints = footer_hints(&app);
        assert_eq!(hints.len(), 3);
        assert_eq!(hints[0].keys, "Enter");
    }

    #[test]
    fn footer_shows_dialog_keys() {
        let mut app = app();
        app.overlay = Some(crate::app::Overlay::ModePicker { cursor: 0 });
        assert_eq!(footer_hints(&app).len(), 1);
    }
}

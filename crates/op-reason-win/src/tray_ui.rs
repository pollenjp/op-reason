//! The portable part of the relay's icon in the notification area (design `2026-11-23-settings-design.md` §12): its
//! tooltip and menu in English and Japanese, and what each item runs. The icon image itself is loaded from the
//! executable's embedded application icon resource (`assets/icon.ico`).

use op_reason_core::lang::Lang;

/// An item of the icon's menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// Open op-reason settings (also a click on the icon).
    Open,
    /// Open the records folder.
    Records,
    /// Restart the relay.
    Restart,
    /// Stop the relay (until it is started again).
    Stop,
    /// Hide this icon (`relay.tray-icon off`).
    Hide,
}

impl Item {
    /// Every item, in the menu's order.
    pub const ALL: [Item; 5] = [
        Item::Open,
        Item::Records,
        Item::Restart,
        Item::Stop,
        Item::Hide,
    ];

    /// The menu command's ID (also what a `WM_COMMAND` to the icon's window runs).
    pub fn id(self) -> u16 {
        match self {
            Item::Open => 11,
            Item::Records => 12,
            Item::Restart => 13,
            Item::Stop => 14,
            Item::Hide => 15,
        }
    }

    pub fn from_id(id: u16) -> Option<Item> {
        Item::ALL.into_iter().find(|i| i.id() == id)
    }

    /// The arguments of `op-reason.exe` that the item runs, in a process of its own.
    pub fn args(self) -> &'static [&'static str] {
        match self {
            Item::Open => &["--settings"],
            Item::Records => &["--settings", "open-records"],
            Item::Restart => &["--settings", "relay", "restart"],
            Item::Stop => &["--settings", "relay", "stop"],
            Item::Hide => &["--settings", "set", "relay.tray-icon", "off"],
        }
    }

    /// Stop and Restart act only on the relay of op-reason's task.
    pub fn needs_ours(self) -> bool {
        matches!(self, Item::Restart | Item::Stop)
    }

    /// The item's text.
    pub fn text(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Item::Open, Lang::En) => "Open op-reason settings",
            (Item::Open, Lang::Ja) => "op-reason の設定を開く",
            (Item::Records, Lang::En) => "Open the records folder",
            (Item::Records, Lang::Ja) => "記録のフォルダを開く",
            (Item::Restart, Lang::En) => "Restart the relay",
            (Item::Restart, Lang::Ja) => "中継を起こし直す",
            (Item::Stop, Lang::En) => "Stop the relay (until it is started again)",
            (Item::Stop, Lang::Ja) => "中継を止める (起こすまで)",
            (Item::Hide, Lang::En) => "Hide this icon",
            (Item::Hide, Lang::Ja) => "このアイコンを隠す",
        }
    }
}

/// The icon's tooltip.
pub fn tip(lang: Lang, mode: &str) -> String {
    match lang {
        Lang::En => format!("op-reason SSH relay · {mode}"),
        Lang::Ja => format!("op-reason の SSH の中継 · {mode}"),
    }
}

/// The menu's first line (greyed): the relay, its mode, and who started it.
pub fn line(lang: Lang, mode: &str, pid: u32, ours: bool) -> String {
    match (lang, ours) {
        (Lang::En, true) => format!("SSH relay · {mode} · pid {pid} · started by op-reason's task"),
        (Lang::En, false) => {
            format!("SSH relay · {mode} · pid {pid} · started outside op-reason's task")
        }
        (Lang::Ja, true) => {
            format!("SSH の中継 · {mode} · pid {pid} · op-reason のタスクが起こしたもの")
        }
        (Lang::Ja, false) => {
            format!("SSH の中継 · {mode} · pid {pid} · op-reason のタスクの外で起こしたもの")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tip_and_the_menu_in_both_languages() {
        assert_eq!(tip(Lang::En, "per-call"), "op-reason SSH relay · per-call");
        assert!(tip(Lang::Ja, "show-only").ends_with("show-only"));
        assert_eq!(
            line(Lang::En, "per-call", 42, true),
            "SSH relay · per-call · pid 42 · started by op-reason's task"
        );
        assert!(line(Lang::Ja, "per-call", 42, false).contains("外"));
        for item in Item::ALL {
            assert!(!item.text(Lang::En).is_empty());
            assert!(!item.text(Lang::Ja).is_empty());
            assert_eq!(Item::from_id(item.id()), Some(item));
            assert_eq!(item.args()[0], "--settings");
        }
        assert_eq!(Item::from_id(1), None);
        assert!(Item::Stop.needs_ours() && Item::Restart.needs_ours());
        assert!(!Item::Open.needs_ours() && !Item::Hide.needs_ours());
        assert_eq!(
            Item::Hide.args(),
            ["--settings", "set", "relay.tray-icon", "off"]
        );
    }
}

//! The settings window's texts and lines (design `2026-11-23-settings-design.md` §11): portable, so that Linux tests
//! cover them. The window itself is `win::settings::window`.

use op_reason_core::colors::{
    Appearance, ColorMode, ColorPreset, ColorRole, ColorsConfig, HexColor,
};
use op_reason_core::lang::Lang;
use op_reason_core::settings::answers;
use op_reason_core::settings::catalog::{self, Name, Want};
use op_reason_core::settings::engine::{Change, Item, State};
use op_reason_core::settings::extension::CloudExtState;
use op_reason_core::settings::skill::SkillState;
use op_reason_core::settings::text;
use op_reason_core::settings::values::{self, RelayMode};
use op_reason_core::sound::{self, Preset, Sound, WavFileState};
use op_reason_core::ssh::ctl::{CtlError, Entry};

use crate::theme::{self, Rgb};

/// The IDs of the window's controls (the Windows tests find them by these).
pub mod ids {
    /// The language combo box.
    pub const LANG: u16 = 101;
    /// The notification sound combo box.
    pub const SOUND: u16 = 102;
    /// Play the currently selected notification sound.
    pub const SOUND_TEST: u16 = 103;
    /// Browse for a custom `.wav` file.
    pub const SOUND_BROWSE: u16 = 104;
    /// The current custom `.wav` path (or active `OPREASON_SOUND` note).
    pub const SOUND_PATH: u16 = 105;
    /// The relay's line.
    pub const RELAY_LINE: u16 = 110;
    /// Start.
    pub const START: u16 = 111;
    /// Stop.
    pub const STOP: u16 = 112;
    /// Restart.
    pub const RESTART: u16 = 113;
    /// `relay.autostart`.
    pub const AUTOSTART: u16 = 114;
    /// `relay.tray-icon`.
    pub const TRAY_ICON: u16 = 115;
    /// `relay.mode`.
    pub const MODE: u16 = 116;
    /// `relay.time-limit` (minutes).
    pub const TIME_LIMIT: u16 = 117;
    /// Its up-down.
    pub const TIME_LIMIT_SPIN: u16 = 118;
    /// `relay.answer-wait` (seconds).
    pub const ANSWER_WAIT: u16 = 119;
    /// Its up-down.
    pub const ANSWER_WAIT_SPIN: u16 = 120;
    /// The note by Apply.
    pub const APPLY_NOTE: u16 = 121;
    /// Apply.
    pub const APPLY: u16 = 122;
    /// The answers the relay remembers.
    pub const ANSWERS: u16 = 125;
    /// The line under them.
    pub const ANSWERS_NOTE: u16 = 126;
    /// Forget the chosen answer.
    pub const FORGET_ANSWER: u16 = 127;
    /// Forget every answer.
    pub const FORGET_ALL: u16 = 128;
    /// The skill places.
    pub const SKILLS: u16 = 131;
    /// Place or update.
    pub const PLACE: u16 = 132;
    /// Remove.
    pub const REMOVE: u16 = 133;
    /// Check.
    pub const CHECK: u16 = 134;
    /// Add a folder.
    pub const ADD_FOLDER: u16 = 135;
    /// `start-menu`.
    pub const START_MENU: u16 = 141;
    /// The records folder.
    pub const RECORDS: u16 = 142;
    /// Open the records folder.
    pub const OPEN_RECORDS: u16 = 143;
    /// The accounts remembered for links.
    pub const ACCOUNTS: u16 = 144;
    /// Forget them.
    pub const FORGET: u16 = 145;
    /// What the last action did.
    pub const STATUS: u16 = 151;
    /// Refresh.
    pub const REFRESH: u16 = 152;
    /// Window colors: mode (`normal` / `test`).
    pub const COLOR_MODE: u16 = 160;
    /// Window colors: appearance (`dark` / `light`).
    pub const COLOR_APPEARANCE: u16 = 161;
    /// Window colors: preset combo box.
    pub const COLOR_PRESET: u16 = 162;
    /// Window colors: reset the selected mode's preset and overrides.
    pub const COLOR_RESET_MODE: u16 = 163;
    /// Window colors: role combo box.
    pub const COLOR_ROLE: u16 = 164;
    /// Window colors: owner-drawn swatch preview for the selected role.
    pub const COLOR_SWATCH: u16 = 165;
    /// Window colors: `#RRGGBB` input box for the selected role.
    pub const COLOR_HEX: u16 = 166;
    /// Window colors: open Win32 color picker for the selected role.
    pub const COLOR_PICK: u16 = 167;
    /// Window colors: reset the selected role override.
    pub const COLOR_RESET_ROLE: u16 = 168;
    /// Extensions: `op-reason-cloud` status text.
    pub const CLOUD_EXT_STATUS: u16 = 170;
    /// Extensions: open `op-reason-cloud` install guide in default browser.
    pub const CLOUD_EXT_OPEN: u16 = 171;
    /// Close: `IDCANCEL`, so that Esc closes the window too.
    pub const CLOSE: u16 = 2;
}

/// The window's fixed texts in one language.
pub struct Texts {
    pub title: &'static str,
    pub general_group: &'static str,
    pub language: &'static str,
    /// English, Japanese, and "from OPREASON_LANG" (in this order: the language combo box's items).
    pub lang_choices: [&'static str; 3],
    pub sound_label: &'static str,
    /// Default, the 8 built-in presets, Custom WAV file…, and Off (in this order: the sound combo box's items).
    pub sound_choices: [&'static str; 11],
    pub sound_test: &'static str,
    pub sound_browse: &'static str,
    pub sound_path_label: &'static str,
    pub sound_wav_filter: &'static str,
    pub sound_test_failed: &'static str,
    pub colors_group: &'static str,
    pub color_mode_choices: [&'static str; 2],
    pub color_appearance_choices: [&'static str; 2],
    pub color_preset_label: &'static str,
    pub color_reset_mode: &'static str,
    pub color_role_label: &'static str,
    pub color_role_choices: [&'static str; 11],
    pub color_pick: &'static str,
    pub color_reset_role: &'static str,
    pub color_invalid_hex: &'static str,
    pub relay: &'static str,
    pub start: &'static str,
    pub stop: &'static str,
    pub restart: &'static str,
    pub autostart: &'static str,
    pub tray_icon: &'static str,
    pub mode: &'static str,
    pub time_limit: &'static str,
    pub answer_wait: &'static str,
    pub apply: &'static str,
    pub apply_note: &'static str,
    /// The buttons of the answers the relay remembers (design `2026-12-10-forget-answers-design.md` §7).
    pub forget_answer: &'static str,
    pub forget_all: &'static str,
    pub skill: &'static str,
    /// The skill list's columns: place, state, where.
    pub columns: [&'static str; 3],
    pub place_or_update: &'static str,
    pub remove: &'static str,
    pub check: &'static str,
    pub add_folder: &'static str,
    pub extensions_group: &'static str,
    pub cloud_ext_open: &'static str,
    pub start_menu_group: &'static str,
    pub start_menu: &'static str,
    pub records: &'static str,
    pub open: &'static str,
    pub forget: &'static str,
    pub refresh: &'static str,
    pub close: &'static str,
    pub working: &'static str,
    pub confirm_apply: &'static str,
    pub confirm_forget: &'static str,
    pub confirm_forget_answers: &'static str,
}

/// The texts of `lang`.
pub fn texts(lang: Lang) -> Texts {
    match lang {
        Lang::En => Texts {
            title: "op-reason settings",
            general_group: "Language and notification sound",
            language: "Language",
            lang_choices: ["English", "日本語", "From OPREASON_LANG (else English)"],
            sound_label: "Notification sound",
            sound_choices: [
                "Default (crystal-op)",
                "Crystal Chime — op (crystal-op)",
                "Crystal Chime — ask (crystal-ask)",
                "Soft Marimba — op (marimba-op)",
                "Soft Marimba — ask (marimba-ask)",
                "Crisp Synth — op (synth-op)",
                "Crisp Synth — ask (synth-ask)",
                "Minimal Pip — op (minimal-op)",
                "Minimal Pip — ask (minimal-ask)",
                "Custom WAV file…",
                "Off (silent)",
            ],
            sound_test: "Test",
            sound_browse: "Browse…",
            sound_path_label: "Custom WAV",
            sound_wav_filter: "WAV audio files (*.wav)",
            sound_test_failed: "Could not play the selected WAV file.",
            colors_group: "Window colors",
            color_mode_choices: ["Normal", "Test"],
            color_appearance_choices: ["Dark", "Light"],
            color_preset_label: "Preset",
            color_reset_mode: "Reset all",
            color_role_label: "Role",
            color_role_choices: [
                "Background (background)",
                "Header bar (header_bg)",
                "Card surface (surface)",
                "Border (border)",
                "Accent (accent)",
                "Primary text (text)",
                "Secondary text (secondary)",
                "Command box (code_bg)",
                "Reason band (band_bg)",
                "Caution (caution)",
                "Critical (critical)",
            ],
            color_pick: "Pick…",
            color_reset_role: "Reset",
            color_invalid_hex: "Color must be #RRGGBB (6 hex digits).",
            relay: "SSH relay",
            start: "Start",
            stop: "Stop",
            restart: "Restart",
            autostart: "Start at logon, and again within a minute when it stops (op-reason's task)",
            tray_icon: "Show its icon in the notification area",
            mode: "Mode",
            time_limit: "Time limit (min)",
            answer_wait: "Answer wait (s)",
            apply: "Apply",
            apply_note: "The mode and the times apply when the relay starts again.",
            forget_answer: "Forget",
            forget_all: "Forget all",
            skill: "Skill for AI agents (SKILL.md)",
            columns: ["Place", "State", "Where"],
            place_or_update: "Place or update",
            remove: "Remove",
            check: "Check",
            add_folder: "Add a folder…",
            extensions_group: "Extensions",
            cloud_ext_open: "Install guide…",
            start_menu_group: "Start menu and records",
            start_menu: "op-reason settings in the Start menu",
            records: "Records",
            open: "Open",
            forget: "Forget",
            refresh: "Refresh",
            close: "Close",
            working: "Working…",
            confirm_apply: "The relay starts again with these values: 1Password asks once more at the next signature, and the answers it remembered are forgotten. Apply?",
            confirm_forget: "Forget the accounts remembered for the links of references? The next call remembers its account again.",
            confirm_forget_answers: "Forget every answer the SSH relay remembers? The next request of each call opens op-reason's window again.",
        },
        Lang::Ja => Texts {
            title: "op-reason の設定",
            general_group: "言語と通知音",
            language: "言語",
            lang_choices: ["English", "日本語", "OPREASON_LANG に従う (無ければ英語)"],
            sound_label: "通知音",
            sound_choices: [
                "既定 (crystal-op)",
                "クリスタル・チャイム — op (crystal-op)",
                "クリスタル・チャイム — ask (crystal-ask)",
                "ソフト・マリンバ — op (marimba-op)",
                "ソフト・マリンバ — ask (marimba-ask)",
                "クリスプ・シンセ — op (synth-op)",
                "クリスプ・シンセ — ask (synth-ask)",
                "ミニマル・ピップ — op (minimal-op)",
                "ミニマル・ピップ — ask (minimal-ask)",
                "カスタム WAV ファイル…",
                "オフ (無音)",
            ],
            sound_test: "試聴",
            sound_browse: "参照…",
            sound_path_label: "カスタム WAV",
            sound_wav_filter: "WAV 音声ファイル (*.wav)",
            sound_test_failed: "選択中の WAV ファイルを再生できませんでした。",
            colors_group: "ウィンドウの色",
            color_mode_choices: ["通常", "テスト"],
            color_appearance_choices: ["ダーク", "ライト"],
            color_preset_label: "プリセット",
            color_reset_mode: "すべて戻す",
            color_role_label: "ロール",
            color_role_choices: [
                "背景 (background)",
                "ヘッダー帯 (header_bg)",
                "カード面 (surface)",
                "枠線 (border)",
                "アクセント (accent)",
                "本文 (text)",
                "補助文字 (secondary)",
                "コマンド枠 (code_bg)",
                "理由帯 (band_bg)",
                "注意色 (caution)",
                "警告色 (critical)",
            ],
            color_pick: "色を選択…",
            color_reset_role: "戻す",
            color_invalid_hex: "色は #RRGGBB (16進6桁) で入力してください。",
            relay: "SSH の中継",
            start: "起こす",
            stop: "止める",
            restart: "起こし直す",
            autostart: "ログオンで起こし、止まれば 1 分以内に起こし直す (op-reason のタスク)",
            tray_icon: "通知領域にアイコンを出す",
            mode: "モード",
            time_limit: "答えの有効な時間 (分)",
            answer_wait: "ウィンドウが待つ時間 (秒)",
            apply: "適用",
            apply_note: "モードと時間は、中継を起こし直したときに効きます。",
            forget_answer: "忘れる",
            forget_all: "すべて忘れる",
            skill: "AI エージェント向けの skill (SKILL.md)",
            columns: ["置き場", "状態", "場所"],
            place_or_update: "置く・更新する",
            remove: "消す",
            check: "確かめる",
            add_folder: "フォルダを足す…",
            extensions_group: "拡張機能",
            cloud_ext_open: "導入ガイド…",
            start_menu_group: "スタートメニューと記録",
            start_menu: "スタートメニューに op-reason の設定を出す",
            records: "記録",
            open: "開く",
            forget: "忘れる",
            refresh: "読み直す",
            close: "閉じる",
            working: "処理しています…",
            confirm_apply: "この値で中継を起こし直します。次の署名で 1Password がもう一度尋ね、覚えていた答えは忘れます。適用しますか?",
            confirm_forget: "参照のリンクのために覚えたアカウントを忘れますか? 次の呼び出しがまたアカウントを覚えます。",
            confirm_forget_answers: "SSH の中継が覚えている答えをすべて忘れますか? どの呼び出しも、次の求めでもう一度 op-reason のウィンドウが出ます。",
        },
    }
}

/// One answer in the drop-down list: answer, caller, key, answered (with the minutes left), record.
pub fn answer_line(lang: Lang, e: &Entry) -> String {
    [
        answers::answer_label(lang, &e.answer),
        answers::caller(lang, e),
        answers::key(e),
        answers::when(lang, e),
        e.id.clone(),
    ]
    .join(" · ")
}

/// The one line of the drop-down list when it has no answer: why, or that none is remembered.
pub fn answers_note(lang: Lang, read: &Result<Vec<Entry>, CtlError>) -> String {
    match read {
        Err(e) => answers::error_line(lang, e),
        Ok(_) => answers::none(lang).to_owned(),
    }
}

/// The label before the drop-down list: how many answers, and how many denials.
pub fn answers_label(lang: Lang, read: &Result<Vec<Entry>, CtlError>) -> String {
    let (n, denied) = match read {
        Ok(list) => (
            Some(list.len()),
            list.iter().filter(|e| e.is_deny()).count(),
        ),
        Err(_) => (None, 0),
    };
    match (lang, n) {
        (Lang::En, None) => "Remembered answers: -".into(),
        (Lang::En, Some(0)) => "Remembered answers: none".into(),
        (Lang::En, Some(n)) if denied > 0 => format!("Remembered answers: {n} ({denied} denied)"),
        (Lang::En, Some(n)) => format!("Remembered answers: {n}"),
        (Lang::Ja, None) => "覚えている答え: -".into(),
        (Lang::Ja, Some(0)) => "覚えている答え: なし".into(),
        (Lang::Ja, Some(n)) if denied > 0 => format!("覚えている答え: {n} 件 (拒否 {denied})"),
        (Lang::Ja, Some(n)) => format!("覚えている答え: {n} 件"),
    }
}

/// `op-reason --settings` could not start the window's process.
pub fn not_started(lang: Lang, why: &str) -> String {
    match lang {
        Lang::En => format!("the settings window could not be started: {why}"),
        Lang::Ja => format!("設定ウィンドウを起こせませんでした: {why}"),
    }
}

/// The line of the accounts remembered for links.
pub fn accounts(lang: Lang, n: usize) -> String {
    match lang {
        Lang::En => format!("Accounts remembered for links: {n}"),
        Lang::Ja => format!("リンクのために覚えたアカウント: {n} 件"),
    }
}

/// The status line of the companion `op-reason-cloud` extension in the Extensions section.
pub fn cloud_extension_line(lang: Lang, items: &[Item]) -> String {
    match (find(items, &Name::ExtensionCloud).map(|i| &i.state), lang) {
        (Some(State::CloudExt(CloudExtState::Installed { version: Some(v) })), Lang::En) => {
            format!("op-reason-cloud: installed ({v})")
        }
        (Some(State::CloudExt(CloudExtState::Installed { version: Some(v) })), Lang::Ja) => {
            format!("op-reason-cloud: 導入済み ({v})")
        }
        (Some(State::CloudExt(CloudExtState::Installed { version: None })), Lang::En) => {
            "op-reason-cloud: installed".into()
        }
        (Some(State::CloudExt(CloudExtState::Installed { version: None })), Lang::Ja) => {
            "op-reason-cloud: 導入済み".into()
        }
        (_, Lang::En) => "op-reason-cloud: not installed (AWS / GCP credential broker)".into(),
        (_, Lang::Ja) => "op-reason-cloud: 未導入 (AWS・GCP 短命トークンブローカー)".into(),
    }
}

fn find<'a>(items: &'a [Item], name: &Name) -> Option<&'a Item> {
    items.iter().find(|i| i.name == *name)
}

fn started_by(lang: Lang, ours: bool, by: Option<&str>) -> String {
    match (lang, ours, by) {
        (Lang::En, true, _) => "started by op-reason's task".into(),
        (Lang::Ja, true, _) => "op-reason のタスクが起こしたもの".into(),
        (Lang::En, false, Some(t)) => format!("started by another task, {t}"),
        (Lang::Ja, false, Some(t)) => format!("別の task {t} が起こしたもの"),
        (Lang::En, false, None) => "started outside op-reason's task".into(),
        (Lang::Ja, false, None) => "op-reason のタスクの外で起こしたもの".into(),
    }
}

/// The relay's line: whether it runs, its process, its mode and who started it.
pub fn relay_line(lang: Lang, items: &[Item]) -> String {
    let ja = lang == Lang::Ja;
    let mode = find(items, &Name::RelayMode).map_or_else(String::new, |i| match &i.state {
        State::RelayDiffers { relay, .. } => relay.clone(),
        _ => i.value.clone().unwrap_or_default(),
    });
    let autostart =
        find(items, &Name::RelayAutostart).and_then(|i| i.value.as_deref()) == Some("on");
    let Some(running) = find(items, &Name::RelayRunning) else {
        return String::new();
    };
    match &running.state {
        State::Running { pid, ours, by } => {
            let who = started_by(lang, *ours, by.as_deref());
            if ja {
                format!("動いています · pid {pid} · {mode} · {who}")
            } else {
                format!("Running · pid {pid} · {mode} · {who}")
            }
        }
        State::TaskOff => {
            if ja {
                "止まっています: 起こすまで op-reason のタスクは止めてあります".into()
            } else {
                "Stopped: op-reason's task is turned off until Start".into()
            }
        }
        State::TaskStarting => {
            if ja {
                "まだ答えません: op-reason のタスクが 1 分以内に起こします".into()
            } else {
                "Not answering yet: op-reason's task starts the relay within a minute".into()
            }
        }
        State::Unreadable(e) => {
            if ja {
                format!("分かりません: {e}")
            } else {
                format!("Unknown: {e}")
            }
        }
        _ => match (ja, autostart) {
            (false, false) => {
                "Not running · turn on the line below to start it from op-reason's task".into()
            }
            (true, false) => {
                "動いていません · 下の行を入れると op-reason のタスクから起こします".into()
            }
            (false, true) => "Not running".into(),
            (true, true) => "動いていません".into(),
        },
    }
}

/// Which of Start, Stop and Restart may act now: Start from op-reason's task when no relay answers, Stop and Restart
/// only for the relay of op-reason's task.
pub fn relay_buttons(items: &[Item]) -> (bool, bool, bool) {
    let task = find(items, &Name::RelayAutostart).and_then(|i| i.value.as_deref()) == Some("on");
    match find(items, &Name::RelayRunning).map(|i| &i.state) {
        Some(State::Running { ours: true, .. }) => (false, true, true),
        Some(State::Running { .. }) => (false, false, false),
        Some(_) if task => (true, false, false),
        _ => (false, false, false),
    }
}

/// A skill place as the list names it.
pub fn place_label(lang: Lang, name: &Name) -> String {
    match (name, lang) {
        (Name::SkillWindows, _) => "Windows (Claude Code)".into(),
        (Name::SkillWsl(d), _) => format!("WSL: {d}"),
        (Name::SkillFolder(f), Lang::En) => format!("Folder: {f}"),
        (Name::SkillFolder(f), Lang::Ja) => format!("フォルダ: {f}"),
        (other, _) => other.text(),
    }
}

/// A skill place's state, short, for the list.
pub fn skill_state(lang: Lang, item: &Item, version: &str) -> String {
    let ja = lang == Lang::Ja;
    match &item.state {
        State::Skill { state, link } => {
            let mut s = match (state, ja) {
                (SkillState::Missing, false) => "not placed".to_owned(),
                (SkillState::Missing, true) => "置いていません".to_owned(),
                (SkillState::Ok, false) => format!("placed ({version})"),
                (SkillState::Ok, true) => format!("置いてあります ({version})"),
                (SkillState::Old(v), false) => format!("placed by {v}: update it"),
                (SkillState::Old(v), true) => format!("{v} が置いたもの: 更新できます"),
                (SkillState::Changed, false) => "edited by hand".to_owned(),
                (SkillState::Changed, true) => "手で直してあります".to_owned(),
                (SkillState::Foreign, false) => "not op-reason's: left alone".to_owned(),
                (SkillState::Foreign, true) => "op-reason のものではありません".to_owned(),
            };
            if link.is_some() {
                s.push_str(if ja {
                    " · リンクの先には書きません"
                } else {
                    " · a link: nothing is written there"
                });
            }
            s
        }
        State::NotRunning => {
            if ja {
                "見ていません: distro が止まっています".into()
            } else {
                "not checked: the distribution does not run".into()
            }
        }
        State::Unreadable(e) => {
            if ja {
                format!("読めません: {e}")
            } else {
                format!("could not be read: {e}")
            }
        }
        _ => item.value.clone().unwrap_or_default(),
    }
}

/// The note by Apply: when the relay runs with other values than the file's, it says so.
pub fn apply_note(lang: Lang, items: &[Item]) -> &'static str {
    let differs = items.iter().any(|i| {
        matches!(
            i.name,
            Name::RelayMode | Name::RelayTimeLimit | Name::RelayAnswerWait
        ) && matches!(i.state, State::RelayDiffers { .. })
    });
    match (differs, lang) {
        (false, _) => texts(lang).apply_note,
        (true, Lang::En) => "The relay runs with other values until Apply starts it again.",
        (true, Lang::Ja) => "中継は別の値で動いています。適用で起こし直すと、この値になります。",
    }
}

/// The language combo box's item of the file's `lang` (English, Japanese, from `OPREASON_LANG`).
pub fn lang_index(items: &[Item]) -> usize {
    match find(items, &Name::Lang).and_then(|i| i.value.as_deref()) {
        Some("en") => 0,
        Some("ja") => 1,
        _ => 2,
    }
}

/// What the language combo box's item `index` writes.
pub fn lang_want(index: usize) -> Want {
    match index {
        0 => Want::Lang(Some(Lang::En)),
        1 => Want::Lang(Some(Lang::Ja)),
        _ => Want::Lang(None),
    }
}

/// The sound combo box's index for "Custom WAV file…".
pub const SOUND_CUSTOM_INDEX: usize = 9;
/// The sound combo box's index for "Off (silent)".
pub const SOUND_OFF_INDEX: usize = 10;

/// The sound combo box's item for the file's `sound`.
pub fn sound_index(items: &[Item]) -> usize {
    let raw = find(items, &Name::Sound).and_then(|i| i.value.as_deref());
    match raw.and_then(Sound::parse) {
        None => 0,
        Some(Sound::Preset(p)) => 1 + Preset::ALL.iter().position(|&x| x == p).unwrap_or(0),
        Some(Sound::File(_)) => SOUND_CUSTOM_INDEX,
        Some(Sound::Off) => SOUND_OFF_INDEX,
    }
}

/// What the sound combo box's item `index` writes (`None` for "Custom WAV file…", which opens the file picker).
pub fn sound_choice_want(index: usize) -> Option<Want> {
    match index {
        0 => Some(Want::Sound(None)),
        1..=8 => Some(Want::Sound(Some(Sound::Preset(Preset::ALL[index - 1])))),
        SOUND_CUSTOM_INDEX => None,
        SOUND_OFF_INDEX => Some(Want::Sound(Some(Sound::Off))),
        _ => Some(Want::Sound(None)),
    }
}

/// The effective notification sound for the Test button (`settings.json`, else `OPREASON_SOUND`, else `crystal-op`).
pub fn sound_effective(items: &[Item]) -> Sound {
    let chosen = find(items, &Name::Sound)
        .and_then(|i| i.value.as_deref())
        .and_then(Sound::parse);
    sound::pick(chosen.as_ref())
}

/// Whether the Test button may act (disabled when the effective sound is `off`).
pub fn sound_can_test(items: &[Item]) -> bool {
    sound_effective(items) != Sound::Off
}

/// The line shown next to "Custom WAV": the custom path (with a warning when missing or invalid), or `-`.
pub fn sound_path_text(lang: Lang, items: &[Item]) -> String {
    let Some(item) = find(items, &Name::Sound) else {
        return "-".into();
    };
    let Some(raw) = item.value.as_deref() else {
        return "-".into();
    };
    if let Some(Sound::File(path)) = Sound::parse(raw) {
        return match (&item.state, lang) {
            (State::SoundFile(WavFileState::Missing), Lang::En) => {
                format!("{path} (file not found)")
            }
            (State::SoundFile(WavFileState::Missing), Lang::Ja) => {
                format!("{path} (ファイルが見つかりません)")
            }
            (State::SoundFile(WavFileState::NotWav), Lang::En) => {
                format!("{path} (not a valid WAV file)")
            }
            (State::SoundFile(WavFileState::NotWav), Lang::Ja) => {
                format!("{path} (有効な WAV ではありません)")
            }
            (State::SoundFile(WavFileState::Unreadable(_)), Lang::En) => {
                format!("{path} (unreadable)")
            }
            (State::SoundFile(WavFileState::Unreadable(_)), Lang::Ja) => {
                format!("{path} (読めません)")
            }
            _ => path,
        };
    }
    if raw == "default"
        && let Ok(env_val) = std::env::var(sound::ENV_SOUND)
    {
        let trimmed = env_val.trim();
        if !trimmed.is_empty() {
            return match lang {
                Lang::En => format!("From OPREASON_SOUND: {trimmed}"),
                Lang::Ja => format!("OPREASON_SOUND: {trimmed}"),
            };
        }
    }
    "-".into()
}

/// Preset choices for the color preset combo box in `ColorPreset::ALL` order.
pub fn color_preset_choices(lang: Lang, mode: ColorMode) -> [&'static str; 7] {
    match (lang, mode) {
        (Lang::En, ColorMode::Normal) => [
            "Default (Blue)",
            "Blue (1Password)",
            "Amber",
            "Teal",
            "Purple",
            "Slate (Neutral)",
            "Test (Magenta)",
        ],
        (Lang::En, ColorMode::Test) => [
            "Default (Test)",
            "Blue (1Password)",
            "Amber",
            "Teal",
            "Purple",
            "Slate (Neutral)",
            "Test (Magenta)",
        ],
        (Lang::Ja, ColorMode::Normal) => [
            "既定 (青)",
            "青 (1Password)",
            "アンバー",
            "ティール",
            "パープル",
            "スレート (中立)",
            "テスト (マゼンタ)",
        ],
        (Lang::Ja, ColorMode::Test) => [
            "既定 (テスト)",
            "青 (1Password)",
            "アンバー",
            "ティール",
            "パープル",
            "スレート (中立)",
            "テスト (マゼンタ)",
        ],
    }
}

pub fn color_mode_of(index: usize) -> ColorMode {
    match index {
        1 => ColorMode::Test,
        _ => ColorMode::Normal,
    }
}

pub fn color_appearance_of(index: usize) -> Appearance {
    match index {
        1 => Appearance::Light,
        _ => Appearance::Dark,
    }
}

pub fn color_role_of(index: usize) -> ColorRole {
    ColorRole::ALL
        .get(index)
        .copied()
        .unwrap_or(ColorRole::Background)
}

/// Reconstructs the `ColorsConfig` represented by the engine's `items`.
pub fn colors_config_from_items(items: &[Item]) -> ColorsConfig {
    let mut cfg = ColorsConfig::default();
    for item in items {
        let Some(raw) = item.value.as_deref() else {
            continue;
        };
        match &item.name {
            Name::ColorPreset(mode) => {
                if let Some(p) = ColorPreset::parse(raw) {
                    cfg.mode_mut(*mode).preset = (p != ColorPreset::Default).then_some(p);
                }
            }
            Name::ColorRole(mode, app, role) => {
                if let Some(hex) = HexColor::parse(raw) {
                    cfg.mode_mut(*mode)
                        .overrides_mut(*app)
                        .set(*role, Some(hex));
                }
            }
            _ => {}
        }
    }
    cfg
}

/// The preset combo box index for `mode`.
pub fn color_preset_index(items: &[Item], mode: ColorMode) -> usize {
    let preset = find(items, &Name::ColorPreset(mode))
        .and_then(|i| i.value.as_deref())
        .and_then(ColorPreset::parse)
        .unwrap_or(ColorPreset::Default);
    ColorPreset::ALL
        .iter()
        .position(|&p| p == preset)
        .unwrap_or(0)
}

/// What the color preset combo box item `index` writes.
pub fn color_preset_want(index: usize) -> Want {
    let preset = ColorPreset::ALL
        .get(index)
        .copied()
        .unwrap_or(ColorPreset::Default);
    Want::ColorPreset((preset != ColorPreset::Default).then_some(preset))
}

/// The effective color `(rgb, "#rrggbb", is_overridden)` for the chosen mode, appearance, and role.
pub fn color_effective(
    items: &[Item],
    mode: ColorMode,
    appearance: Appearance,
    role: ColorRole,
) -> (Rgb, String, bool) {
    let cfg = colors_config_from_items(items);
    let mode_cfg = cfg.mode(mode);
    let overridden = mode_cfg.overrides(appearance).get(role).is_some();
    let palette = theme::resolve(
        match appearance {
            Appearance::Dark => theme::Theme::Dark,
            Appearance::Light => theme::Theme::Light,
        },
        mode == ColorMode::Test,
        &cfg,
    );
    let rgb = theme::role_color(&palette, role);
    let hex = HexColor(rgb.0, rgb.1, rgb.2).to_hex();
    (rgb, hex, overridden)
}

/// Whether `mode` has a non-default preset or any role override (enables Reset all).
pub fn color_mode_has_custom(items: &[Item], mode: ColorMode) -> bool {
    !color_reset_mode_wants(items, mode).is_empty()
}

/// The writes needed to reset `mode`'s preset and all of its role overrides back to defaults.
pub fn color_reset_mode_wants(items: &[Item], mode: ColorMode) -> Vec<(Name, Want)> {
    let mut wants = Vec::new();
    let cfg = colors_config_from_items(items);
    let m = cfg.mode(mode);
    if m.preset.is_some() {
        wants.push((Name::ColorPreset(mode), Want::ColorPreset(None)));
    }
    for app in [Appearance::Dark, Appearance::Light] {
        let ov = m.overrides(app);
        for role in ColorRole::ALL {
            if ov.get(role).is_some() {
                wants.push((Name::ColorRole(mode, app, role), Want::ColorHex(None)));
            }
        }
    }
    wants
}

/// The mode combo box's item (`per-call`, `show-only`).
pub fn mode_index(items: &[Item]) -> usize {
    match find(items, &Name::RelayMode).and_then(|i| i.value.as_deref()) {
        Some("show-only") => 1,
        _ => 0,
    }
}

/// What the mode combo box's item `index` writes.
pub fn mode_want(index: usize) -> Want {
    match index {
        1 => Want::Mode(RelayMode::ShowOnly),
        _ => Want::Mode(RelayMode::PerCall),
    }
}

/// An on-or-off setting is on (one that is not in the list is off).
pub fn is_on(items: &[Item], name: &Name) -> bool {
    find(items, name).and_then(|i| i.value.as_deref()) == Some("on")
}

/// The time limit in whole minutes, for its field (seconds round up).
pub fn time_limit_text(items: &[Item]) -> String {
    find(items, &Name::RelayTimeLimit)
        .and_then(|i| i.value.as_deref())
        .and_then(values::time_limit)
        .map_or_else(String::new, |s| s.div_ceil(60).to_string())
}

/// The answer wait in seconds, for its field.
pub fn answer_wait_text(items: &[Item]) -> String {
    find(items, &Name::RelayAnswerWait)
        .and_then(|i| i.value.as_deref())
        .and_then(values::answer_wait)
        .map_or_else(String::new, |s| s.to_string())
}

/// What the time limit's field writes (minutes, 1 to 1440), when it holds such a number.
pub fn time_limit_want(text: &str) -> Option<Want> {
    let n = text.trim();
    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    catalog::want(&Name::RelayTimeLimit, &format!("{n}m")).ok()
}

/// What the answer wait's field writes (seconds, 1 to 3600), when it holds such a number.
pub fn answer_wait_want(text: &str) -> Option<Want> {
    let n = text.trim();
    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    catalog::want(&Name::RelayAnswerWait, &format!("{n}s")).ok()
}

/// A time field that holds no number within its bounds.
pub fn out_of_range(lang: Lang, name: &Name) -> String {
    let max_minutes = values::MAX_TIME_LIMIT / 60;
    let max_seconds = values::MAX_ANSWER_WAIT;
    match (name, lang) {
        (Name::RelayTimeLimit, Lang::En) => {
            format!("Time limit: a whole number of minutes from 1 to {max_minutes}")
        }
        (Name::RelayTimeLimit, Lang::Ja) => {
            format!("答えの有効な時間: 1 から {max_minutes} までの分")
        }
        (_, Lang::En) => format!("Answer wait: a whole number of seconds from 1 to {max_seconds}"),
        (_, Lang::Ja) => format!("ウィンドウが待つ時間: 1 から {max_seconds} までの秒"),
    }
}

/// A row of the skill list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillRow {
    /// The setting it changes.
    pub name: Name,
    /// The place, as the list names it.
    pub place: String,
    /// Its state, short.
    pub state: String,
    /// The folder.
    pub where_: String,
}

/// The skill places of the list, in its order.
pub fn skill_rows(lang: Lang, items: &[Item], version: &str) -> Vec<SkillRow> {
    items
        .iter()
        .filter(|i| {
            matches!(
                i.name,
                Name::SkillWindows | Name::SkillWsl(_) | Name::SkillFolder(_)
            )
        })
        .map(|i| SkillRow {
            name: i.name.clone(),
            place: place_label(lang, &i.name),
            state: skill_state(lang, i, version),
            where_: i.where_.clone(),
        })
        .collect()
}

/// Which of Place or update, Remove and Check may act on the chosen skill place: nothing is done to a `SKILL.md` that
/// op-reason did not place or behind a link; a place not looked at yet is looked at by the action first.
pub fn skill_buttons(item: Option<&Item>) -> (bool, bool, bool) {
    let Some(item) = item else {
        return (false, false, false);
    };
    match &item.state {
        State::Skill { link: Some(_), .. }
        | State::Skill {
            state: SkillState::Foreign,
            ..
        } => (false, false, true),
        State::Skill {
            state: SkillState::Ok,
            ..
        } => (false, true, true),
        State::Skill {
            state: SkillState::Missing,
            ..
        } => (true, false, true),
        _ => (true, true, true),
    }
}

/// What an action did, for the window's last line (empty when it did nothing).
pub fn result_line(lang: Lang, changes: &[Change]) -> String {
    changes
        .iter()
        .map(|c| text::change(lang, c).replace('\n', " "))
        .collect::<Vec<_>>()
        .join(" / ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use op_reason_core::lang::Lang;
    use op_reason_core::settings::catalog::Name;
    use op_reason_core::settings::catalog::Want;
    use op_reason_core::settings::engine::{Change, Done, Item, State, Why};
    use op_reason_core::settings::skill::SkillState;
    use op_reason_core::settings::values::RelayMode;

    fn item(name: Name, value: Option<&str>, state: State) -> Item {
        Item {
            name,
            value: value.map(str::to_owned),
            default: None,
            state,
            where_: String::new(),
        }
    }

    fn relay(running: State, mode: &str) -> Vec<Item> {
        vec![
            item(Name::RelayMode, Some(mode), State::Ok),
            item(Name::RelayAutostart, Some("on"), State::Ok),
            item(
                Name::RelayRunning,
                Some(if matches!(running, State::Running { .. }) {
                    "on"
                } else {
                    "off"
                }),
                running,
            ),
        ]
    }

    #[test]
    fn both_languages_have_every_text() {
        for lang in [Lang::En, Lang::Ja] {
            let t = texts(lang);
            for s in [
                t.title,
                t.general_group,
                t.language,
                t.sound_label,
                t.sound_test,
                t.sound_browse,
                t.sound_path_label,
                t.sound_wav_filter,
                t.sound_test_failed,
                t.colors_group,
                t.color_preset_label,
                t.color_reset_mode,
                t.color_role_label,
                t.color_pick,
                t.color_reset_role,
                t.color_invalid_hex,
                t.relay,
                t.start,
                t.stop,
                t.restart,
                t.autostart,
                t.tray_icon,
                t.mode,
                t.time_limit,
                t.answer_wait,
                t.apply,
                t.apply_note,
                t.skill,
                t.place_or_update,
                t.remove,
                t.check,
                t.add_folder,
                t.extensions_group,
                t.cloud_ext_open,
                t.start_menu_group,
                t.start_menu,
                t.records,
                t.open,
                t.forget,
                t.refresh,
                t.close,
                t.working,
                t.confirm_apply,
                t.confirm_forget,
            ] {
                assert!(!s.is_empty());
            }
            assert_eq!(t.lang_choices.len(), 3);
            assert_eq!(t.sound_choices.len(), 11);
            assert_eq!(t.color_mode_choices.len(), 2);
            assert_eq!(t.color_appearance_choices.len(), 2);
            assert_eq!(t.color_role_choices.len(), 11);
            assert_eq!(color_preset_choices(lang, ColorMode::Normal).len(), 7);
            assert_eq!(color_preset_choices(lang, ColorMode::Test).len(), 7);
            assert_eq!(t.columns.len(), 3);
        }
        assert_ne!(texts(Lang::En).title, texts(Lang::Ja).title);
    }

    fn file_values(lang: &str, mode: &str, limit: &str, wait: &str) -> Vec<Item> {
        vec![
            item(Name::Lang, Some(lang), State::Ok),
            item(Name::RelayMode, Some(mode), State::Ok),
            item(Name::RelayTimeLimit, Some(limit), State::Ok),
            item(Name::RelayAnswerWait, Some(wait), State::Ok),
            item(Name::RelayTrayIcon, Some("off"), State::Ok),
            item(Name::StartMenu, Some("on"), State::Ok),
        ]
    }

    #[test]
    fn the_choices_follow_the_file_and_write_what_they_show() {
        let items = file_values("ja", "show-only", "90m", "45s");
        assert_eq!(lang_index(&items), 1);
        assert_eq!(lang_index(&file_values("en", "per-call", "60m", "60s")), 0);
        assert_eq!(
            lang_index(&file_values("default", "per-call", "60m", "60s")),
            2
        );
        assert_eq!(lang_want(0), Want::Lang(Some(Lang::En)));
        assert_eq!(lang_want(1), Want::Lang(Some(Lang::Ja)));
        assert_eq!(lang_want(2), Want::Lang(None));
        assert_eq!(mode_index(&items), 1);
        assert_eq!(mode_want(0), Want::Mode(RelayMode::PerCall));
        assert_eq!(mode_want(1), Want::Mode(RelayMode::ShowOnly));
        assert!(!is_on(&items, &Name::RelayTrayIcon));
        assert!(is_on(&items, &Name::StartMenu));
        assert!(
            !is_on(&items, &Name::RelayAutostart),
            "not in the list: off"
        );
    }

    #[test]
    fn sound_choices_map_indexes_wants_and_path_lines() {
        let with_sound = |val: &str, state: State| vec![item(Name::Sound, Some(val), state)];
        assert_eq!(sound_index(&with_sound("default", State::Ok)), 0);
        assert_eq!(sound_index(&with_sound("crystal-op", State::Ok)), 1);
        assert_eq!(sound_index(&with_sound("crystal-ask", State::Ok)), 2);
        assert_eq!(sound_index(&with_sound("minimal-ask", State::Ok)), 8);
        assert_eq!(
            sound_index(&with_sound(r"C:\sounds\chime.wav", State::Ok)),
            SOUND_CUSTOM_INDEX
        );
        assert_eq!(sound_index(&with_sound("off", State::Ok)), SOUND_OFF_INDEX);
        assert_eq!(sound_choice_want(0), Some(Want::Sound(None)));
        assert_eq!(
            sound_choice_want(1),
            Some(Want::Sound(Some(Sound::Preset(Preset::CrystalOp))))
        );
        assert_eq!(sound_choice_want(SOUND_CUSTOM_INDEX), None);
        assert_eq!(
            sound_choice_want(SOUND_OFF_INDEX),
            Some(Want::Sound(Some(Sound::Off)))
        );
        assert!(!sound_can_test(&with_sound("off", State::Ok)));
        assert!(sound_can_test(&with_sound("crystal-op", State::Ok)));
        assert_eq!(
            sound_path_text(Lang::En, &with_sound(r"C:\sounds\chime.wav", State::Ok)),
            r"C:\sounds\chime.wav"
        );
        assert!(
            sound_path_text(
                Lang::En,
                &with_sound(
                    r"C:\sounds\missing.wav",
                    State::SoundFile(WavFileState::Missing)
                )
            )
            .contains("file not found")
        );
        assert!(
            sound_path_text(
                Lang::Ja,
                &with_sound(r"C:\sounds\bad.wav", State::SoundFile(WavFileState::NotWav))
            )
            .contains("有効な WAV")
        );
    }

    #[test]
    fn the_times_are_minutes_and_seconds_within_their_bounds() {
        let items = file_values("en", "per-call", "90m", "45s");
        assert_eq!(time_limit_text(&items), "90");
        assert_eq!(answer_wait_text(&items), "45");
        assert_eq!(
            time_limit_text(&file_values("en", "per-call", "90s", "60s")),
            "2",
            "seconds round up to whole minutes"
        );
        assert_eq!(time_limit_want("30"), Some(Want::Secs(1800)));
        assert_eq!(time_limit_want("1440"), Some(Want::Secs(86_400)));
        assert_eq!(time_limit_want("1441"), None, "at most a day");
        assert_eq!(time_limit_want("0"), None);
        assert_eq!(time_limit_want(""), None);
        assert_eq!(answer_wait_want("90"), Some(Want::Secs(90)));
        assert_eq!(answer_wait_want("3601"), None, "at most an hour");
        assert!(out_of_range(Lang::En, &Name::RelayTimeLimit).contains("1440"));
        assert!(out_of_range(Lang::Ja, &Name::RelayAnswerWait).contains("3600"));
    }

    #[test]
    fn the_skill_rows_and_what_their_buttons_may_do() {
        let placed = |state: SkillState, link: Option<&str>| {
            item(
                Name::SkillWindows,
                Some("on"),
                State::Skill {
                    state,
                    link: link.map(str::to_owned),
                },
            )
        };
        let mut items = file_values("en", "per-call", "60m", "60s");
        items.push(Item {
            where_: r"C:\Users\<you>\.claude\skills".into(),
            ..placed(SkillState::Ok, None)
        });
        items.push(item(
            Name::SkillWsl("Debian".into()),
            None,
            State::NotRunning,
        ));
        let rows = skill_rows(Lang::En, &items, "0.7.0");
        assert_eq!(rows.len(), 2, "the skill places only, in the list's order");
        assert_eq!(rows[0].name, Name::SkillWindows);
        assert_eq!(rows[0].place, "Windows (Claude Code)");
        assert_eq!(rows[0].state, "placed (0.7.0)");
        assert_eq!(rows[0].where_, r"C:\Users\<you>\.claude\skills");
        assert_eq!(rows[1].place, "WSL: Debian");

        assert_eq!(skill_buttons(None), (false, false, false), "no row chosen");
        assert_eq!(
            skill_buttons(Some(&placed(SkillState::Ok, None))),
            (false, true, true)
        );
        assert_eq!(
            skill_buttons(Some(&placed(SkillState::Missing, None))),
            (true, false, true)
        );
        assert_eq!(
            skill_buttons(Some(&placed(SkillState::Old("0.6.0".into()), None))),
            (true, true, true)
        );
        assert_eq!(
            skill_buttons(Some(&placed(SkillState::Changed, None))),
            (true, true, true)
        );
        assert_eq!(
            skill_buttons(Some(&placed(SkillState::Foreign, None))),
            (false, false, true),
            "never touched"
        );
        assert_eq!(
            skill_buttons(Some(&placed(SkillState::Ok, Some(r"C:\x")))),
            (false, false, true),
            "a link on the way: refused"
        );
        assert_eq!(
            skill_buttons(Some(&item(
                Name::SkillWsl("Debian".into()),
                None,
                State::NotRunning
            ))),
            (true, true, true),
            "not looked at: the engine looks first"
        );
    }

    #[test]
    fn the_note_by_apply_says_when_the_relay_runs_with_other_values() {
        let items = file_values("en", "show-only", "60m", "60s");
        assert_eq!(apply_note(Lang::En, &items), texts(Lang::En).apply_note);
        let mut differs = items.clone();
        differs[1].state = State::RelayDiffers {
            relay: "per-call".into(),
            pid: 42,
        };
        let note = apply_note(Lang::En, &differs);
        assert_ne!(note, texts(Lang::En).apply_note);
        assert!(note.contains("other values"), "{note}");
        assert!(apply_note(Lang::Ja, &differs).contains("適用"));
    }

    #[test]
    fn a_window_that_could_not_start_is_named_with_the_reason() {
        let en = not_started(Lang::En, "access denied");
        assert!(
            en.contains("settings window") && en.ends_with("access denied"),
            "{en}"
        );
        let ja = not_started(Lang::Ja, "access denied");
        assert!(
            ja.contains("設定ウィンドウ") && ja.ends_with("access denied"),
            "{ja}"
        );
    }

    #[test]
    fn the_relay_line_says_who_runs_it() {
        let ours = relay(
            State::Running {
                pid: 42,
                ours: true,
                by: None,
            },
            "per-call",
        );
        assert_eq!(
            relay_line(Lang::En, &ours),
            "Running · pid 42 · per-call · started by op-reason's task"
        );
        let other = relay(
            State::Running {
                pid: 7,
                ours: false,
                by: Some(r"\pjp\op-reason-ssh-relay".into()),
            },
            "show-only",
        );
        assert!(relay_line(Lang::En, &other).contains(r"another task, \pjp\op-reason-ssh-relay"));
        assert!(relay_line(Lang::Ja, &other).contains("別の task"));
        assert!(relay_line(Lang::En, &relay(State::TaskOff, "per-call")).starts_with("Stopped"));
        assert!(
            relay_line(Lang::En, &relay(State::TaskStarting, "per-call"))
                .contains("within a minute")
        );
        assert!(relay_line(Lang::En, &relay(State::Ok, "per-call")).starts_with("Not running"));
    }

    #[test]
    fn what_the_relay_buttons_may_do() {
        let ours = relay(
            State::Running {
                pid: 42,
                ours: true,
                by: None,
            },
            "per-call",
        );
        assert_eq!(
            relay_buttons(&ours),
            (false, true, true),
            "stop and restart"
        );
        let other = relay(
            State::Running {
                pid: 7,
                ours: false,
                by: None,
            },
            "per-call",
        );
        assert_eq!(
            relay_buttons(&other),
            (false, false, false),
            "not op-reason's: nothing"
        );
        let stopped = relay(State::TaskOff, "per-call");
        assert_eq!(relay_buttons(&stopped), (true, false, false));
        let mut none = relay(State::Ok, "per-call");
        none[1] = item(Name::RelayAutostart, Some("off"), State::Ok);
        assert_eq!(
            relay_buttons(&none),
            (false, false, false),
            "no task: nothing to start from"
        );
    }

    #[test]
    fn places_and_their_states() {
        assert_eq!(
            place_label(Lang::En, &Name::SkillWindows),
            "Windows (Claude Code)"
        );
        assert_eq!(
            place_label(Lang::En, &Name::SkillWsl("Ubuntu".into())),
            "WSL: Ubuntu"
        );
        assert_eq!(
            place_label(Lang::Ja, &Name::SkillFolder(r"D:\a".into())),
            r"フォルダ: D:\a"
        );
        let placed = item(
            Name::SkillWindows,
            Some("on"),
            State::Skill {
                state: SkillState::Ok,
                link: None,
            },
        );
        assert_eq!(skill_state(Lang::En, &placed, "0.7.0"), "placed (0.7.0)");
        let old = item(
            Name::SkillWindows,
            Some("on"),
            State::Skill {
                state: SkillState::Old("0.6.0".into()),
                link: None,
            },
        );
        assert!(skill_state(Lang::En, &old, "0.7.0").contains("update"));
        let stopped = item(Name::SkillWsl("Debian".into()), None, State::NotRunning);
        assert!(skill_state(Lang::Ja, &stopped, "0.7.0").contains("止まって"));
    }

    #[test]
    fn the_result_line_of_an_action() {
        let done = vec![Change {
            name: "relay.mode".into(),
            from: Some("per-call".into()),
            to: "show-only".into(),
            done: Done::Done,
            note: None,
        }];
        assert_eq!(
            result_line(Lang::En, &done),
            "relay.mode: per-call → show-only"
        );
        let failed = vec![Change {
            name: "relay.running".into(),
            from: Some("on".into()),
            to: "off".into(),
            done: Done::Failed(Why::Locked),
            note: None,
        }];
        assert!(result_line(Lang::En, &failed).contains("window open"));
        assert_eq!(result_line(Lang::En, &[]), "");
    }

    #[test]
    fn the_answers_rows_and_their_note() {
        use op_reason_core::ssh::ctl::{CtlError, Entry, KeyJson, ProcJson};
        let e = Entry {
            id: "20261210T072351-25568-7".into(),
            answer: "deny".into(),
            covers: vec!["call".into()],
            at: 0,
            left: 600,
            key: KeyJson {
                fp: "SHA256:k".into(),
                comment: Some("GitHub".into()),
            },
            rule: "parent".into(),
            root: Some(ProcJson {
                pid: 4321,
                name: "explorer.exe".into(),
            }),
            client: Some(ProcJson {
                pid: 25568,
                name: r"C:\Orca\Orca.exe".into(),
            }),
            reason: String::new(),
            distro: None,
        };
        let line = answer_line(Lang::Ja, &e);
        assert!(
            line.starts_with(
                "拒否 · explorer.exe (pid 4321, parent) → Orca.exe (pid 25568) · GitHub · "
            ) && line.contains("残り 10 分 · 20261210T072351-25568-7"),
            "{line}"
        );
        assert_eq!(
            answers_label(Lang::Ja, &Ok(vec![e])),
            "覚えている答え: 1 件 (拒否 1)"
        );
        assert_eq!(
            answers_label(Lang::En, &Ok(vec![])),
            "Remembered answers: none"
        );
        assert_eq!(
            answers_label(Lang::En, &Err(CtlError::NotRunning)),
            "Remembered answers: -"
        );
        assert_eq!(
            answers_note(Lang::En, &Ok(vec![])),
            "no answers are remembered"
        );
        assert!(answers_note(Lang::En, &Err(CtlError::NotRunning)).contains("not running"));
        for lang in [Lang::En, Lang::Ja] {
            assert!(!texts(lang).confirm_forget_answers.is_empty());
        }
    }

    #[test]
    fn color_helpers_resolve_presets_overrides_and_resets() {
        let items = vec![
            item(
                Name::ColorPreset(ColorMode::Normal),
                Some("amber"),
                State::Ok,
            ),
            item(
                Name::ColorPreset(ColorMode::Test),
                Some("default"),
                State::Ok,
            ),
            item(
                Name::ColorRole(ColorMode::Normal, Appearance::Dark, ColorRole::Accent),
                Some("#123456"),
                State::Ok,
            ),
        ];
        assert_eq!(color_preset_index(&items, ColorMode::Normal), 2);
        assert_eq!(color_preset_index(&items, ColorMode::Test), 0);
        assert_eq!(color_preset_want(0), Want::ColorPreset(None));
        assert_eq!(
            color_preset_want(2),
            Want::ColorPreset(Some(ColorPreset::Amber))
        );

        let (rgb, hex, ov) = color_effective(
            &items,
            ColorMode::Normal,
            Appearance::Dark,
            ColorRole::Accent,
        );
        assert_eq!(rgb, Rgb(0x12, 0x34, 0x56));
        assert_eq!(hex, "#123456");
        assert!(ov);

        let (_, bg_hex, bg_ov) = color_effective(
            &items,
            ColorMode::Normal,
            Appearance::Dark,
            ColorRole::Background,
        );
        assert_eq!(bg_hex, "#211a12", "amber dark background");
        assert!(!bg_ov);

        assert!(color_mode_has_custom(&items, ColorMode::Normal));
        assert!(!color_mode_has_custom(&items, ColorMode::Test));
        let reset = color_reset_mode_wants(&items, ColorMode::Normal);
        assert_eq!(reset.len(), 2);
        assert_eq!(
            reset[0],
            (
                Name::ColorPreset(ColorMode::Normal),
                Want::ColorPreset(None)
            )
        );
        assert_eq!(
            reset[1],
            (
                Name::ColorRole(ColorMode::Normal, Appearance::Dark, ColorRole::Accent),
                Want::ColorHex(None)
            )
        );
    }

    #[test]
    fn cloud_extension_line_covers_installed_and_not_installed_states() {
        let installed = vec![item(
            Name::ExtensionCloud,
            Some("installed"),
            State::CloudExt(CloudExtState::Installed {
                version: Some("op-reason-cloud 0.1.0".into()),
            }),
        )];
        assert_eq!(
            cloud_extension_line(Lang::En, &installed),
            "op-reason-cloud: installed (op-reason-cloud 0.1.0)"
        );
        assert_eq!(
            cloud_extension_line(Lang::Ja, &installed),
            "op-reason-cloud: 導入済み (op-reason-cloud 0.1.0)"
        );
        let no_ver = vec![item(
            Name::ExtensionCloud,
            Some("installed"),
            State::CloudExt(CloudExtState::Installed { version: None }),
        )];
        assert_eq!(
            cloud_extension_line(Lang::En, &no_ver),
            "op-reason-cloud: installed"
        );
        assert_eq!(
            cloud_extension_line(Lang::Ja, &no_ver),
            "op-reason-cloud: 導入済み"
        );
        let missing = vec![item(
            Name::ExtensionCloud,
            Some("not-installed"),
            State::CloudExt(CloudExtState::NotInstalled),
        )];
        assert!(cloud_extension_line(Lang::En, &missing).contains("not installed"));
        assert!(cloud_extension_line(Lang::Ja, &missing).contains("未導入"));
    }
}

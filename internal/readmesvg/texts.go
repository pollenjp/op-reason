package readmesvg

type windowLangTexts struct {
	title     string
	subtitle  string
	reason    string
	command   string
	bandTitle string
	bandLine  string
	footer    string
}

func (w windowLangTexts) allValues() []string {
	return []string{
		w.title,
		w.subtitle,
		w.reason,
		w.command,
		w.bandTitle,
		w.bandLine,
		w.footer,
	}
}

var windowTexts = map[string]windowLangTexts{
	"en": {
		title:     "1Password CLI approval request",
		subtitle:  "op-reason · asking 1Password for approval",
		reason:    "Reason",
		command:   "Command",
		bandTitle: "1Password's prompt usually opens in the ⟦middle of the screen⟧",
		bandLine:  "If it does not, open it from 1Password in the ⟪tray at the bottom right⟫ (under ^)",
		footer:    "Deny any 1Password approval prompt that comes without this window",
	},
	"ja": {
		title:     "1Password CLI の承認の依頼",
		subtitle:  "op-reason · 1Password に承認を求めています",
		reason:    "理由",
		command:   "コマンド",
		bandTitle: "1Password の画面は、ふつう⟦画面の中央⟧に出ます",
		bandLine:  "出ないときは⟪右下のトレイ⟫の 1Password (^ の中) から",
		footer:    "このウィンドウが出ていない 1Password の承認は拒否してください",
	},
}

type switchItem struct {
	label string
	code  string
}

var switchItems = []switchItem{
	{label: "English", code: "en"},
	{label: "日本語", code: "ja"},
}

var settingsInfo = [2]string{
	`%LOCALAPPDATA%\op-reason\settings.json`,
	`{"v":1,"lang":"ja"}`,
}

const refusalPrefix = "op-reason: "

var usageShort = map[string][]string{
	"en": {
		`Usage: op --reason "<why you call op>" <op arguments...>`,
		"  op is op-reason, a wrapper for the 1Password CLI: every call needs a reason. The reason appears in the window",
		"  next to the 1Password approval prompt and in the log (op-reason-log). Write what for and what you read or write,",
		"  in one sentence.",
		`  Example: op --reason "read the Proxmox API token to create the staging VM" read "op://Private/proxmox/token"`,
		"  Only --version and help (--help, -h, help) work without a reason. Run op without arguments for the full usage.",
		"  AI agents: run `op-reason --skill` for the full guide.",
	},
	"ja": {
		`使い方: op --reason "<なぜ op を呼ぶか>" <op の引数…>`,
		"  この op は、呼ぶ理由を必須にした wrapper (op-reason) です。理由は 1Password の承認の画面と一緒に出るウィンドウと、",
		"  記録 (op-reason-log) に残ります。何のために何を読む・書くかを 1 文で書いてください。",
		`  例: op --reason "infra の VM を作るのに Proxmox の API の token を読む" read "op://Private/proxmox/token"`,
		"  理由なしで通るのは --version と help (--help・-h・help) だけです。詳しい使い方は引数なしの op で出ます。",
		"  AI エージェントは `op-reason --skill` で手引きを読んでください。",
	},
}

var noReasonTexts = map[string]string{
	"en": "There is no reason (--reason). People need it too.",
	"ja": "理由 (--reason) がありません。人が打つときも要ります。",
}

type logLangTexts struct {
	header   []string
	approved string
	denied   string
	refused  string
	noReason string
	human    string
}

var logTexts = map[string]logLangTexts{
	"en": {
		header:   []string{"Time", "Result", "Secs", "Caller", "Reason", "Command"},
		approved: "approved",
		denied:   "denied",
		refused:  "refused",
		noReason: "no reason",
		human:    "Human",
	},
	"ja": {
		header:   []string{"時刻", "結果", "秒", "呼び手", "理由", "コマンド"},
		approved: "許可",
		denied:   "拒否",
		refused:  "断った",
		noReason: "理由なし",
		human:    "人",
	},
}

const claudeCallerName = "Claude"

type relayLangTexts struct {
	title        string
	subtitle     string
	reason       string
	claudePID    string
	claude       string
	treeLabel    string
	rootMark     string
	frameCall    string
	userauth     string
	destination  string
	hostKey      string
	key          string
	countdown    string
	coversName   string
	bandTitle    string
	bandLine     string
	allow        string
	deny         string
	passWord     string
	passCall     string
	passTerminal string
	noReason     string
}

func (r relayLangTexts) allValues() []string {
	return []string{
		r.title,
		r.subtitle,
		r.reason,
		r.claudePID,
		r.claude,
		r.treeLabel,
		r.rootMark,
		r.frameCall,
		r.userauth,
		r.destination,
		r.hostKey,
		r.key,
		r.countdown,
		r.coversName,
		r.bandTitle,
		r.bandLine,
		r.allow,
		r.deny,
		r.passWord,
		r.passCall,
		r.passTerminal,
		r.noReason,
	}
}

func (r relayLangTexts) byKey(k string) string {
	switch k {
	case "title":
		return r.title
	case "subtitle":
		return r.subtitle
	case "reason":
		return r.reason
	case "tree_label":
		return r.treeLabel
	case "root_mark":
		return r.rootMark
	case "frame_call":
		return r.frameCall
	case "countdown":
		return r.countdown
	case "covers_name":
		return r.coversName
	case "band_title":
		return r.bandTitle
	case "allow":
		return r.allow
	case "deny":
		return r.deny
	case "pass_word":
		return r.passWord
	case "pass_call":
		return r.passCall
	case "pass_terminal":
		return r.passTerminal
	case "no_reason":
		return r.noReason
	default:
		panic("unknown relay text key: " + k)
	}
}

var relayTexts = map[string]relayLangTexts{
	"en": {
		title:        "SSH key: allow this call?",
		subtitle:     "op-reason's relay · per-call mode",
		reason:       "Reason",
		claudePID:    "Claude Code (pid {0})",
		claude:       "Claude Code",
		treeLabel:    "Process tree",
		rootMark:     "Root",
		frameCall:    "this call",
		userauth:     "logging in as {0}",
		destination:  "Destination",
		hostKey:      "host key {0}",
		key:          "Key",
		countdown:    "{0} s left to answer",
		coversName:   "Allowing covers this {0} until it ends (at most {1} minutes)",
		bandTitle:    "Allowing brings up 1Password's prompt",
		bandLine:     "Usually in the ⟦middle of the screen⟧; if not, from the ⟪tray at the bottom right⟫",
		allow:        "Allow this call",
		deny:         "Deny",
		passWord:     "Passed",
		passCall:     "allowed for this call",
		passTerminal: "allowed for this terminal",
		noReason:     "no reason given",
	},
	"ja": {
		title:        "SSH の鍵: この呼び出しを許可しますか",
		subtitle:     "op-reason の中継 · 呼び出しごとに決めるモード",
		reason:       "理由",
		claudePID:    "Claude Code (pid {0})",
		claude:       "Claude Code",
		treeLabel:    "プロセスの木",
		rootMark:     "起点",
		frameCall:    "この呼び出し",
		userauth:     "{0} としてログイン",
		destination:  "接続先",
		hostKey:      "ホストの鍵 {0}",
		key:          "鍵",
		countdown:    "答えを待つ残り {0} 秒",
		coversName:   "許可は、この {0} が終わるまで効きます (長くても {1} 分)",
		bandTitle:    "許可すると 1Password の画面が出ます",
		bandLine:     "ふつうは⟦画面の中央⟧。出ないときは⟪右下のトレイ⟫から",
		allow:        "この呼び出しを許可",
		deny:         "拒否",
		passWord:     "通過",
		passCall:     "この呼び出しの許可",
		passTerminal: "ターミナルの許可",
		noReason:     "理由なし",
	},
}

type notifyLangTexts struct {
	toastReason string
	human       string
}

var notifyTexts = map[string]notifyLangTexts{
	"en": {toastReason: "Reason: {0}", human: "Human"},
	"ja": {toastReason: "理由: {0}", human: "人"},
}

var exampleReasons = map[string]map[string]string{
	"en": {
		"proxmox":   "read the Proxmox API token to create the staging VM",
		"db":        "read the database password to run the migration",
		"staging":   "create the staging VM",
		"migration": "run the database migration",
	},
	"ja": {
		"proxmox":   "staging の VM を作るのに Proxmox の API の token を読む",
		"db":        "migration を流すのに DB の password を読む",
		"staging":   "staging の VM を作る",
		"migration": "DB の migration を流す",
	},
}

const (
	proxmoxRef = "op://Private/proxmox/token"
	dbRef      = "op://Private/db/password"
	promptPath = "~/src/infra"
	repoName   = "example/infra"
	branchName = "main"
	exampleDay = "2026-11-15"
)

type richRun struct {
	text string
	bold bool
}

type promptKindText struct {
	lines  [][]richRun
	cancel string
}

type promptLangText struct {
	title     string
	authorize string
	all       string
	cli       promptKindText
	ssh       promptKindText
}

var promptNames = map[string]string{
	"cli": "Example",
	"ssh": "GitHub",
}

var promptTexts = map[string]promptLangText{
	"en": {
		title:     "1Password Access Requested",
		authorize: "Authorize",
		all:       "Approve for all applications",
		cli: promptKindText{
			lines:  [][]richRun{{{text: "Allow ", bold: false}, {text: promptApp, bold: true}, {text: " to get CLI access", bold: false}}},
			cancel: "Cancel",
		},
		ssh: promptKindText{
			lines:  [][]richRun{{{text: "Allow ", bold: false}, {text: promptApp, bold: true}, {text: " to use ", bold: false}, {text: "SSH key", bold: true}}},
			cancel: "Deny",
		},
	},
	"ja": {
		title:     "1Passwordアクセスリクエスト",
		authorize: "認証",
		all:       "すべてのアプリで承認する",
		cli: promptKindText{
			lines: [][]richRun{
				{{text: "許可 ", bold: false}, {text: promptApp, bold: true}},
				{{text: "CLIにアクセスするには", bold: false}},
			},
			cancel: "キャンセル",
		},
		ssh: promptKindText{
			lines:  [][]richRun{{{text: "許可 ", bold: false}, {text: promptApp, bold: true}, {text: " 使用 ", bold: false}, {text: "SSHキー", bold: true}}},
			cancel: "拒否",
		},
	},
}

type sceneLangTexts struct {
	callTitle     string
	callDesc      string
	callUser      string
	callAssistant string
	callHidden    string
	callSteps     []string

	leakTitle    string
	leakDesc     string
	leakHeads    [2][2]string
	leakTerminal string
	leakLater    string
	leakApproved string
	leakNoPrompt string
	leakSteps    [2][2]string

	refuseTitle string
	refuseDesc  string
	refuseSteps []string

	logTitle string
	logDesc  string
	logSteps []string

	langTitle string
	langDesc  string
	langBadge string
	langSaved string
	langSteps []string

	relayTitle string
	relayDesc  string
	relaySteps []string
	relayApp   string
}

var sceneTexts = map[string]sceneLangTexts{
	"en": {
		callTitle: "op-reason: one call",
		callDesc: `Animation: in a WSL terminal, Claude Code runs op --reason "read the Proxmox API token to create the ` +
			`staging VM" read "op://Private/proxmox/token". op-reason's window opens at the top right of the screen, ` +
			`dark: the reason first, in large letters; the caller (Claude Code and its process id), the repository ` +
			`with its branch and the directory as chips; the command in a monospace box, the program and the reference ` +
			`in color; a band that marks where 1Password's prompt usually opens. The 1Password approval prompt (a ` +
			`reproduction after 1Password's published screenshots, not the real screen) opens in front, left of ` +
			`op-reason's window: 1Password Access Requested, the terminal's icon joined to 1Password's by a check, ` +
			`Allow WindowsTerminal to get CLI access, the account Example, and Cancel and Authorize. After a click on ` +
			`Authorize, op prints the value (hidden here), op-reason signs out and its window closes, and ` +
			`op-reason-log shows the call as one line: approved, by Claude, with the reason and the command.`,
		callUser:      "Create the staging VM on Proxmox.",
		callAssistant: "I need the Proxmox API token first.",
		callHidden:    "(the value, hidden here)",
		callSteps: []string{
			"Claude Code calls op with a reason",
			"op-reason's window shows who calls and why, along with 1Password's approval prompt",
			"You approve, and op prints the value",
			"op-reason signs out, and its window closes",
			"Every call is in the log: op-reason-log",
		},
		leakTitle: "One approval and the next calls: op alone and op-reason",
		leakDesc: "Animation of two screens side by side. Left, op alone in one WSL session: the first op call opens the " +
			"1Password prompt in the middle of the screen and you approve it once; when a later call runs in the same " +
			"WSL session, the value comes out with no prompt at all. Right, op-reason: every call opens op-reason's " +
			"window at the top right with the caller and the reason, along with the prompt, so the next call in the " +
			"same session is asked again and you see who asks and why.",
		leakHeads: [2][2]string{
			{"op alone", "op.exe in one WSL session"},
			{"op-reason", "a fresh op-reason.exe for every call"},
		},
		leakTerminal: "WSL · Claude Code",
		leakLater:    "later in the same WSL session",
		leakApproved: "approved",
		leakNoPrompt: "no prompt",
		leakSteps: [2][2]string{
			{
				"1. First call in WSL: you approve the prompt",
				"2. Next call (same session): no prompt, value comes out",
			},
			{
				"1. First call in WSL: the window and the prompt",
				"2. Next call (same session): asked again, with who and why",
			},
		},
		refuseTitle: "op-reason: a call without a reason",
		refuseDesc: `Animation: op read "op://Private/proxmox/token" without --reason is refused at once, before any window ` +
			`or approval prompt: op-reason prints its short usage and "op-reason: There is no reason (--reason). ` +
			`People need it too.", and echo $? shows the exit code 2.`,
		refuseSteps: []string{
			"op without --reason",
			"Refused at once: no window, no approval prompt",
			"Exit code 2, and the refusal is in the log",
		},
		logTitle: "op-reason-log",
		logDesc: "Animation: op-reason-log prints one line per call: the time, the result (approved, refused (no reason), " +
			"denied), the seconds, the caller (Claude or Human), the reason and the command. The Caller, Reason and " +
			"Result columns light up in turn.",
		logSteps: []string{
			"op-reason-log: the calls of the last hour, one line each",
			"Who: Claude Code or a person (Caller)",
			"Why: the reason given with --reason (Reason)",
			"What happened: approved, refused, denied… (Result)",
			"Who, why and the result of every call",
		},
		langTitle: "op-reason: choosing the language in the window",
		langDesc: "Animation: op-reason's window opens in English, its default, at the top right of the screen, with the " +
			"language switch, a pill of English and 日本語, at the right of its last row, and the 1Password approval " +
			"prompt (a reproduction after 1Password's published screenshots, not the real screen) opens left of the " +
			"window. A click on 日本語 turns the window " +
			"Japanese at once: 日本語 is now bold on the lighter half of the pill, and English is the half to click. " +
			"The prompt keeps the focus, and the choice is kept in " +
			`%LOCALAPPDATA%\op-reason\settings.json. After the approval, the next call opens its window in Japanese.`,
		langBadge: "The prompt keeps the focus",
		langSaved: "Kept for the next calls",
		langSteps: []string{
			"op-reason's window is in English by default",
			"Click 日本語 at the window's bottom right",
			"The window turns Japanese at once, and the 1Password prompt keeps the focus",
			"The next call is in Japanese too: the window, the notification, the messages and op-reason-log",
		},
		relayTitle: "op-reason's SSH relay: the window, the toasts and the notifications",
		relayDesc: "Animation of a Windows desktop. A signature that passes without a window shows a small dark card in the " +
			"colors of op-reason's window, a toast, at the top left, at 90% opacity so that the text behind shows " +
			"through faintly: Passed · " +
			"Human, the ssh command and its destination, allowed for this terminal · no reason given; it fades after " +
			"four seconds. An ansible run signs eight times in one call: one card counts them (×2 … ×8), shows the last " +
			"host and lights up at each. Three other calls each put a card on top and push the others down; a fourth " +
			"and a fifth push the oldest out at once, and +N under the third card counts the cards pushed out (+1, " +
			"+2) until four seconds after their last signature; four seconds after its last signature each card " +
			"fades. Then a new call asks in op-reason's window at the top right. Its process tree goes from Claude Code " +
			"to bash.exe, marked Root, with the command it runs in a box under it, then to ssh.exe with its command " +
			"line; a frame named this call surrounds the root and below: what Allow this call covers. The seconds left " +
			"to answer count down, with the window's Windows notification at the bottom right, while another toast " +
			"comes at the top left; a click on Allow this call closes the " +
			"window and its notification together, and the call's later signatures come as one toast at the top " +
			"left (×3).",
		relaySteps: []string{
			"A signature that passes without a window: a toast at the top left",
			"One card per call: ×N and its last destination, four seconds again",
			"Another call's card goes on top; the others move down",
			"A fourth card pushes the oldest out at once; +N counts the cards pushed out",
			"Four seconds after its last signature, a card fades out",
			"A call that asks: the window at the top right, its notification at the bottom right, gone together",
		},
		relayApp: "Windows PowerShell",
	},
	"ja": {
		callTitle: "op-reason: 1 回の呼び出し",
		callDesc: "アニメーション: WSL の端末で Claude Code が " +
			`op --reason "staging の VM を作るのに Proxmox の API の token を読む" read "op://Private/proxmox/token" ` +
			"を打つ。画面の右上に op-reason のウィンドウが暗い色で開き、一番上に理由を大きな字で、呼び手 (Claude Code と " +
			"process id)・repository と branch・ディレクトリをチップで、コマンドを等幅の枠の中に色分けして出し、" +
			"1Password の画面がふつう出る所を帯で示す。op-reason のウィンドウの左、手前に 1Password の承認の画面 " +
			"(公開されている画像に合わせて描いた再現。実機の画面そのものではない) が出る: 1Passwordアクセスリクエスト" +
			"の見出し、端末のアイコンと 1Password のアイコンをつなぐチェック、許可 WindowsTerminal CLIにアクセスするには、" +
			"アカウント Example、キャンセル と 認証。認証 を押すと " +
			"op が値を出し (図では伏せた)、op-reason が sign out してウィンドウが消え、op-reason-log にその呼び出しが " +
			"1 行で出る (許可・Claude・理由・コマンド)。",
		callUser:      "Proxmox に staging の VM を作って",
		callAssistant: "先に Proxmox の API の token が要る。",
		callHidden:    "(値。図では伏せた)",
		callSteps: []string{
			"Claude Code が理由をつけて op を呼ぶ",
			"1Password の承認の画面と一緒に、op-reason のウィンドウが誰が・なぜを出す",
			"許可すると、op が値を出す",
			"op-reason が sign out し、ウィンドウが消える",
			"呼び出しはすべて記録に残る: op-reason-log",
		},
		leakTitle: "1 回の承認と次の呼び出し: op だけと op-reason",
		leakDesc: "アニメーション。2 つの画面を並べる。左は 1 つの WSL セッションで op だけを使うとき: 1 回目の op で" +
			"画面の真ん中に出る 1Password の承認の画面を許可すると、同じ WSL セッションの次の op では画面なしで" +
			"値が出る。右は op-reason: 呼ぶたびに承認の画面と一緒に、右上の op-reason のウィンドウが呼び手と理由を出すので、" +
			"同じセッションの次の op もまた承認を求められ、誰が・なぜが分かる。",
		leakHeads: [2][2]string{
			{"op だけ", "同じ WSL セッションで op.exe"},
			{"op-reason", "呼ぶたびに新しい op-reason.exe"},
		},
		leakTerminal: "WSL · Claude Code",
		leakLater:    "同じ WSL セッションの 2 回目",
		leakApproved: "許可した",
		leakNoPrompt: "画面なし",
		leakSteps: [2][2]string{
			{"1. 1 回目の op: 画面で許可する", "2. 同じセッションの 2 回目: 画面なしで値が出る"},
			{
				"1. 1 回目の op: ウィンドウと承認の画面が出る",
				"2. 同じセッションの 2 回目: また承認を求め、誰が・なぜを出す",
			},
		},
		refuseTitle: "op-reason: 理由の無い呼び出し",
		refuseDesc: `アニメーション: 理由 (--reason) の無い op read "op://Private/proxmox/token" は、ウィンドウも承認の画面も出る前に` +
			"すぐ断られる。短い使い方と「op-reason: 理由 (--reason) がありません。人が打つときも要ります。」が出て、" +
			"echo $? で終了コード 2 が出る。",
		refuseSteps: []string{
			"理由 (--reason) の無い op",
			"すぐ断る: ウィンドウも承認の画面も出ない",
			"終了コードは 2。断ったことも記録に残る",
		},
		logTitle: "op-reason-log",
		logDesc: "アニメーション: op-reason-log が 1 呼び出し 1 行で、時刻・結果 (許可・断った (理由なし)・拒否)・" +
			"秒・呼び手 (Claude か人)・理由・コマンドを出す。呼び手・理由・結果の列が順に光る。",
		logSteps: []string{
			"op-reason-log: 直近 1 時間の呼び出しを 1 行ずつ",
			"誰が: Claude Code か人か (呼び手)",
			"なぜ: --reason で渡した理由 (理由)",
			"どうなったか: 許可・断った・拒否… (結果)",
			"呼び出しごとに、誰が・なぜ・どうなったか",
		},
		langTitle: "op-reason: ウィンドウで表示の言語を選ぶ",
		langDesc: "アニメーション: 画面の右上に op-reason のウィンドウが既定の英語で開き、最下行の右に言語の切り替え (English と " +
			"日本語 を並べた丸いスイッチ) が出る。ウィンドウの左には 1Password の承認の画面 (公開されている画像に合わせて" +
			"描いた再現。実機の画面そのものではない) が出る。" +
			"日本語 を押すと、ウィンドウはその場で日本語に変わる (日本語 が明るい側で太字になり、English が押せる側になる)。" +
			"フォーカスは承認の画面のままで、" +
			`選んだ言語は %LOCALAPPDATA%\op-reason\settings.json に残る。許可したあとの次の呼び出しは、ウィンドウが` +
			"日本語で開く。",
		langBadge: "フォーカスは承認の画面のまま",
		langSaved: "次の呼び出しのために覚える",
		langSteps: []string{
			"op-reason のウィンドウは、既定では英語で出る",
			"ウィンドウの右下の 日本語 を押す",
			"ウィンドウはその場で日本語に変わり、フォーカスは承認の画面のまま",
			"次の呼び出しも日本語: ウィンドウ・通知・端末の文・op-reason-log",
		},
		relayTitle: "op-reason の SSH の中継: ウィンドウ・トースト・通知",
		relayDesc: "アニメーション。Windows の画面で、ウィンドウを出さずに通った署名は、左上に op-reason のウィンドウと同じ暗い色の小さな" +
			"カード (トースト) を" +
			"後ろの字がうっすら透ける濃さ 90% で出す: 通過 · 人、ssh のコマンドと接続先、ターミナルの許可 · 理由なし。4 秒で" +
			"薄れて消える。ansible の 1 回の実行は同じ呼び出しで 8 回署名し、1 枚のカードが数 (×2 … ×8) と最後の" +
			"ホストを出し、署名のたびに光る。ほかの 3 つの呼び出しはそれぞれ一番上にカードを入れてほかを下へずらし、" +
			"4 枚目と 5 枚目は一番古いものをすぐ消す。消したカードは、その最後の署名から 4 秒まで 3 枚目の下の +N が" +
			"数える (+1、+2)。どのカードも最後の署名から 4 秒で薄れて消える。最後に、新しい呼び出しが右上の op-reason " +
			"のウィンドウで聞く。ウィンドウのプロセスの木は Claude Code から、起点の印の付いた bash.exe (動かすコマンドをその下の箱に" +
			"出す) を経て ssh.exe (その下にコマンドを出す) まで続き、起点から下を「この呼び出し」の枠が囲む (この呼び" +
			"出しを許可 が効く範囲)。答えを待つ残り秒が減っていき、右下に Windows " +
			"の通知が出て、その間に左上には別のトーストが出る。この呼び出しを許可 を押すとウィンドウと通知が一緒に消え、" +
			"その呼び出しの続きの署名は左上の 1 枚のトースト (×3) に出る。",
		relaySteps: []string{
			"ウィンドウを出さずに通った署名: 左上にトースト",
			"同じ呼び出しは 1 枚: ×N と最後の接続先、4 秒を数え直す",
			"別の呼び出しは一番上に入り、ほかは下へずれる",
			"4 枚目が来たら一番古いカードをすぐ消し、+N で数える",
			"最後の署名から 4 秒で薄れて消える",
			"聞く呼び出し: ウィンドウは右上、通知は右下。ウィンドウと一緒に消える",
		},
		relayApp: "Windows PowerShell",
	},
}

type logCallEntry struct {
	time   string
	result string
	secs   string
	caller string
	reason string // empty means None
	args   string
}

var logCalls = []logCallEntry{
	{time: "10:42:07", result: "approved", secs: "3", caller: "claude", reason: "proxmox", args: "read " + proxmoxRef},
	{time: "10:44:31", result: "refused", secs: "-", caller: "human", reason: "", args: "read " + proxmoxRef},
	{time: "10:46:02", result: "denied", secs: "6", caller: "claude", reason: "db", args: "read " + dbRef},
}

type relayCallSpec struct {
	caller  string
	command string
	dest    string
	answer  string
	reason  string // empty means None
}

var relayCalls = map[string]relayCallSpec{
	"pwsh":    {caller: "human", command: "ssh.exe -T git@github.com", dest: "git@github.com", answer: "terminal", reason: ""},
	"ansible": {caller: "human", command: `ssh.exe -o ControlMaster=auto {host} "/bin/sh -c 'echo ~'"`, dest: "{host}", answer: "call", reason: "config"},
	"c1":      {caller: "claude", command: `ssh.exe git@github.com "git-receive-pack 'me/r.git'"`, dest: "git@github.com", answer: "call", reason: "push"},
	"c2":      {caller: "human", command: `ssh.exe git@github.com "git-upload-pack 'me/infra.git'"`, dest: "git@github.com", answer: "terminal", reason: ""},
	"c3":      {caller: "git.exe", command: `ssh.exe -o SendEnv=GIT_PROTOCOL git@github.com "git-upload-pack 'me/app.git'"`, dest: "git@github.com", answer: "call", reason: ""},
	"c4":      {caller: "human", command: "ssh.exe -x -oRemoteCommand=none deploy@web-01 sftp", dest: "deploy@web-01", answer: "terminal", reason: ""},
	"c5":      {caller: "claude", command: `ssh.exe deploy@web-03 "journalctl -u app -n 50"`, dest: "deploy@web-03", answer: "call", reason: "logs"},
	"deploy":  {caller: "claude", command: `ssh.exe deploy@web-02 "systemctl status app"`, dest: "deploy@web-02", answer: "call", reason: "service"},
}

var relayReasons = map[string]map[string]string{
	"en": {
		"config":  "roll out the config",
		"push":    "push the login fix",
		"service": "check that the service runs",
		"logs":    "read the app's logs",
	},
	"ja": {
		"config":  "設定を配る",
		"push":    "ログインの修正を push する",
		"service": "サービスが動いているかを見る",
		"logs":    "アプリのログを読む",
	},
}

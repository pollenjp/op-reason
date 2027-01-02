# <img src="docs/images/icon.svg" alt="" width="56" height="56" align="absmiddle"> op-reason

English: [README.md](README.md)

> **非公式の道具です。** op-reason は個人の project で、1Password (AgileBits Inc.) が作ったもの・認めたもの・
> 支えるものではありません。1Password は AgileBits Inc. の商標です。

op-reason は、WSL と Windows で使う [1Password CLI](https://developer.1password.com/docs/cli/) (`op`) の wrapper です。呼ぶたびに

1. 理由が要ります: `op --reason "<なぜ>" <op の引数…>`
2. 1Password のデスクトップアプリの承認を、その 1 回の呼び出しに閉じ込めます
3. 1Password の承認の画面と一緒に、誰が・どこで・なぜ・何を打つかを出すウィンドウを出します
4. 記録に残します (`op-reason-log`)

![アニメーション: WSL の端末で Claude Code が op --reason "staging の VM を作るのに Proxmox の API の token を読む" read "op://Private/proxmox/token" を打つ。画面の右上に op-reason のウィンドウが暗い色で開き、一番上に理由を大きな字で、呼び手 (Claude Code と process id)・repository と branch・ディレクトリをチップで、コマンドを等幅の枠の中に出し、1Password の画面がふつう出る所を帯で示す。op-reason のウィンドウの左、手前に 1Password の承認の画面 (公開されている画像に合わせて描いた再現。実機の画面そのものではない) が出る: 1Passwordアクセスリクエストの見出し、端末のアイコンと 1Password のアイコンをつなぐチェック、許可 WindowsTerminal CLIにアクセスするには、アカウント Example、キャンセル と 認証。認証 を押すと op が値を出し (図では伏せた)、op-reason が sign out してウィンドウが消え、op-reason-log にその呼び出しが 1 行で出る (許可・Claude・理由・コマンド)。](docs/images/readme-1-call.ja.svg)

AI のコーディングエージェント (Claude Code など) に `op` を打たせるために作りました。承認する前に何のための依頼かが分かり、
1 回の承認が後の依頼に届かず、後からすべての呼び出しを見返せます。次に打つ呼び出しが決まっているエージェントは、それらを
並べて 1 回で承認を求められます ([まとめて承認する](#まとめて承認する))。前の出力を見て次を決めるときは、前もって許して
1 件ずつ後から打てます ([前もって許す](#前もって許す))。

op-reason は 1Password の SSH agent の前にも立てます。SSH の鍵を使うたびに、誰が何のために使うかが分かります:
[SSH の鍵: 中継](#ssh-の鍵-中継)。

## なぜ wrapper が要るのか

- **1 回の承認が後の呼び出しに漏れる。** 1Password のデスクトップアプリは、CLI の承認を `op.exe` を起こした Windows 側の
  親プロセスに付けます。同じ WSL セッションの中では、後続の呼び出し・サブシェル・AI エージェントが起こす `op.exe` がどれも
  同じ `wsl.exe` (または `wslhost.exe`) の子になり、`tmux` や `systemd` 配下など親を共有するペイン間でも引き継がれるため、
  1 回の承認が後の呼び出しに確認なしで届きます (別々に開いた WSL 端末どうしは親の `wsl.exe` が別なので共有しません)。
  op-reason は呼び出しごとに Windows で新しい `op-reason.exe` を起こし、それが `op.exe` を起こして、終わったら sign out
  します。Windows から呼ぶときは、`op-reason.exe` 自身が呼び出しごとの新しいプロセスです。
- **画面は誰が頼んでいるかを言わない。** 1Password の承認の画面は、どのプロセスが頼んでも端末の名前 (「WindowsTerminal」、
  WSL からは「wslhost」) しか出しません。op-reason のウィンドウは、呼び手 (人か、process id つきの Claude Code)・repo・branch・
  ディレクトリ・理由・コマンドを出します。
- **エージェントが何をしたかが残らない。** op-reason はすべての呼び出し・断り・見つけたことを JSON Lines で記録します。

![アニメーション。2 つの画面を並べる。左は 1 つの WSL セッションで op だけを使うとき: 1 回目の op で画面の真ん中に出る 1Password の承認の画面を許可すると、同じ WSL セッションの次の op では画面なしで値が出る。右は op-reason: 呼ぶたびに承認の画面と一緒に、右上の op-reason のウィンドウが呼び手と理由を出すので、同じセッションの次の op もまた承認を求められ、誰が・なぜが分かる。](docs/images/readme-2-approval-leak.ja.svg)

## 仕組み

![op-reason の部品](docs/architecture/plantuml/out/01_overview.svg)

WSL からの呼び出しでは、WSL の実行ファイルが理由を確かめ、呼び手と場所を集め、Windows で新しい `op-reason.exe --run` を
起こして呼び出しを渡します。`op-reason.exe` は WSL と Windows で共通の lock を取り (承認の画面は一度に 1 つ)、作業している
画面 (前面のウィンドウのある画面) の右上にウィンドウを出し (ウィンドウが閉じると消える Windows の通知も出します)、あなたの stdin・stdout・stderr の
まま `op.exe` を起こし、`op` が終わると `op.exe whoami` を打ち、session があれば
`op.exe signout --all` を打ちます。Windows から呼ぶときは、`op-reason.exe` がこれを全部自分のプロセスで行います
(lock・ウィンドウの文・記録は同じです)。

`op-reason.exe` が動かないところ (署名が無いので、Smart App Control に止められることがあります) では、PowerShell の
launcher `launcher.ps1` が新しい `powershell.exe` で同じ仕事をします (そのウィンドウはいつも主画面の右上に出て、通知は通知
センターに残ります)。WSL からの呼び出しはひとりでにそちらへ回り、Windows
では PowerShell の入口がそれを使います。詳しくは [docs/architecture/README.md](docs/architecture/README.md) (英語)。

## 要るもの

- WSL の側: Windows の interop が使える WSL 2 (Windows の `PATH` が WSL の `PATH` に入っていて、`op.exe`・`op-reason.exe`・
  `wslpath` が見つかること)
- Windows に、**設定 → 開発者 → 1Password CLI と連携** を入れた 1Password のデスクトップアプリ、1Password CLI
  (`op.exe`。たとえば `winget install AgileBits.1Password.CLI`)、Windows 向けの op-reason (MSI インストーラーまたは
  Windows の zip。WSL からの呼び出しも、その `op-reason.exe` でウィンドウを出します)
- Windows PowerShell 5.1 (Windows に入っています)。回避経路 (`launcher.ps1` と PowerShell の入口) だけが使います

## 入れ方

### Release から

Release は v0.1.0 から始まります。各 Release に、x86_64 と aarch64 の Linux の静的な実行ファイル、Windows の MSI
インストーラー (`op-reason-windows.msi`)、Windows の zip (`op-reason-windows.zip`) が、それぞれ SHA-256 のファイルつきで
あります。**WSL では両方を入れてください**: 下の Linux の実行ファイルと、[Windows で](#windows-で) に書いた Windows 向けの
op-reason です (WSL からの呼び出しは、その `op-reason.exe` でウィンドウを出します。両方とも同じ版にしてください)。

```sh
arch=$(uname -m)   # x86_64 か aarch64
base=https://github.com/pollenjp/op-reason/releases/latest/download
curl -fLO "${base}/op-reason-${arch}-linux"
curl -fLO "${base}/op-reason-${arch}-linux.sha256"
sha256sum -c "op-reason-${arch}-linux.sha256"
install -m 755 "op-reason-${arch}-linux" ~/.local/bin/op-reason
ln -sf op-reason ~/.local/bin/op-reason-log
ln -sf op-reason ~/.local/bin/op     # 任意: `op` を wrapper にする (PATH で ~/.local/bin を先に置く)
ln -sf op-reason ~/.local/bin/op-reason-ssh   # 任意: SSH の中継を通して ssh を打つ (下)
```

WSL の実行ファイルは、`op-reason.exe` を `PATH` (WSL は Windows の `PATH` を足します) か `OPREASON_EXE` の指す所
(`/mnt/c/Users/<あなた>/AppData/Local/Programs/op-reason/op-reason.exe` のような WSL のパス) から探し、`launcher.ps1` は
その隣から探します。

### Nix で

```sh
nix profile install github:pollenjp/op-reason      # op-reason・op-reason-log・op-reason-ssh
nix profile install github:pollenjp/op-reason#op   # 同じものに `op` を足したもの
```

flake の input にもできます: `packages.<system>.default` と `packages.<system>.op`。

### Windows で

各 Release に、同じ中身が入った 2 つの Windows 向けパッケージ (それぞれ `.sha256` つき) があります:

- **`op-reason-windows.msi`**: ユーザー単位の Windows インストーラー (管理者権限・UAC 不要)。既定で
  `%LOCALAPPDATA%\Programs\op-reason` に入れ、ユーザーの `PATH` に足します。ショートカットや `powershell-entry` の `PATH`
  優先も選べ、アンインストールで入れたものをまとめて外せます。
- **`op-reason-windows.zip`**: 同じ中身の zip。自動配布スクリプト向け、または未署名の MSI 自体が Smart App Control に
  止められるマシン向けです。

どちらも中身は同じです:

- `op-reason.exe`: Windows の入口です。理由・lock・ウィンドウ・`op.exe`・sign out・記録まで、1 回の呼び出しを 1 つの program で
  こなします。WSL からの呼び出しのウィンドウを出すのもこれです。
- `launcher.ps1`: WSL からの呼び出しの回避経路です。
- `powershell-entry\`: PowerShell の入口です。Smart App Control に `op-reason.exe` を止められるマシン向けです (下)。
- `SKILL.md`・README・ライセンス。

#### MSI インストーラーで入れる

最新の Release から `op-reason-windows.msi` と `op-reason-windows.msi.sha256` を落とし、SHA-256 を確かめて実行します
(管理者権限は要りません)。PowerShell で:

```powershell
$base = 'https://github.com/pollenjp/op-reason/releases/latest/download'
$msi = "$env:TEMP\op-reason-windows.msi"
Invoke-WebRequest "$base/op-reason-windows.msi" -OutFile $msi -UseBasicParsing
Invoke-WebRequest "$base/op-reason-windows.msi.sha256" -OutFile "$msi.sha256" -UseBasicParsing
$want = (Get-Content "$msi.sha256").Split(' ')[0]
if ((Get-FileHash $msi -Algorithm SHA256).Hash -ne $want) { throw 'SHA-256 が合いません' }
Start-Process msiexec.exe -ArgumentList '/i', "`"$msi`"" -Wait
```

Custom Setup のツリーで入れる項目を選べます (入れたあとも **設定 → アプリ → インストールされているアプリ → op-reason → 変更**
から付け外しできます):

- **op-reason** (必須): 上のファイル一式を `%LOCALAPPDATA%\Programs\op-reason` (または指定したフォルダー) に置きます。
- **Add to user PATH** (既定でオン): インストール先のフォルダーをユーザーの `PATH` に足し、これから開く端末から `op-reason`
  を呼べるようにします。
  - **Use PowerShell entry first (for Smart App Control)** (既定でオフ): `<インストール先>\powershell-entry` をインストール先より
    前にユーザーの `PATH` へ足します。
- **Start Menu shortcut** (既定でオン): スタートメニューに `op-reason.lnk` (`op-reason.exe --settings`) を置きます
  (`op-reason --settings set start-menu on` と同じ形です)。
- **Desktop shortcut** (既定でオフ): デスクトップに `op-reason.lnk` (`op-reason.exe --settings`) を置きます。
- **認証情報拡張の導入案内**: 対話インストールの完了画面 (`ExitDialog`) に、任意のチェックボックス (既定でオフ) が出ます。
  チェックを入れて **Finish** を押したときだけ、[`op-reason-cred`](https://github.com/pollenjp/op-reason-cred#readme)
  (AWS・GCP や各種 CLI 向けの認証情報ブローカー拡張) の導入ガイドを既定ブラウザで開きます。サイレント導入 (`/qn`) や版上げ・
  アンインストールではブラウザを開きません。

サイレント導入 (`msiexec /qn`) の例:

```powershell
msiexec /i "$msi" /qn                                                              # 既定: PATH + スタートメニュー
msiexec /i "$msi" /qn ADDLOCAL=Core,PathExe,PathPowerShellEntry                    # PowerShell の入口を PATH の先頭に
msiexec /i "$msi" /qn ADDLOCAL=Core,PathExe,StartMenuShortcut,DesktopShortcut      # PATH + スタートメニュー + デスクトップ
```

- **SSH の中継が動いているときの版上げ**: 先に中継を止め (`op-reason --settings relay stop`、またはトレイのアイコン /
  設定ウィンドウから)、新しい MSI を流したあとに起こし直してください (`op-reason --settings relay start`)。
- **アンインストール** (**インストールされているアプリ** または `msiexec /x "$msi" /qn`) で、入れたファイル・インストーラーが足した
  `PATH`・インストーラーが置いたショートカットが外れます。`%LOCALAPPDATA%\op-reason` の記録と設定は残ります (SSH の中継のタスクが
  不要なら、先に `op-reason --settings set relay.autostart off` で外してください)。
- **同じフォルダーで MSI と zip 展開を混ぜない**: マシンごとにどちらか一方にしてください。手動の zip から MSI へ切り替えるときは、
  手で足した `PATH` の行を先に外しておくと、アンインストールまで MSI がきれいに管理できます。

#### zip で入れる (ポータブル / Smart App Control の回避経路)

`op-reason-windows.msi` には署名が無いため、Windows 11 の Smart App Control にインストーラー自体が止められることがあります。
その場合 (や、自動配布スクリプトで版を固定したい場合) は、`op-reason-windows.zip` を展開して 1 つのフォルダーに置き、そのフォルダーを
`PATH` に足します。PowerShell で:

```powershell
$dir = "$env:LOCALAPPDATA\Programs\op-reason"    # どのフォルダーでもよい (下で PATH に足す)
$base = 'https://github.com/pollenjp/op-reason/releases/latest/download'
$zip = "$env:TEMP\op-reason-windows.zip"
Invoke-WebRequest "$base/op-reason-windows.zip" -OutFile $zip -UseBasicParsing
Invoke-WebRequest "$base/op-reason-windows.zip.sha256" -OutFile "$zip.sha256" -UseBasicParsing
$want = (Get-Content "$zip.sha256").Split(' ')[0]
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $want) { throw 'SHA-256 が合いません' }
Expand-Archive $zip -DestinationPath $env:TEMP -Force
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item "$env:TEMP\op-reason-windows\*" $dir -Recurse -Force
& "$dir\op-reason.exe" --version
$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
if (($userPath -split ';') -notcontains $dir) {
  [Environment]::SetEnvironmentVariable('Path', "$userPath;$dir", 'User')    # これから開く端末に効く
}
```

新しい `PATH` は、これから開く端末に効きます。WSL に効くのは `wsl --shutdown` の後です (か、`OPREASON_EXE` を入れます)。

- **`op-reason.exe` と `op-reason-windows.msi` には署名がありません。** 起こす前に Windows が警告を出すことがあり (SmartScreen)、
  Smart App Control がオンだと起こすこと自体を断ることがあります (新しい版でもまた断られえます)。そのとき WSL からの呼び出しは、
  ひとりでに `launcher.ps1` へ回ります (stderr に 1 行そう出ます)。Windows では下の PowerShell の入口を使ってください。
- PowerShell・cmd.exe・ほかの program のどれからも同じように呼べ、引数はそのまま `op` に届きます (`--` も引用符なしで
  届きます)。
- **端末の外から起こすと** (タスク スケジューラーのタスク・ダブルクリック・ショートカット)、Windows 11 24H2 以降
  (と Windows Server 2025) では `op-reason.exe` にコンソールウィンドウが出ません: 受け継ぐコンソールが無ければ作らないよう
  求めます。ダブルクリックは設定ウィンドウを開きます。そうして起こしたときの出力はどこにも出ないので、`op-reason` は端末で
  打ってください。それより前の Windows は、コンソールウィンドウを一瞬だけ出します。
- **PowerShell での出力**: PowerShell は program の出力を `[Console]::OutputEncoding` で読みます。`op` の出力に ASCII 以外が
  あるときは、`$x = op-reason …` の前に `[Console]::OutputEncoding = [Text.Encoding]::UTF8` を打ってください。binary の
  出力は `op` の `--out-file` で受けてください。
- **記録**は `%LOCALAPPDATA%\op-reason\log.jsonl` です (WSL と同じ形)。`op-reason --log` で見られます。
- WSL と Windows の呼び出しは一度に 1 つずつ走ります (`op-reason.exe` と launcher が、呼び出しの間 mutex `Local\op-reason`
  を持ちます)。
- **WSL からの呼び出し**: `OPREASON_RUNNER=launcher` で `op-reason.exe` を飛ばします (Smart App Control に止められるなら、
  毎回の試しとその通知が無くなります)。`OPREASON_RUNNER=exe` なら回避しません。

#### Smart App Control に op-reason.exe を止められたら: PowerShell の入口

zip の `powershell-entry` フォルダーに、`op-reason.ps1` (入口)・`op-reason.cmd` (cmd.exe やほかの program 向けの shim)・
`launcher.ps1` と `SKILL.md` の写しがあります。Windows に入っている Windows PowerShell で動く script で、Smart App Control が
オンのマシンでも動きました。そのかわり遅く、ウィンドウが出るのは呼んでから 1〜1.5 秒ほど後です (`op-reason.exe` は数十ミリ秒。
GitHub の Windows の runner で測った値)。`<フォルダー>\powershell-entry` を `PATH` の `<フォルダー>` **より前に**足して
ください。`op-reason` で PowerShell の入口が走り、WSL はそのまま `<フォルダー>` の `op-reason.exe` と `launcher.ps1` を
見つけます (WSL からの呼び出しは何も変えなくてよい)。入口だけ別のフォルダーなのは、PowerShell が同じフォルダーの
`op-reason.exe` より `op-reason.ps1` を先に選ぶためです。

- **PowerShell から**は、`op-reason` で `op-reason.ps1` が走ります。script を許す必要があります: 既定の実行の方針
  (Restricted) は script を断り、インターネットから来たファイルには Mark of the Web が付きます。
  `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned` と `Unblock-File <フォルダー>\powershell-entry\*.ps1` を打つか、代わりに
  `op-reason.cmd` を呼んでください。`-ExecutionPolicy Bypass` で動いている shell (Claude Code の tool の shell など) は、
  `op-reason.ps1` をそのまま呼べます。
- **cmd.exe やほかの program から**は `op-reason.cmd` を呼びます。cmd.exe は引数を読み直すので、空白の無い引数に `&`・`|`・
  `<`・`>`・`^`・`%` があると崩れることがあります (「BatBadBut」と呼ばれる問題)。そうした引数は引用符で囲むか、PowerShell
  から `op-reason.ps1` を呼んでください。
- **PowerShell の `--`**: 引用符で囲まない `--` は PowerShell が取ります。`op run` の子のコマンドの前には `'--'` と書いて
  ください: `op-reason --reason "…" run '--' my-command`。
- **PowerShell での出力**: `$x = op-reason …` は `op` の出力を文字 (UTF-8) として受け取ります。binary の出力は `op` の
  `--out-file` か、cmd.exe でリダイレクトした `op-reason.cmd` で受けてください。
- **記録**は同じファイルです。PowerShell の入口には記録を見るコマンドがありません:
  `Get-Content $env:LOCALAPPDATA\op-reason\log.jsonl | ConvertFrom-Json | Format-Table time, event, reason`

### fish の補完

```sh
op-reason --completion fish >~/.config/fish/completions/op.fish
op-reason --completion fish op-reason >~/.config/fish/completions/op-reason.fish
```

この補完は `op` を呼びません (fish に同梱の `op` の補完は `op completion fish` を打ち、wrapper は理由が無いので断ります)。
Nix の package は補完も入れます。

## 使い方

```sh
op --reason "staging の VM を作るのに Proxmox の API の token を読む" read "op://Private/proxmox/token"
```

- 理由は、何のために何を読む・書くかを 1 文で書きます。ウィンドウと記録に出ます。
- `--reason "<理由>"` でも `--reason=<理由>` でもよく、`--` より前ならどこに置いてもかまいません (`--` より後ろは、
  `op run` の子のコマンドのように `op` の引数です)。
- `op --version`・`op --help`・`op help <コマンド>`・`op <コマンド> --help` は理由なしで通ります (画面もウィンドウも出ません)。
- 引数なしの `op` は wrapper の使い方を出します。
- **op-reason のウィンドウが出ていない 1Password CLI の承認の画面は、拒否してください。**

![アニメーション: 理由 (--reason) の無い op read "op://Private/proxmox/token" は、ウィンドウも承認の画面も出る前にすぐ断られる。短い使い方と「op-reason: 理由 (--reason) がありません。人が打つときも要ります。」が出て、echo $? で終了コード 2 が出る。](docs/images/readme-3-no-reason.ja.svg)

例は symlink の `op` で書いています。`op-reason` の名前で呼んでも同じ動きで、`--help` と `--version` を単独で渡したとき
だけ wrapper 自身のものになります。Windows では `op-reason` と打ちます。

### ウィンドウ

`op-reason.exe` は呼び出しのウィンドウを、作業している画面の右上にヘッダー帯 (`op-reason` バッジ・見出し・開閉トグル
`▾` / `▸`。タイトルバーは `op-reason — <タイトル>`) 付きで出します。ヘッダー帯をクリックすると、幅を変えずに高さだけを
小さな要約カード (約 64〜76 DIP。フォーカスを奪わず、SSH 中継ウィンドウの下端 4 px の残り時間バーは維持、誤操作防止のため
ボタンと言語切替は非表示) に折りたたんだり再展開したりできます。展開した表示では、一番上に理由を大きな字で、呼び手
(Claude Code とその
process id、または人)・herdr の workspace と pane・repository と branch・ディレクトリをチップで、コマンドを等幅の枠の中に
プログラムとファイル名を色分けして、対象の項目と読む参照を ([下](#読む参照)) 出します。その下の帯には画面の小さな絵があり、
1Password の画面がふつう出る所 (画面の中央) と、出ないときに待っている所 (右下のトレイの 1Password のアイコン。隠れていれば
^ の中) を示します。最後に、このウィンドウが出ていない承認の画面は拒否してください、の赤い行が出ます。既定の色は 1Password に
合わせた青基調 (`blue`) で、Windows のアプリのモード (設定 → 個人用設定 → 色) の暗い・明るいに合わせて切り替わり、
[設定](#設定) からプリセットや 11 ロールの個別色を変更できます。PowerShell の launcher のウィンドウ
(代わりの道) は、前の飾りの無い見た目のままです。

op-reason のウィンドウ・トースト・通知 (と `op-reason --log`) は、文字の向きを変える字と描かれない字を、右から左への上書きなら
`<U+202E>`、ゼロ幅の空白なら `<U+200B>` のように code point で見せ、改行は空白にします。コマンド・理由・パスが別のものに
読めたり (`exe.txt` が `txt.exe` と描かれる)、語を隠したりしないためです ([設計](docs/superpowers/specs/2026-12-06-shown-text-and-ssh-facts-design.md) (英語))。

### wrapper の option (最初の引数のときだけ)

| コマンド | すること |
| --- | --- |
| `op-reason --help`・`op-reason -h` | wrapper の使い方 |
| `op-reason --version`・`op-reason -V` | op-reason の版 |
| `op-reason --skill` | AI エージェント向けの手引き (SKILL.md)。断るときの文からも案内します |
| `op-reason --completion fish [<コマンド>]` | `op` (か `<コマンド>`) の fish の補完 |
| `op-reason-log`・`op-reason --log` | 記録を見る (下) |
| `op-reason --settings …` | op-reason の設定: `list`・`get`・`set`・`check`・SSH の中継とその覚えている答え (`answers`)。後ろに何も無ければ設定ウィンドウ ([設定](#設定)) |
| `op-reason --hook claude\|codex\|agy` | SSH の呼び出しごとに理由を渡す、Claude Code・Codex CLI・Antigravity CLI の hook ([コーディングエージェント: SSH の呼び出しごとの理由](#コーディングエージェント-ssh-の呼び出しごとの理由)) |
| `op-reason --batch <ファイル>` | 10 件までの op を 1 回の承認で打つ ([まとめて承認する](#まとめて承認する)) |
| `op-reason --pre-approve <ファイル>`・`op-reason --pre-approve end` | 最初の 1 件をすぐ打ち、残りを数分だけ前もって許す。今すぐ終える ([前もって許す](#前もって許す)) |

### 記録

```sh
op-reason-log              # 直近 1 時間に始まった呼び出し
op-reason-log --since 1d   # 30m・2h・1d…
op-reason-log --all        # 残っている記録を全部
op-reason-log --json       # 1 呼び出し 1 行の JSON (理由とコマンドを切らず、読む参照を全部)
```

![アニメーション: op-reason-log が 1 呼び出し 1 行で、時刻・結果 (許可・断った (理由なし)・拒否)・秒・呼び手 (Claude か人)・理由・コマンドを出す。呼び手・理由・結果の列が順に光る。](docs/images/readme-4-log.ja.svg)

記録は WSL では `${XDG_STATE_HOME:-~/.local/state}/op-reason/log.jsonl`、Windows では `%LOCALAPPDATA%\op-reason\log.jsonl`
です (1 MiB で `log.1.jsonl` へ回します。Windows の `op-reason --log` も同じ option を取ります)。`op` の出力と
token は書かず、`--session`・`--secret-key` と `name=value` の引数の値は伏せます。文字の向きを変える字と描かれない字は
JSON の escape (`\u202e`) で書きます。JSON として読めば値は元のままで、ファイルをそのまま見ても字は働きません。表では
`<U+202E>` と出ます。記録の形は [docs/architecture/README.md](docs/architecture/README.md) にあります。

### 読む参照

ウィンドウのコマンドの枠の下には、呼び出しが対象にする 1Password の項目 (`op item get`・`edit`・`delete`・`move`・`share` と
`op document get`・`edit`・`delete`。複数形の `items` / `documents` と `item move` の `--current-vault` も含みます) と、
読む `op://` の参照 (引数の参照、`op inject` の `-i` ファイルか stdin のテンプレートの参照、`op run` の `--env-file` の参照)
へのクリックできるリンクが並びます。ウィンドウには 8 件まで出し、残りは「ほか N 件」とします。記録には参照が全部残り、
`op-reason-log` はファイルか stdin から読んだ参照の数をコマンドに添えます。

```text
コマンド: op item delete "deploy token" --vault Private
対象の項目:
    deploy token · Private (kv2xr7c3fy6bqpuxl5ttm4wa3e)                     ← リンク

コマンド: op inject -i app.env.tpl -o .env
読む参照 (10 件・app.env.tpl から):
    op://abcdefghijklmnopqrstuvwxyz/0123456789abcdefghijklmnop/password    ← リンク
    op://Private/proxmox/token — deploy token                              ← ID 解決済みのリンク
    …
    ほか 2 件
```

- リンクを押して離すと、1Password のアプリがその項目を開いて前に出ます。承認の画面はその手前に残り、そのまま答えられます。
  op-reason のウィンドウはフォーカスを取りません。1Password がロック中のときは、押しても何も変わりません。変数を含む参照
  (`$APP_ENV`・`${…}`)・共有リンク (`https://…`)・標準入力 (`-`)・`item create` / `item list` にはリンクを付けません。
- **3 つの ID が揃っているとき (追加承認なし)**: リンクにはアカウントの ID (`op whoami --format json` からサインインの
  ホスト名とともに `%LOCALAPPDATA%\op-reason\account.json` に控えたもの)・26 文字の vault ID・26 文字の項目 ID の 3 つが
  要ります。3 つとも揃っていれば、追加コマンドは一切走らず **承認 1 回のまま**、すぐにリンクが付きます (`op-reason.exe` と
  回避経路の `launcher.ps1` の両方)。
- **情報が足りないときの自動 2 段階解決 (`op-reason.exe`)**: 項目や vault が名前で指定されているとき、`--vault` が省略されて
  いるとき、または `account.json` にまだアカウントが無いときは、`op-reason.exe` が自動で前段に読み取り専用のメタデータ取得を
  挟みます — 秘密の値を一切返さない `op item list [--vault <vault>] [--account <account>] --include-archive --format json`
  (アカウント ID だけが未登録なら `op account get [--account <account>] --format json`) です。前段のウィンドウは本命の承認
  ウィンドウと一目で区別できる専用のティール基調スタイル (虫眼鏡アイコン・**自動前段** バッジ付き「リンク表示のための内部取得」。
  通常プリセットが `teal` のときは `slate` に自動退避) で開き、最上部の安心バナーに「呼び出し元には渡りません」「秘密値は
  読みません」「取得直後に自動で `op signout --all`」の 3 点を示し、今実行する内部コマンドを主役に、きっかけになった本命の理由と
  コマンドを下段の控えめな補助カードにまとめて出します。前段が通ったら
  直後に `op whoami` でアカウント ID を控え、**必ず `op signout --all` で CLI の session を閉じてから** (前段の承認が本命に
  流用されるのを防ぐため)、解決したリンクと題名付きの本命ウィンドウを開きます (0 件一致なら「見つかりません」でリンクなし、
  同名の重複なら「N 件一致」と最大 8 件の候補リンク、`op-reason-log` には `許可 (項目 ID)` と記録)。前段が拒否・時間切れ・失敗した
  ときはそこで止まり、本命コマンドは走りません。
- **PowerShell の回避経路 (`launcher.ps1`)**: 2 段階の前段解決は行わず、`account.json` にアカウントが控えられたあとの ID 揃いの
  対象の項目と参照にリンクを付けます (最初の呼び出しではリンクが付かないわけを出します)。`account.json` を消す (または設定ウィンドウの
  **忘れる** を押す) と、控えたアカウントを忘れます。
- WSL では stdin のテンプレートを op-reason が先に読みます (op には同じ中身を渡します)。PowerShell の入口 (Smart App
  Control のときの回り道) は stdin を読まないので、引数とファイルの参照だけが並びます。

### まとめて承認する

次に打つ呼び出しが決まっているとき (項目を 3 つ読み、2 つ消す、など) は、ファイルに並べて 1 回で承認を求められます:

```sh
op-reason --batch calls.json        # 標準入力から渡すなら: op-reason --batch - <calls.json
```

```json
{
  "reason": "失敗したデプロイが残した API の token の重複を片付ける",
  "calls": [
    {"args": ["item", "get", "deploy token", "--vault", "Private", "--fields", "notesPlain"]},
    {"args": ["item", "delete", "kv2xr7c3fy6bqpuxl5ttm4wa3e", "--vault", "Private"],
     "reason": "2 つのうち古い方を消す"}
  ]
}
```

- `reason` には、まとめた呼び出しが何のためかを書きます。呼び出しごとの `reason` を足してもかまいません。`args` は `op` を
  除いた op の引数です。10 件まで。知らない欄・引数の中の `--reason`・`-i` の無い `op inject` は、何も打たずに断ります
  (終了コード 2)。
- 1 つの `op-reason.exe` が、1 回の呼び出しと同じようにこの順に打ちます。ウィンドウは 1 つで、すべての呼び出しを並べ
  (呼び出しごとの理由・コマンド・各段のコマンド枠のすぐ下の対象の項目や `op://` 参照のリンク、消す呼び出しには **削除**、
  書き換える呼び出しには **書き換え**)、1Password の確認は
  最初の呼び出しの 1 回、sign out は最後に 1 回です (失敗・Ctrl+C・エラーのときも)。承認はその 1 つの process に結び付き、
  その process と一緒に終わります。名前指定や `--vault` 省略 (または未登録アカウント) の段が含まれるときは、`op-reason.exe` が
  先に最小回数の読み取り専用メタデータ取得で全段まとめて ID を解決し、`op signout --all` で session を閉じてからバッチ本体の承認を
  求めます。
- 失敗した呼び出し (承認の拒否も) でそこで止め、その後は打ちません。拒否の後に次の確認が出ることはありません。終了コードは
  その呼び出しのもので、標準エラーの最後の行に何を打ったかが出ます。
- 呼び出しごとの出力の前に、標準出力に見出しの行 `==> [n/N] <コマンド> <==` が出ます
  (例: `==> [1/2] op item get "deploy token" --vault Private --fields notesPlain <==`)。バイナリの出力はファイル
  (`--out-file`) に書いてください。
- 呼び出しには標準入力を渡しません (`NUL`)。雛形はファイルで渡します (`op inject -i`・`--template`)。
- `op-reason-log` は呼び出しを 1 件ずつ「(まとめて 1/2)」の印つきで出し、打たなかった呼び出しは「断った (打たず (前の
  呼び出しが失敗))」と出します。
- まとめた呼び出しには `op-reason.exe` が要ります。PowerShell の launcher と PowerShell の入口 (Smart App Control の代わりの道)
  は 1 件ずつしか打たないので断ります。service account か Connect の token があるときも断ります。

設計: [docs/superpowers/specs/2026-12-06-batch-approval-design.md](docs/superpowers/specs/2026-12-06-batch-approval-design.md) (英語)。

### 前もって許す

次の呼び出しが前の出力で決まるとき (項目を読んでから、それかほかの項目を消す、など) は、まとめた呼び出しにできません。
代わりに前もって許します。最初の 1 件はすぐ打ち、残りは数分のあいだ、ふつうの `op` の呼び出しとして、ウィンドウも承認の
画面も無しに打てます。

```sh
op-reason --pre-approve ahead.json
```

```json
{
  "reason": "2 つある deploy の token のどちらが古いかを確かめて消す",
  "minutes": 5,
  "calls": [
    {"args": ["item", "get", "kv2xr7c3fy6bqpuxl5ttm4wa3e", "--vault", "Private", "--fields", "notesPlain"]},
    {"args": ["item", "delete", "kv2xr7c3fy6bqpuxl5ttm4wa3e", "--vault", "Private"], "reason": "1 つ目を消す"},
    {"args": ["item", "delete", "h4b2d7nq3x5mzr8wt6ycpk9eau", "--vault", "Private"], "reason": "2 つ目を消す"}
  ]
}
```

- 最初の 1 件はすぐに打ち、すべての呼び出し (各段のコマンド枠のすぐ下の対象の項目や `op://` 参照のリンクつき。ID が揃わない段が
  あれば先に 1 回の読み取り専用メタデータ取得と `op signout --all` で解決します) と残りを打てる時刻を並べたウィンドウを出します。
  1Password の確認はその 1 回です。
  その後は `op --reason "1 つ目を消す" item delete kv2xr7c3fy6bqpuxl5ttm4wa3e --vault Private` が、ファイルに書いたとおりの
  引数で、同じ呼び手 (同じ Claude Code の会話、または同じ shell) が同じディレクトリから、時刻の前に打てば、ウィンドウなしで
  1 回だけ通ります。そう通ったことは標準エラーの 1 行で分かります。
- op-reason の process (holder: `op-reason.exe --hold`) が承認を預かり、前もって許した呼び出しの `op.exe` をすべて起こすので、
  承認はほかへ届きません。ほかの program は、holder の下に process を起こすことも、holder に書き込むこともできません。その間、
  画面の右上のウィンドウが残りの呼び出しと残り時間を出し、**今すぐ終える** を置きます。
- すべて打ったとき・時間切れ (`minutes`: 1〜10、既定 5)・**今すぐ終える** か `op-reason --pre-approve end`・最初の呼び出しが
  拒否されたとき、そして **ほかの** desktop の op の呼び出しが来たとき (誰からでも。その呼び出しはふつうどおりウィンドウを出して
  確認します) に終わり、holder が sign out します。
- 前もって許せるのは `read`・`item`・`document`・`vault`・`user`・`group`・`account`・`whoami` だけで、どれも同じ `--account`
  (か無し) にします。後から打つ呼び出しには標準入力を渡しません。標準入力から読む呼び出し (item の雛形・document) に中身を
  渡すと通らず、ふつうどおり確認します。最初の 1 件は 1Password が承認する呼び出しにしてください。
- 記録: 最初の呼び出しと後から打った呼び出しは `op-reason-log` で「(前もって n/N)」の印が付き、後から打ったものは「通過」と出ます。
  前もって許したものの始まりと終わり (終わったわけ・残りの件数) も、それぞれ 1 行の記録になります。
- 止められないもの: 同じアカウントの program は、呼び手になりすまして、宣言した呼び出しを先に打てます。得られるのは、
  エージェントに読ませると許したものです。管理者として動く program や、debugger のようにあなたの process の thread を
  乗っ取れる program は、承認そのものを使えます。考え方は設計に書いています。

### AI エージェント

op-reason を初めて使うエージェントは、最初に `op-reason --skill` を打ってください。理由をつけた `op` の呼び方と、
拒否・時間切れのときにすること (打ち直さず、ユーザーに聞く) が書いてあります。Claude Code が自分で見つける所へ置くには、
Windows なら `op-reason --settings set skill.windows on`、WSL の distro なら `set skill.wsl.<distro> on` です
([設定](#設定))。SSH の鍵では、hook の `op-reason --hook claude|codex|agy` が Claude Code・Codex CLI・Antigravity CLI の SSH の呼び出しごとに理由を渡します
([コーディングエージェント: SSH の呼び出しごとの理由](#コーディングエージェント-ssh-の呼び出しごとの理由))。
Windows では、同じ hook が 1Password CLI (`op`・`op.exe`) を直に起こすコマンドも止めます。

### 表示の言語

既定は英語です。ウィンドウの右下の **日本語** (か **English**) を押すと切り替わります。ウィンドウはその場で変わり、1Password の承認の
画面からフォーカスを奪いません。次の呼び出しからは、ウィンドウ・通知・文・`op-reason-log` がその言語になります (Windows でも
WSL でも)。選んだ言語は `%LOCALAPPDATA%\op-reason\settings.json` に残ります。`op-reason --settings set lang ja` でも
選べ、`set lang default` で `OPREASON_LANG` に戻ります (WSL の控え `~/.local/state/op-reason/lang.json` は
`op-reason --settings` が直します。そうでなければ次の呼び出しが直します)。

![アニメーション: 画面の右上に op-reason のウィンドウが既定の英語で開き、最下行の右に言語の切り替え (English と 日本語 を並べた丸いスイッチ) が出る。ウィンドウの左には 1Password の承認の画面 (公開されている画像に合わせて描いた再現。実機の画面そのものではない) が出る。日本語 を押すと、ウィンドウはその場で日本語に変わる (日本語 が明るい側で太字になり、English が押せる側になる)。フォーカスは承認の画面のままで、選んだ言語は %LOCALAPPDATA%\op-reason\settings.json に残る。許可したあとの次の呼び出しは、ウィンドウが日本語で開く。](docs/images/readme-5-language.ja.svg)

### 終了コード

| コード | 意味 |
| --- | --- |
| `op` の終了コード | 呼び出しが走った (まとめた呼び出しでは、失敗した呼び出しのコード。すべて打てたら 0。前もって許すときは最初の呼び出しのもの) |
| 2 | 理由が無い・理由が空・引数が Windows に渡せないほど長い・wrapper の option の誤り |
| 75 | ほかの呼び出し (WSL か Windows) の承認待ちが終わらない (lock を待つ上限を超えた) |
| 127 | `op.exe`・`op-reason.exe` (とその回避経路)・`launcher.ps1`・`powershell.exe`・`wslpath` が見つからない・起こせない、または `wslpath -w` がパスを変換できない |
| 1 | `op-reason.exe` か launcher が `op.exe` を起こせなかった |
| 129・130・143 | SIGHUP・SIGINT・SIGTERM で止められた (WSL)。Windows では Ctrl+C が 130、`op-reason.exe` のコンソールが閉じられたら 129 |

### 環境変数

| 変数 | 意味 |
| --- | --- |
| `OPREASON_LANG` | `en` か `ja`: ウィンドウで言語を選んでいない間の、文・ウィンドウ・記録の表の言語 ([表示の言語](#表示の言語))。既定は英語 (`LANG` と Windows の表示の言語は見ません) |
| `OPREASON_SOUND` | `settings.json` に `sound` が無いときの通知音 ([設定](#設定)): 内蔵プリセット 8 種 (`crystal-op`・`crystal-ask`・`marimba-op`・`marimba-ask`・`synth-op`・`synth-ask`・`minimal-op`・`minimal-ask`)・`.wav` の絶対パス・`off`・`default` (実効の既定は `crystal-op`) |
| `OPREASON_TEST_WINDOW` | `1` (`true` / `yes` / `on`) でテストモード表示: `[TEST]` タイトル・バッジ、初期折りたたみ状態、破線枠、`colors.test` パレット、および Windows 通知 (Toast) の抑制 (WSL からも引き継ぎ) |
| `OPREASON_LOCK_WAIT` | ほかの呼び出しの承認待ちを待つ秒 (既定 90。Claude Code の Bash の既定の時間切れ 120 秒より短い) |
| `OPREASON_OP_EXE` | `op.exe` のパス (既定は `PATH` の `op.exe`) |
| `OPREASON_EXE` | WSL: `op-reason.exe` のパス (既定は `PATH` の `op-reason.exe`)。`launcher.ps1` はそのフォルダーから探します |
| `OPREASON_RUNNER` | WSL: `auto` (既定。`op-reason.exe` を起こし、それが呼び出しを始めなかったときだけ `launcher.ps1`)・`exe` (launcher を使わない)・`launcher` (exe を使わない) |
| `OPREASON_POWERSHELL` | WSL: launcher を起こす `powershell.exe` のコマンド (既定 `powershell.exe`) |
| `OP_SERVICE_ACCOUNT_TOKEN`、`OP_CONNECT_HOST` と `OP_CONNECT_TOKEN` | service account か Connect: `op` はデスクトップアプリなしで走り (ウィンドウも画面も無し)、token を受け取ります。デスクトップの呼び出しには渡しません |
| `HERDR_ENV`・`HERDR_WORKSPACE_ID`・`HERDR_PANE_ID` | [herdr](https://herdr.dev/) の中では、ウィンドウに workspace と pane を出します (任意) |
| `OPREASON_SSH_REASON` | [SSH の中継](#ssh-の鍵-中継) を通す ssh の呼び出しの理由 (Windows の client と、WSL の `op-reason-ssh`)。`pct:` で始まる値はパーセント符号化した UTF-8 として読みます ([hook](#コーディングエージェント-ssh-の呼び出しごとの理由) が理由を先へ渡す形) |
| `OPREASON_SSH_REASON_SOURCE` | その理由の出どころ: [hook](#コーディングエージェント-ssh-の呼び出しごとの理由) が tool の呼び出しの説明 (agy はコマンドの要約) から取ったときに `bash-description` か `powershell-description`・`agy-summary`。`OPREASON_SSH_REASON` を自分で書いたときは置きません |
| `OPREASON_HOOK_CONFIG` | hook の `hook.json` のパス ([コーディングエージェント: SSH の呼び出しごとの理由](#コーディングエージェント-ssh-の呼び出しごとの理由)) |
| `OPREASON_SSH_EXE` | WSL: `op-reason-ssh` が起こす `ssh.exe` (既定は `PATH` の `ssh.exe`) |
| `OPREASON_SSH_CALL` | WSL からの呼び出しの事実。`op-reason-ssh` が `ssh.exe` のコマンド行の先頭 (`-o#OPREASON_SSH_CALL=…`) に置いて中継に渡します。中継は、古い `op-reason-ssh` が置いたこの名前の変数も読みます。自分では置きません |

接頭辞が `OP_` でなく `OPREASON_` なのは、1Password CLI 自身が `OP_…` の変数を多く読むためです。

## SSH の鍵: 中継

`op-reason.exe --ssh-agent` は、1Password の SSH agent の前に立つ中継です。裏で動き続け、自分のパイプ
`\\.\pipe\op-reason-ssh-agent` で SSH agent の protocol を受け、どの依頼もそのまま 1Password の agent
(`\\.\pipe\openssh-ssh-agent`) へ渡します。決めるのを待つのは署名だけで、鍵の一覧などはすぐに通します。
設計: [docs/superpowers/specs/2026-11-17-ssh-relay-design.md](docs/superpowers/specs/2026-11-17-ssh-relay-design.md)。

なぜ: 1Password の SSH の確認の画面には、アプリと鍵しか出ず、呼び手・行き先・理由が出ません。端末で打った ssh なら、
アプリは端末のプログラムです (Windows からも WSL からも)。設定「新しいものごとに承認を求める」が「アプリケーションおよび
ターミナルセッション」なら、1 度の承認で、1Password がロックするまでそのターミナルセッションの後の署名がすべて通り、
「アプリケーション」ならその端末のプログラムの後の署名がすべて通ります。人が 1 度許可したあとは、同じ端末のエージェントが
画面なしで鍵を使えます。「リクエスト」にすると署名のたびに確認が出て、WSL の ansible (タスクとホストごとに新しい接続) では
1 回の実行で何十回も出ます。

### 2 つのモード

| モード | どこで決めるか | 1Password の設定 |
| --- | --- | --- |
| `per-call` (既定) | op-reason のウィンドウで、呼び出しごとに 1 回: **この呼び出しを許可**・**拒否**、端末で打った `ssh`・`git`・`scp`・`sftp`・`rsync`・`ansible` なら **このターミナルを 60 分許可** も。Windows の Claude Code の PowerShell は ssh ごとに 1 回: **この ssh を許可**・**この呼び出しを許可**・**拒否**。1Password は、ロックするまでに中継を 1 回承認するだけ | 「アプリケーションおよびターミナルセッション」(勧める)。「アプリケーション」でも動くが、中継と同じ端末のプログラムから 1Password に直につなぐ client を、1Password が確認しなくなる ([止められないもの](#止められないもの)) |
| `show-only` | 署名のたびに 1Password の画面で。op-reason のウィンドウは、その横に誰が何のためにを出す | 「リクエスト」 |

**呼び出し** は、起点の process・鍵・理由の組です。起点は、Claude Code の tool の呼び出し・端末で打ったコマンド (`git push`・
`ansible-playbook`・`ssh`)・自分で ssh を起こすプログラムのどれかで、WSL では `op-reason-ssh` が Linux の側で見つけます。
起動役 (Explorer のスタートメニュー・タスクバー・ショートカット、サービス・タスク スケジューラ、Linux の systemd) が直に起こした
client は、それ自身が起点です。エージェントに自分でつなぐアプリ (Electron のアプリなど) や、ショートカットの先の `ssh.exe` がそれで、
答えはそのアプリが終わると消え、同じ起動役が起こしたほかのアプリには効きません ([設計](docs/superpowers/specs/2026-12-10-launcher-client-root-design.md))。
許可した呼び出しの後の署名はウィンドウなしで通り、左上のトーストに出ます ([ウィンドウ・トースト・通知](#ウィンドウトースト通知)。ansible の fork は
1 つの答えを待ちます)。拒否した呼び出しの後の署名はすぐに断ります。答えは、起点の process が終わるか (WSL の起点は時間切れだけ)、60 分たつか (`--time-limit`)、中継が止まるか、
設定から忘れるまで ([覚えている答え](#覚えている答え)) 効き、メモリーにだけ置きます。ターミナルの答えが効くのは、その shell で後から打った ssh の仲間のコマンドで、動き続けるプログラム
(端末のプログラム・ほかの AI エージェントのコマンドラインの道具) には効きません。リモートのホストから転送で戻ってきた依頼
(`ssh -A`) は、1 つずつが別の呼び出しです。中継はそれを `session-bind@openssh.com` で見分けます。OpenSSH が送るのは 8.9 から
なので、それより古い `ssh.exe` では署名のたびに聞きます。

**Claude Code の PowerShell は ssh ごとに聞きます**
([設計](docs/superpowers/specs/2026-11-27-relay-process-tree-design.md))。スクリプトがコマンドラインに無いので、
呼び出しがほかに何を動かすかをウィンドウに出せないためです。**この ssh を許可** (最初のボタン) は、その ssh の process が終わるまで効きます。
同じ呼び出しのほかの ssh は、それぞれのウィンドウで聞きます。**この呼び出しを許可** は上のとおり呼び出しに効き、**拒否** は
呼び出しを断ります。

ウィンドウは一番上に理由を出し (無ければ同じ所に「理由なし」)、誰が呼んだかをチップで (Claude Code・人・プログラム。WSL からなら
あわせてディストリビューションと herdr の workspace と pane。repository・branch・ディレクトリ)、続けて **プロセスの木** を
出します。呼び手から ssh の process までを、親を上に、それぞれ PID とともに並べたものです。木は Claude Code (または
あなたの shell、プログラム) から、呼び出しの起点 (**起点** の印) と間の process (4 つを超えると、先頭の 1 つと末尾の 2 つの
ほかを 1 段にまとめる) を通って
ssh の process まで続きます。コマンドの等幅の枠は、その字を出す process の段に付きます:

- 起点のコマンドは起点の段の下 (`git push origin fix/login`。shell と Claude Code の Bash の包みは、形がきっちり合うときだけ
  外し、起点の行の残りを枠の下に小さく添える)。ssh のコマンドは ssh の process の段の下に小さく
- Windows の Claude Code の PowerShell は、スクリプトがコマンドラインに無いので、ssh のコマンドの枠を ssh の process の段の
  下に出し、起点の段に「Claude Code の PowerShell」と添える
- WSL の呼び出しは、`op-reason-ssh` が渡すもの (呼び手と起点)、続けて「… WSL の中は見えない」、そして `ssh.exe`

**ウィンドウが切ったコマンドは、全体の字数を出し、全文で開けます**
([設計](docs/superpowers/specs/2026-12-06-relay-full-command-design.md))。枠は起点の行を 200 字まで (包みの中のコマンドは
記録の先頭 1000 字から) 出し、ssh のコマンドの行は 300 字まで、画面が低いときは枠を収まる行で切ります。一部だけを出した行の
下には、その行の全体の字数 (「全 1,234 字」) と **全文を表示** ボタンを並べます。ボタンを押すと、承認のウィンドウの左に
別のウィンドウが開いて、その行を全文で出します: 読み取り専用で、折り返してスクロールでき、選んでコピーできます (Ctrl+C。
Ctrl+A ですべて選択)。起点の行は、包みの中のコマンドを先に、続けて行の全体を出します。このウィンドウはフォーカスを取らずに
開き (中をクリックすると前面に出ます)、承認のウィンドウとそのボタンをそのままにし、答えたとき・承認のウィンドウが閉じたとき・
Esc で閉じます。閉じた直後は、承認のウィンドウのボタンが一瞬押下を受けません。ボタンを出すのは聞くウィンドウだけで、1Password が
確認している間 (答えた後・表示だけのモード) は、行に字数だけを出します。中継は、どの行もほかと同じ伏せ字をかけたまま
32,000 字まで持ちます。WSL の起点の行は、`ssh.exe` のコマンド行に収まる限り `op-reason-ssh` が全文で送ります (短い ssh の
コマンドで約 23,900 字。古い `op-reason-ssh` は先頭 1000 字までしか送らず、行には「1,000 字より長い」と出ます)。

聞くウィンドウでは、木の上の囲みで、ボタンごとに許可が効く範囲を示します: **この呼び出し** (起点から下)、端末で打ったコマンドなら
**このターミナル** (shell から下)。PowerShell なら **この ssh** と **この呼び出し**。塗りのボタンの囲みは実線、枠だけのボタンの
囲みは点線です。木の下に、署名の用途 (どのユーザーとしてのログインか、`git` のような SSHSIG の namespace か)・行き先と
そのホストの鍵・1Password での鍵の名前を出します。帯で答えを待つ残り秒を、その横に許可がいつまで効くか (「許可は、この
git push が終わるまで効きます (長くても 60 分)」。PowerShell なら「許可は、選んだ枠 (この ssh か、この呼び出し) が終わるまで
効きます」) を出し、許可すると 1Password の画面が出ること (ふつうは画面の中央、出ないときは
トレイから) を帯で示します。答えるのはクリック
(ボタンの上で押して離す) だけです。ウィンドウはフォーカスを取らずに出て、既定のボタンもないので、ほかで打ったキーがウィンドウに答えることは
ありません。**許可するボタンを押すと、ウィンドウは前面に出ます。** 1Password が答えるまで
(「SSH の鍵: 1Password が確認しています」) 前面にいて、1Password が確認の画面をすぐ出せるようにします
([わけ](#起こし方))。答えが出たら、押す前に前面にいたウィンドウへ前面を返します (その間にほかのウィンドウが前面を取っていれば返しません)。
前面のウィンドウが中継を起こしたプログラム (端末のプログラム。1Password からはそれがもう前面に見えています) のものなら、ウィンドウは
後ろのままです。**拒否** では前面に出ません。60 秒答えが無ければ、その署名を断り、何も覚えません。

押した後、ウィンドウは 1Password の画面が出るかを見張ります
([設計](docs/superpowers/specs/2026-11-26-prompt-guide-design.md))。1Password のウィンドウが出たら (前面に、または新しく)、
「1Password の画面で承認してください」と、問いの略図を出します。2 秒たっても出なければ (1Password は依頼を裏のものと見ると、
確認の画面をアイコンの後ろに伏せます。ロック中に一度起きました)、ウィンドウが光り、1Password が依頼を閉じるまでの残り秒 (約 60 秒)
を数え、通知領域の横の小さなウィンドウがトレイを指します: 1Password のアイコン (隠れていれば ^ の中) →「**SSHリクエストを待機中**」。
この小さなウィンドウはクリックを下へ通し、フォーカスを取らず、画面が出るか依頼が終われば消えます。署名の記録には、中継が見たこと
(`prompt`: ウィンドウが前面に出たか、画面や案内がいつ出たか) が残ります。

> **per-call では決まりが変わります。** op-reason のほかの所では、決めるのは 1Password の画面で、op-reason のウィンドウは事実を
> 見せるだけです。per-call では op-reason のウィンドウで決めます。1Password には呼び出しの区別が付かず、署名ごとに聞かせるのは
> 使えないためです。show-only は前の決まりのままです。

### ウィンドウ・トースト・通知

op-reason が画面に出すものは 4 つで、それぞれの場所に出ます
([設計](docs/superpowers/specs/2026-11-18-pass-toasts-design.md))。

| もの | 場所 | 消えるとき |
| --- | --- | --- |
| op-reason のウィンドウ: 聞く (per-call)、または 1Password が確認している間に誰が・なぜを出す | 前面のウィンドウのある画面の右上 | 依頼に答えが出たとき |
| トースト: ウィンドウを出さずに通った署名 (per-call) | その画面の左上 | その呼び出しの最後の署名から 4 秒後 |
| トレイを指す小さなウィンドウ: 許可から 2 秒たっても 1Password の画面が出ない | タスクバーの通知領域の横 | 画面が出たか、依頼が終わったとき |
| ウィンドウに付く Windows の通知 | 右下 (Windows の通知) | ウィンドウと一緒に。ウィンドウが答えを待ったまま時間切れになったときは残る |

- **トースト**: 前の答え (**この呼び出しを許可**・**この ssh を許可**・**このターミナルを 60 分許可**) で通った署名は、op-reason のウィンドウと同じ色
  (Windows のアプリのモードの暗い・明るい) のカードを 4 秒出して薄れて消えます。中身は `通過 · <呼び手>`、ssh のコマンドと接続先、通った訳 (この呼び出しの許可・この ssh の許可・ターミナルの許可) と
  理由です。同じ呼び出しの署名は 1 枚にまとめ、数 (×N) と最後の接続先を出して 4 秒を数え直します。ほかの呼び出しは
  1 枚ずつ一番上に入り、同時に 3 枚までです。4 枚目が来たら一番古いものをすぐ消し、消したカードはその最後の署名から
  4 秒まで 3 枚目の下の `+N` が数えます。カードは後ろの字がうっすら透ける濃さ 90% で出します。トーストはフォーカスを
  取らず、クリックを下のウィンドウへ通し、音を鳴らさず、通知センターにも入りません。Windows のアニメーション効果を切っていれば、
  ずれたり薄れたりせずに出て消えます。
- **ウィンドウ**は、作業している画面 (前面のウィンドウのある画面。前面のウィンドウが無ければ主画面) に出て、出た後は動きません。`op` の呼び出しの
  ウィンドウも、`op-reason.exe` が出すものは同じです。PowerShell の launcher のウィンドウは主画面の右上のままで、その通知も残ります。
  どのウィンドウもフォーカスを取らずに出ます。前面に出るのは中継のウィンドウだけで、許可を押した後、1Password が答えるまでです。
- **通知**はウィンドウと一緒に消えるので、通知センターに溜まりません。per-call のウィンドウが時間切れで閉じたときは、答えなかった依頼の
  印として残ります。1 回だけの知らせ (1Password が確認しなかった・1Password が答えなかった・中継に親の process が無い) は
  残ります。

![アニメーション。Windows の画面で、ウィンドウを出さずに通った署名は、左上に op-reason のウィンドウと同じ暗い色の小さなカード (トースト) を後ろの字がうっすら透ける濃さ 90% で出す: 通過 · 人、ssh のコマンドと接続先、ターミナルの許可 · 理由なし。4 秒で薄れて消える。ansible の 1 回の実行は同じ呼び出しで 8 回署名し、1 枚のカードが数 (×2 … ×8) と最後のホストを出し、署名のたびに光る。ほかの 3 つの呼び出しはそれぞれ一番上にカードを入れてほかを下へずらし、4 枚目と 5 枚目は一番古いものをすぐ消す。消したカードは、その最後の署名から 4 秒まで 3 枚目の下の +N が数える (+1、+2)。どのカードも最後の署名から 4 秒で薄れて消える。最後に、新しい呼び出しが右上の op-reason のウィンドウで聞き (Claude Code から ssh.exe までのプロセスの木を出し、起点の段に起点のコマンドの枠と「この呼び出し」の囲みを付け、答えを待つ残り秒が減っていく)、右下に Windows の通知が出て、その間に左上には別のトーストが出る。この呼び出しを許可 を押すとウィンドウと通知が一緒に消え、その呼び出しの続きの署名は左上の 1 枚のトースト (×3) に出る。](docs/images/readme-6-relay-screens.ja.svg)

🌐 [HTML 版: SSH の中継のウィンドウ・トースト・通知](docs/html/relay-screens.html#ja)

### 起こし方

```powershell
op-reason.exe --ssh-agent                      # per-call。Ctrl+C かログオフまで動く
op-reason.exe --ssh-agent --mode show-only
op-reason.exe --ssh-agent --status             # パイプで中継が答えれば 0 (とその process id)
```

- **ログオンのときにタスク スケジューラーのタスクから起こしてください** (隠して、1 分ごとに繰り返す trigger も付ける)。
  タスクの「失敗したら起こし直す」では、止まった中継は起き直りませんでした。`op-reason --settings set relay.autostart on`
  がこの形のタスク (op-reason 自身のもの) を作って中継を起こします ([設定](#設定))。以下はその形です。タスクが既に実行中の場合の規則は
  **新しいインスタンスを開始しない** (既定。`-MultipleInstances IgnoreNew`) のままにします:「既存のインスタンスの停止」では
  中継が 1 分ごとに止められて起こし直され、中継が動いている間に起こした 2 つ目はすぐに終了コード 1 で終わって、タスクは
  それを最後の結果に出します。Windows 11 24H2 以降 (と Windows Server 2025) では、タスクが起こした中継はコンソールウィンドウを
  出しません: `op-reason.exe` は、受け継ぐコンソール (端末のもの) が無ければコンソールを作らないよう Windows に求めます。
  それより前の Windows は中継にコンソールを作り、中継がそれを手放すまで一瞬だけ見えます。
- **1Password が確認の画面を出すのは、求めたアプリが前面に見えている間だけです。** そうでないと、画面をタスクバーの右の
  アイコンに伏せ (アイコンに点が付き、メニューに **SSHリクエストを待機中** が出ます)、約 60 秒で依頼を閉じます。そのアプリは、
  端末のプログラムで起こした中継なら端末のプログラム、タスクから起こした中継 (親の process が終わった中継も) なら中継そのもの
  (op-reason) です。そのため per-call では、許可を押したときに op-reason のウィンドウが前面に出て、1Password の画面がすぐ出ます
  (名前は op-reason。1Password は、ロックするまでに中継の 1 回の起動ごとに 1 回承認します)。show-only のときと、前の答えで
  通した依頼に 1Password が確認するとき (ロックの解除など) は、だれも押していないので、アイコンから開きます。op-reason のウィンドウ
  「1Password が確認しています」の最後の行にもそう出ます ([設計](docs/superpowers/specs/2026-11-22-front-after-allow-design.md))。
  中継は、親が無いとき・終わったときに toast と記録でそう知らせます。
- 中継はログオン セッションに 1 つです。option: `--mode per-call|show-only`・`--pipe <名前>`・`--upstream <名前>`・
  `--time-limit <数>[s|m|h]` (既定 60m、24h まで)・`--answer-wait <数>[s|m]` (ウィンドウがクリックを待つ長さ。既定 60s、60m まで)。
  option が無ければ、中継はこれらの値を `settings.json` から取ります ([設定](#設定))。op-reason のタスクは
  `--task <タスクの名前>` も渡し、中継はそれを `relay.json` に書きます (`op-reason --settings` が自分の中継と分かるように)。
- ウィンドウを出している間、中継は op-reason の lock を持ちます。中継のウィンドウと 1Password の画面は、`op` の呼び出しのものと混ざらずに
  組で出ます。

### ssh を中継へ向ける

- **Windows**: Windows の OpenSSH なら `SSH_AUTH_SOCK` に `\\.\pipe\op-reason-ssh-agent` を置くか、`~/.ssh/config` に
  `IdentityAgent \\\\.\pipe\op-reason-ssh-agent` (OpenSSH は設定と `-o` の `\\` を `\` 1 つと読むので、先頭の 2 つを重ねます)。
  理由は `OPREASON_SSH_REASON` で渡します: `$env:OPREASON_SSH_REASON = "ログインの修正を push する"; git push`。
  Git for Windows は自前の ssh を使い、それはパイプに届きません: `GIT_SSH` (か `core.sshCommand`) を Windows の OpenSSH の
  `ssh.exe` (`C:\Windows\System32\OpenSSH\ssh.exe` や `C:\Program Files\OpenSSH\ssh.exe`) にします。
- **WSL**: `ssh.exe` の代わりに `op-reason-ssh` (その名前の WSL の実行ファイル) を打ちます。たとえば
  `GIT_SSH_COMMAND=op-reason-ssh`、ansible なら `ansible_ssh_executable=op-reason-ssh`。理由は `OPREASON_SSH_REASON` です。
  `op-reason-ssh` は Linux の側で呼び出しの起点を見つけ、`op` と同じように呼び手 (Claude Code・herdr・repository) を集め、
  ディストリビューションと理由とあわせて `ssh.exe` の最初の引数 `-o#OPREASON_SSH_CALL=<base64>` として中継に渡します。
  OpenSSH はこれを注釈として読み飛ばし、中継はコマンドを見せる・記録する前に外します。その後ろに引数をそのまま続け、
  stdin・stdout・stderr もそのままに `ssh.exe` を起こします (`ssh.exe` は Windows の `~/.ssh/config` を読むので、上の
  `IdentityAgent` の行は WSL にも効きます)。`ssh.exe` の環境には op-reason のものを何も置きません。`SendEnv` が `*` のような
  pattern だと、環境の変数は接続先へ送られるためです (`WSLENV` からも `OPREASON_…` を外します)。事実を集められない・コマンド行に
  収まらないときも `ssh.exe` は起こします (そのとき中継は署名ごとに聞きます)。`op-reason-ssh` と `op-reason.exe` は同じ版に
  してください。古い中継は事実を環境からしか読まず、引数を ssh のコマンドの中に見せます。

### コーディングエージェント: SSH の呼び出しごとの理由

エージェントは自分から `OPREASON_SSH_REASON` をほとんど付けません。奥で ssh を打つコマンド (script・`make deploy`) では、
理由が要ると気づく手がかりもありません。`op-reason --hook <エージェント>` は、コーディングエージェントがシェルのコマンドを
打つ前に呼ぶ hook で、呼び出しごとに理由を渡します ([設計](docs/superpowers/specs/2026-12-06-ssh-reason-hook-design.md) (英語)):

| `--hook` | エージェント | 説明を理由にする | 見える ssh には理由を求める | 別のマシンへのコマンド |
| --- | --- | --- | --- | --- |
| `claude` | Claude Code (Bash と PowerShell の tool) | tool の呼び出しの説明 | する | する |
| `codex` | Codex CLI (0.131 以降) | しない (呼び出しに説明が無い) | する | する (エージェントが書いた理由) |
| `agy` | Antigravity CLI (`run_command`) | コマンドの要約 (`toolSummary`。数語) | する | する |

- **説明を理由にする。** `OPREASON_SSH_REASON` に触れないコマンドには、tool の呼び出しの説明 (エージェントがコマンドについて
  書いた description) を理由として前に付けます:
  `export OPREASON_SSH_REASON='<説明>' OPREASON_SSH_REASON_SOURCE=bash-description; <コマンド>` (PowerShell なら
  `$env:OPREASON_SSH_REASON = '<説明>'; $env:OPREASON_SSH_REASON_SOURCE = 'powershell-description'; <コマンド>`)。
  環境変数は子へ引き継がれるので、git・ansible・script の奥の ssh にも届きます。中継のウィンドウはその理由の見出しを
  「理由 (Bash の説明から)」にし、記録には `reason_source` が付き、`op-reason --log` は理由の頭に「(説明から)」を付けます。
  agy からの理由は、出どころが `agy-summary`、見出しが「理由 (Antigravity のコマンドの要約から)」、印が「(要約から)」です。
  理由として渡した理由の見出しは「理由」のままです。
- **見える ssh には理由を求める。** 署名すると分かるコマンド (`ssh`・`scp`・`sftp`・ホストへの `rsync`・`git push`・`pull`・
  `fetch`・`clone`・`ls-remote`・`remote update`・`submodule update`・`ansible`・`ansible-playbook`・`op-reason-ssh`。
  `env`・`sudo`・`timeout`・`xargs`・`nix develop --command`・`bash -c '…'` などの奥も) に `OPREASON_SSH_REASON` が無ければ
  止め、理由 (何のために・どこへ) を付けて打ち直すようエージェントに返し、`op-reason --skill` を案内します。引用符の中・
  here document・コメント・引数 (`grep ssh ~/.ssh/config`) の `ssh` では止めません。hook から見えないもの (script の中の ssh
  など) には説明が付きます。
- **SSH に出ない git は止めない。** git のコマンドは、hook が git 自身で設定 (呼び出しの `cwd`・`-C`・前の `cd` の先の
  repository の remote と、`url.<base>.insteadOf`・`pushInsteadOf`。設定ファイル・`-c`・環境変数 `GIT_CONFIG_*` を含む) を
  読み、書き換えた後の URL がどれも SSH でない (`https://` など) と分かったときは理由なしで通します (説明は付きます)。
  remote を指さないコマンドは全部の remote を、submodule のある repository は submodule の URL も見ます。読めない・分からない
  とき (repository の外・変数の remote・`sudo` などの包みの奥・`bash -c` の中・コマンドが設定や `GIT_CONFIG_*`・`HOME` を
  変える) は、今までどおり理由を求めます。
- **別のマシンへのコマンド。** 別のマシンでコマンドを打つ道具 (hc の `hc exec --on <マシン> -- <コマンド>` など) は、
  向こうでその道具のサービスの子としてコマンドを起こすので、こちらで置いた環境変数は届きません。その道具を `hook.json`
  (下) に書くと、hook がその道具の受け取り方で、理由と出どころをコマンドラインに足します。理由はパーセント符号化
  (`pct:Deploy%20the%20site`) で、どの shell にも文字としか読まれない字だけで渡し、向こうの `op-reason-ssh` と中継が戻します
  (向こうにもこの版以降の op-reason が要ります)。コマンドの中で渡した理由は、引用符で囲んだ文字列なら先へ渡り、変数で作った
  理由は渡りません。
- **認証情報コマンドへの理由自動注入 (`op-reason-cred`)。** `aws`・`gcloud`・`terraform`・`tofu`・`terragrunt`・
  `op-reason-cred` (および `hook.json` の `cred-commands` に足したプログラム。包み・`-c` 文字列・`forward` の道具の
  奥も) を動かすコマンドに `OPREASON_CRED_REASON` が無く、tool の呼び出しに説明や要約があるとき (Claude Code・agy)、
  コマンドの頭に `export OPREASON_CRED_REASON='pct:<パーセント符号化>' OPREASON_CRED_REASON_SOURCE=<出どころ>;`
  (PowerShell なら `$env:OPREASON_CRED_REASON = 'pct:<パーセント符号化>'; $env:OPREASON_CRED_REASON_SOURCE = '<出どころ>';`)
  を足し、`forward` の道具にも同じ値を渡します。**認証情報コマンドを止める (deny) ことはありません** (`op-reason-cred`
  未導入の環境や、説明を持たない Codex でも既存コマンドを壊しません)。`hook.json` の `"cred-reason": false` で切れます。
- **Windows では 1Password CLI を直に起こさせない。** Windows の `op` は 1Password CLI そのもので、直に起こすと、
  ウィンドウも理由も無い 1Password の承認だけが出ます。それを起こすコマンド (`op`・`op.exe`・そのフルパス。包みの奥・
  `bash -c '…'`・`pwsh -Command …` の中も) は止め、同じ呼び出しを `op-reason --reason "…" <op の引数>` で打つことと
  `op-reason --skill` を読むことを返します。`op` だけ・`op --version`・`op --help`・`op help …`・`op <コマンド> --help` は
  1Password に何も聞かないので通します。`op-reason …`、op に触れるだけの語 (`grep 'op item get' docs`・`Get-Command op`)、
  変数でできた program (`& $op …`)、`wsl.exe … op …` (WSL の `op` は op-reason)、`forward` の道具のコマンド (別のマシンで
  動く) も通します。`op` が op-reason の WSL と Linux では止めません。`hook.json` の `"deny-op": false` で切れます。

Claude Code では、hook を設定 (`~/.claude/settings.json`) に登録します。shell がコマンドを読まないように exec の形にします:

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash|PowerShell",
        "hooks": [{ "type": "command", "command": "op-reason", "args": ["--hook", "claude"], "timeout": 10 }]
      }
    ]
  }
}
```

Windows ではコマンドを `op-reason.exe` にし (`PATH` に無ければフルパス)、Git Bash の無い Windows で hook が落ちても呼び出しを
止めないよう `"onFailure": "continue"` を足します。

Codex では `~/.codex/hooks.json` (`%USERPROFILE%\.codex\hooks.json`) に書きます。Codex は `/hooks` で信頼した hook だけを
動かします:

```json
{
  "hooks": {
    "PreToolUse": [
      { "matcher": "Bash", "hooks": [{ "type": "command", "command": "op-reason --hook codex", "timeout": 10 }] }
    ]
  }
}
```

agy では `~/.gemini/config/hooks.json` (または信頼した workspace の `.agents/hooks.json`) に書きます。一番上のキーが hook の
名前です:

```json
{
  "op-reason": {
    "PreToolUse": [
      { "matcher": "run_command", "hooks": [{ "type": "command", "command": "op-reason --hook agy", "timeout": 10 }] }
    ]
  }
}
```

Codex と agy はコマンドを文字列で読みます。Windows で op-reason.exe が `PATH` に無ければ、それぞれのシェルが読める形で
フルパスを書きます (Windows ではコマンドが PowerShell で動くので、前に付ける語は `$env:` の形になります):

- Codex は PowerShell で読む: `"commandWindows": "& 'C:\\path\\to\\op-reason.exe' --hook codex"`
- agy は `cmd /c` で読む: `"command": "\"C:\\path\\to\\op-reason.exe\" --hook agy"`

`hook.json` は無くてもかまいません: WSL は `${XDG_CONFIG_HOME:-~/.config}/op-reason/hook.json`、Windows は
`%LOCALAPPDATA%\op-reason\hook.json`、または `OPREASON_HOOK_CONFIG` のパスです。op-reason は呼び出しのたびに読み、書きは
しません。

```json
{
  "describe": true,
  "require": true,
  "ssh-commands": ["deploy-ssh"],
  "forward": [
    { "command": ["hc", "exec"], "env": ["--env", "{name}={value}"] },
    { "command": ["hc", "run"], "env": ["--env", "{name}={value}"] }
  ]
}
```

| キー | 既定 | 意味 |
| --- | --- | --- |
| `describe` | `true` | 説明から理由を埋める |
| `require` | `true` | 見える ssh に理由が無ければ止める |
| `deny-op` | `true` | Windows で、1Password CLI (`op`・`op.exe`) を直に起こすコマンドを止める |
| `cred-reason` | `true` | 認証情報コマンドに `OPREASON_CRED_REASON` (`pct:` パーセント符号化) と `OPREASON_CRED_REASON_SOURCE` を自動注入する (deny はしない) |
| `cred-commands` | `[]` | 認証情報コマンドとして扱うプログラムを足す (`aws`・`gcloud`・`terraform`・`tofu`・`terragrunt`・`op-reason-cred` に追加) |
| `ssh-commands` | `[]` | ssh として数えるプログラムを足す (自作の ssh の包みなど) |
| `forward` | `[]` | 別のマシンでコマンドを打つ道具。`command`: そのコマンドの始まりの語 (プログラム、続けてそのまま続く語)。`env`: 環境変数 1 つごとに足す引数 (`{name}` と `{value}` を置き換える。字は英数字と `_ = : . / + - %` だけ)。hook は `command` の語の直後に足します。`--` より後ろの語は向こうで打つコマンドで、見える ssh かどうかもそこで見ます |

この例では、説明「Deploy the site」の `hc exec --on m -- make deploy` は前に付けた語の後ろで
`hc exec --env OPREASON_SSH_REASON=pct:Deploy%20the%20site --env OPREASON_SSH_REASON_SOURCE=bash-description --on m -- make deploy`
として、`OPREASON_SSH_REASON='deploy the fix to web1' hc exec --on m -- git push` は
`OPREASON_SSH_REASON='deploy the fix to web1' hc exec --env OPREASON_SSH_REASON=pct:deploy%20the%20fix%20to%20web1 --on m -- git push`
として動きます。

- **呼び出しを許可することはありません。** Claude Code には、許可の判断を付けずに書き換えたコマンドだけを返します。Codex と
  agy は `allow` を付けた書き換えしか受けませんが、この `allow` はどちらでも許可になりません (agy の許可は `auto_approve` で、
  hook は返しません)。エージェントの許可の規則とモードは、前に付けた語を含めて、エージェントが書いたコマンドと同じように
  効きます。書き換えたコマンドで、元のコマンドなら出なかった確認が出るようなら、説明から埋める部分を止めます
  (`"describe": false`)。
- Claude Code の許可のモードが `plan` と `dontAsk` のときは何もしません (書き換えたものを人が許可できないため)。Codex と
  agy はこのモードを送ってきません。
- 呼び出しの下で自分で `OPREASON_SSH_REASON` を置くプログラムは、`OPREASON_SSH_REASON_SOURCE` も置くか消してください。
  そうしないと、その理由が説明として出ます。
- Windows のコマンドから `wsl.exe` で Linux のコマンドを打つときは、環境変数は WSL に渡りません (`WSLENV` が要ります)。
  ほかのエージェント (Gemini CLI など) は対象外です (hook の入力の形が違う)。環境変数は同じものが使えます。Codex で
  動いているセッションへ打ち込んだものは、hook を通りません。
- 同じ tool の呼び出しを書き換えるほかの hook とは一緒に使わないでください。どちらの書き換えが効くかを、どのエージェントも
  はっきり決めていません。

### 記録

署名は 1 つずつ `%LOCALAPPDATA%\op-reason\ssh-log.jsonl` に残ります (4 MiB で回し、古いものを 2 つ残す)。署名した中身と
署名そのものは残しません。`op-reason.exe --log` は、`op` の呼び出しの間に 1 行ずつ並べます:

```text
時刻      結果      秒   呼び手           理由                      コマンド
09:00:12  SSH 許可  2.5  Claude デプロイ …  ログインの修正を push する  ssh.exe git@github.com "git-receive-pack 'me/r.git'"
09:00:13  SSH 通過  0.1  Claude デプロイ …  ログインの修正を push する  ssh.exe git@github.com "git-receive-pack 'me/r.git'"
```

前の答えで通った署名と断った署名の記録は、その答えの記録 (`decision`) を指し、答えの種類 (`by`: `allow`・`allow-ssh`・`allow-terminal`・
`deny`) を書きます。その答えか、押した答えが 1 つの ssh かターミナルに効くものなら、行の結果の後ろに「(この ssh)」か
「(ターミナル)」が付きます。hook が tool の呼び出しの説明から取った理由には `reason_source` が付き、行の理由の頭に
「(説明から)」が付きます。設定から忘れた答えは `ssh-forget` の記録になります (「SSH の答えを忘れた (deny)」。押下の記録は
`decision`、誰が忘れたかは `from`・`caller`・`by`)。

ウィンドウと記録は、コマンド行を `op` の呼び出しと同じ規則で伏せます (`--session`・`--secret-key` の値と `name=value` の値)。
引数が抱えるコマンド行 (`bash -c "…"`・`eval '…'`・遠隔のコマンド) の中も、シェルが分けるとおりに語ごとに伏せ、引用が閉じない
行は、値になりうる最初の語から末尾まで伏せます。前の規則 (空白で区切った片ごと) で伏せていたものは、今も伏せます。この規則の外の値 (`--password abc` や素の引数の token) は見えるので、秘密を
コマンド行に書かないでください。

### 止められないもの

- 自分のアカウントのプログラムが、中継をくぐろうとすること: `op-reason-ssh` が渡す事実を偽る・許可した起点の下で動く・クリックを
  送る。`op` と同じく、op-reason が見せるのは事実で、証明ではありません。
- **Windows の `SendEnv`。** 自分で起こした Windows の `ssh.exe` は、ssh の設定の `SendEnv` が名指す変数を接続先へ送ります。
  `*` のような pattern なら `OPREASON_SSH_REASON` も送ります。その `ssh.exe` は op-reason が起こすものではないので、`SendEnv` には
  変数を 1 つずつ書いてください (WSL からは、`op-reason-ssh` が op-reason の変数を `ssh.exe` に渡しません)。
- 1Password のパイプに直につなぐ client。1Password が確認するのは、ロックしてからまだ承認していないアプリ
  (「アプリケーションおよびターミナルセッション」なら、アプリとターミナルセッションの組) からの依頼で、1Password がアプリと
  見るのは client ではなく、それを動かしている端末のプログラムです。そのため「アプリケーション」では、中継を承認したあと、
  中継と同じ端末のプログラムから直につなぐ client は確認なしに通ります。「アプリケーションおよびターミナルセッション」なら、
  別のターミナルセッションの client には確認が出ます。**op-reason のウィンドウが出ていない 1Password の SSH の確認が、その印です。**
- ほかの AI エージェントのコマンドラインの道具は、人 (端末で打った) かプログラムとして見えます。見分けるのは Claude Code の
  tool の呼び出しだけです。その依頼もクリックを待ち、ターミナルの答えは効きません。
- WSL からの呼び出しは、`ssh.exe` の親 (`wsl.exe`・`wslhost.exe`・`C:\Windows\System32\bash.exe`) で見分けます。
  ディストリビューション自身の起動プログラム (`ubuntu.exe` など) で始めた WSL では `ssh.exe` の親が別になることがあり、
  そのとき中継は Windows のプログラムとして扱います (手で確かめること: [docs/manual-verification.ja.md](docs/manual-verification.ja.md))。
- Smart App Control が `op-reason.exe` を止める所では、中継はありません (PowerShell の代わりもありません)。Git Bash の
  `ssh` (MSYS2) は Windows のパイプを使いません。`op-ssh-sign` による git の commit の署名は 1Password のアプリに直に話し
  (`op-ssh-sign-wsl.exe` で確かめた)、中継の外にあります。

## 設定

`op-reason --settings` は op-reason の設定を読み、変えます。op-reason が自分で読む値 (`%LOCALAPPDATA%\op-reason\settings.json`
に置く) と、Windows・タスク スケジューラー・Claude Code がほかの所から読むもの (中継のタスク・動いている中継・skill の
ファイル) です。どの設定にも同じ 3 つの操作があります: `get` が今の値を読み、`set` がそうし (打ち直しても何も変わりません)、
`check` が望む値と今の値を比べます。後ろに何も付けなければ、同じことをボタンでする
[設定ウィンドウ](#ウィンドウスタートメニューアイコン) を開きます。設計: [docs/superpowers/specs/2026-11-23-settings-design.md](docs/superpowers/specs/2026-11-23-settings-design.md) (英語)。

| 設定 | 値 (既定) | 置き場 |
| --- | --- | --- |
| `lang` | `en`・`ja`・`default` (`default`: `OPREASON_LANG`、無ければ英語) | `settings.json` |
| `sound` | `default`・内蔵プリセット 8 種 (`crystal-op`・`crystal-ask`・`marimba-op`・`marimba-ask`・`synth-op`・`synth-ask`・`minimal-op`・`minimal-ask`)・`.wav` の絶対パス・`off` (`default`: `OPREASON_SOUND`、無ければ `crystal-op`) | `settings.json`。op・SSH 中継のどちらのウィンドウにもすぐ効きます (左上の通過トーストは無音のまま) |
| `colors.<normal\|test>.preset` | `default`・`blue`・`amber`・`teal`・`purple`・`slate`・`test` (`default`: 通常は `blue`、テスト時は `test`) | `settings.json` |
| `colors.<normal\|test>.<dark\|light>.<role>` | `#RRGGBB` または `default` (11 ロール: `background`・`header_bg`・`surface`・`border`・`accent`・`text`・`secondary`・`code_bg`・`band_bg`・`caution`・`critical`) | `settings.json`。指定モード・外観のプリセット色を個別に上書きします |
| `relay.mode` | `per-call`・`show-only` (`per-call`) | `settings.json`。中継が起きるときに読み、中継の option が勝ちます |
| `relay.time-limit` | `<数>[s\|m\|h]`。数だけなら分。`24h` まで (`60m`) | `settings.json` |
| `relay.answer-wait` | `<数>[s\|m]`。数だけなら秒。`60m` まで (`60s`) | `settings.json` |
| `relay.autostart` | `on`・`off` (`off`) | op-reason のタスク `\op-reason-ssh-relay-<あなたの SID>` |
| `relay.running` | `on`・`off` | `\\.\pipe\op-reason-ssh-agent` で答える中継 |
| `relay.tray-icon` | `on`・`off` (`on`) | `settings.json`。通知領域の中継のアイコンがすぐに従います |
| `start-menu` | `on`・`off` (`off`) | スタートメニューのプログラムのフォルダ (`%APPDATA%\Microsoft\Windows\Start Menu\Programs`) の `op-reason.lnk` |
| `extension.cred` | `installed`・`not-installed` (読み取り専用) | 認証情報拡張 [`op-reason-cred`](https://github.com/pollenjp/op-reason-cred#readme) の導入状態 (`PATH` または `%LOCALAPPDATA%\Programs\op-reason-cred\op-reason-cred.exe`。導入済みなら `--version`、未導入なら導入 URL を案内) |
| `skill.windows` | `on`・`off` (`off`) | `%USERPROFILE%\.claude\skills\op-reason\SKILL.md` (Windows の Claude Code) |
| `skill.wsl.<distro>` | `on`・`off` (`off`) | その WSL の distro の `~/.claude/skills/op-reason/SKILL.md` |
| `skill.folder.<フォルダ>` | `on`・`off` (`off`) | `<フォルダ>\op-reason\SKILL.md` (ほかのエージェントやプロジェクト向け) |

```powershell
op-reason --settings list                          # すべての設定: 今の値・既定・置き場
op-reason --settings get relay.mode                # per-call
op-reason --settings set sound marimba-op          # 内蔵 8 音プリセット (または off、.wav の絶対パス) を選ぶ
op-reason --settings set colors.normal.preset=teal colors.normal.dark.accent=#4ea1ff
op-reason --settings set relay.autostart on        # op-reason のタスクを作って中継を起こす
op-reason --settings set relay.mode=show-only relay.time-limit=30m
op-reason --settings check relay.autostart=on relay.running=on --json
op-reason --settings check extension.cred=installed
op-reason --settings relay stop                    # relay start まで止まったまま (ログオンし直しても)
op-reason --settings set skill.windows on          # Claude Code が見つける所へ手引きを置く
op-reason --settings answers                       # SSH の中継が今覚えている答え
op-reason --settings answers forget 20261210T072351-25568-7   # 1 つ忘れる: その呼び出しの次の求めでもう一度尋ねる
```

- **終了コード**: `check` はどの値も望みどおりなら 0、違うものがあれば 1、読めないものがあれば (か打ち方の誤りなら) 2。
  `set` と `relay …` は、できなかったことがあれば 1 (行ごとにわけを出します)、打ち方の誤りなら 2 (何もしません)。
  `list`・`get`・`check` は `--json` で JSON を出します。`state` は符号 (`ok`・`relay-differs`・`task-differs`・`task-off`・
  `other-relay`・`old`・`foreign`・`link` など) で、事実は `detail` に入ります。
- **op-reason のタスク**の形は [起こし方](#起こし方) のとおりです: ログオンで中継を起こし、止まれば 1 分以内に起こし直し、
  あなたの権限で動き、隠してあります (タスク スケジューラーの **表示 → 隠しタスクの表示** で見えます)。中継は起きるときに
  `settings.json` からモードと時間を読みます。値が変わると `set` が op-reason の中継を起こし直します (1Password はもう一度
  尋ね、覚えた答えは忘れます)。**`relay stop`** はタスクを無効にして中継を止めます。`relay start` まで、ログオンし直しても
  止まったままです。止める・起こし直すときは先に op-reason の lock を取ります: 中継のウィンドウが開いている間や、呼び出しが
  1Password を待っている間は断り、1Password に渡った依頼には終わるまで 25 秒まで待ちます。
- ほかのタスクや端末が起こした中継は、出すだけで止めません。それが動いている間は、`set relay.autostart on` が op-reason の
  タスクを無効で作ります (それが止まってから `relay start`)。
- **skill** は `op-reason --skill` の写しに、front matter の後ろへ印 (`<!-- placed by op-reason <版>: … -->`) を付けた
  ものです。`set … on` が置き (古ければ更新し)、`off` が消します。印の無い `SKILL.md` には触らず、junction や symbolic link
  の先には書きません (home-manager が `~/.claude/skills` をそうしていることがあります)。WSL の distro へは `wsl.exe` で
  届きます (動いていない distro を名指しすると起こします。`list` は起こしません)。
- WSL の `op-reason --settings` は `op-reason.exe --settings` を起こします (WSL のパスで渡したフォルダは Windows のパスに
  して渡します)。PowerShell の入口では設定を変えられません。
- 変えたことはすべて、打った人とともにログに残ります (`op-reason --log`)。エージェントには、ユーザーに頼まれたときだけ
  設定を変えるよう伝えてあります。`op` と同じく、あなたのアカウントのプログラムは変えられてしまいます。

### 覚えている答え

呼び出しの起点が動き続けるとき (端末のプログラム・スタートメニューから起こして動き続けるアプリ (アプリ自身が起点))、誤って押した **拒否** は time limit
(60 分) の間ずっと効きます。中継が覚えている答えは、中継を起こし直さずに一覧し、忘れられます (起こし直すとすべての答えを
忘れ、1Password がもう一度尋ねます)
([設計](docs/superpowers/specs/2026-12-10-forget-answers-design.md) (英語)):

```powershell
op-reason --settings answers [--json]                  # 中継が今覚えている答え
op-reason --settings answers forget <id>… [--json]     # これらを忘れる (押下の記録の ID)
op-reason --settings answers forget --all [--json]     # すべて忘れる
```

- 答えごとに、答えとそれが効く範囲 (この呼び出し・この ssh・このターミナル)、呼び手 (起点の PID と、それを見つけた規則、
  続けて求めたプログラム)、鍵 (1Password の名前、無ければ fingerprint)、理由、答えた時刻と残りの分、押下の記録の ID
  (その `ssh-sign` の記録の `id`) を出します。
- 答えを忘れると、その呼び出しの次の求めで op-reason のウィンドウがもう一度出ます。「このターミナルを許可」は呼び出しと
  ターミナルの両方に効き、1 つとして並び、1 つとして忘れます。
- `--pipe <名前>` は `--pipe` で起こした中継を読みます。**終了コード**: 済めば 0 (一覧が空でも)。中継が動いていない・
  この op-reason より古い・覚えていない ID があったとき (ほかは忘れます) は 1。打ち方の誤りは 2。`--json` は中継の返事か、
  `{"v":1,"ok":false,"error":"not-running"}` (`old-relay`・`failed`) を出します。
- 設定は、2 本目の named pipe `\\.\pipe\op-reason-ssh-relay-ctl-<中継の PID>` で中継に届きます。エージェントのパイプと
  同じ守り (あなたのユーザーだけ・ネットワーク越しの client を断る) を持ちます。SSH はここにつながないので、エージェントを
  転送した先 (`ssh -A`) からは一覧も忘れることもできません。設定は、そのパイプの server がエージェントのパイプで答える中継で
  あることを確かめてから送ります。
- 忘れた答えは 1 つずつ `ssh-forget` の記録になります ([記録](#記録-1))。エージェントには、ユーザーに頼まれたときだけ答えを
  忘れ、拒否をくぐるためには忘れないよう伝えてあります。

### ウィンドウ・スタートメニュー・アイコン

後ろに何も付けない `op-reason --settings` と、`op-reason.exe` のダブルクリックは、設定ウィンドウを開いてすぐに戻ります
(ウィンドウはログオンごとに 1 つで、もう一度起こすと前に出ます)。ウィンドウは `lang` の言語で話し、言語を変えるとすぐに切り替わります:

- **言語と通知音**: 言語 (`lang`) と、承認ウィンドウが出たときの通知音 (`sound`) を選びます (`op` 呼び出し・バッチ・
  事前承認・SSH 中継のウィンドウが対象。Windows の通知トースト側は `<audio silent="true"/>` で無音化し、二重鳴りを防ぎます)。
  `既定 (crystal-op)`・内蔵 8 プリセット・`カスタム WAV ファイル…` (**参照…**)・`オフ (無音)` を選べ、**試聴** でその場で確認できます。
  欠損・不正なカスタム `.wav` は安全に無音にフォールバックし、`op-reason --settings check` で検知できます。

- **ウィンドウの色**: 対象モード (**通常** / **テスト**)・外観 (**ダーク** / **ライト**)・プリセット
  (`既定`・`青`・`アンバー`・`ティール`・`パープル`・`スレート`・`テスト`) を選び、11 ロールの個別色を色見本付きで
  `#RRGGBB` 入力または **色を選択…** (Windows のカラーピッカー) で上書き・リセットできます。
- **SSH の中継**: 中継が動いているか・その process・モード・誰が起こしたかを 1 行で出します。op-reason が手を出せない
  とき (ほかのタスクが起こした中継など) は **起こす**・**止める**・**起こし直す** が灰色になります。チェックボックスは
  `relay.autostart` と `relay.tray-icon` です。モードと時間は変えたときに書き、中継が次に起きるときに効きます:
  **適用** が問いの後に op-reason の中継をその値で起こし直します (1Password がもう一度尋ね、覚えた答えは忘れます)。
  最後の行は **覚えている答え** です: その数、答えごとに 1 行のドロップダウン (拒否が先頭に、薄い赤の地に赤い字で出て、
  続けてほかの答えが新しい順)、**忘れる** (選んだ行) と **すべて忘れる** (問いの後)。
- **AI エージェント向けの skill**: 置き場とその状態です。**置く・更新する**・**消す**・**確かめる**・**フォルダを足す…**。
  動いていない WSL の distro はウィンドウを開いたときには見に行きません。その行で操作すると、それで起こします。
- **拡張機能**: 認証情報拡張 [`op-reason-cred`](https://github.com/pollenjp/op-reason-cred#readme) の導入状態 (導入済み
  バージョンまたは未導入) を表示し、**導入ガイド…** ボタンで既定ブラウザに導入手順を開きます。
- **スタートメニューと記録**: `start-menu`・記録のフォルダ (**開く**)・リンクのために覚えたアカウント (**忘れる**)。
- どの操作もコマンドラインと同じ層を通り (`set`。`settings.json` に置く値は、中継を起こし直さずに書きます)、ウィンドウとは別の
  thread で動き、`from: window` として記録に残ります。

`set start-menu on` はスタートメニューに **op-reason** を出し、Windows の検索でウィンドウを見つけられるようにします:
`op-reason.lnk` がこの `op-reason.exe` を `--settings` 付きで起こします (Windows 11 24H2 より前は、コンソールが
タスクバーに一瞬だけ出ます)。exe を
動かしたら、`set start-menu on` がショートカットを作り直します。同じ名前でも op-reason のものでないショートカットには触りません。

中継は動いている間、通知領域に鍵のアイコンを出します (Windows 11 は新しいアイコンを `^` の中に入れます。タスクバーへ
ドラッグすると常に見えます)。クリックで設定ウィンドウが開きます。メニューは中継の行を出し、設定や記録のフォルダを開き、
op-reason の中継を起こし直し・止め (op-reason のタスクが起こしたのでない中継では灰色)、アイコンを隠します
(`relay.tray-icon off`)。メニューの操作は `op-reason.exe --settings …` を別の process で起こし、`from: tray` として記録に残ります。

## 知っておくこと

- **`signout --all` は CLI の session をすべて閉じます。** この呼び出しのものだけでなく、同じときにほかの端末のタブで手で
  打った `op` のものも閉じます。op-reason の呼び出しどうしは一度に 1 つなので、互いの session は閉じません (パイプで
  つないだ 2 つの呼び出しは、送り手が session に触らない形で扱います)。
- **一度に 1 つ。** ある呼び出しが承認を待つ間、次の呼び出しは `OPREASON_LOCK_WAIT` 秒まで待ち、超えたら 75 で終わります。
  `op … | op …` は動きます (受け手が、待つ前に送り手の出力を読み切ります)。
- **`op item create`・`op item edit` の stdin。** op は stdin が pipe かファイルなら、そこから項目のテンプレート (JSON) を
  読みます。WSL から起こした Windows の program には、端末や `/dev/null` も pipe として渡ります。そこで op-reason は、
  stdin が端末・`/dev/null`・空のとき `op.exe` に `NUL` を渡します (`/dev/null` はどの呼び出しでも `NUL`)。pipe で流した
  テンプレートはそのまま op に届きます。項目のメモを足すには
  `op --reason "…" item edit <項目の ID> --vault <vault> 'notesPlain=…' </dev/null >/dev/null`。0.9.0 までは op に
  pipe が渡り、`op item edit` が承認の後に `invalid JSON provided` で落ちました
  ([設計](docs/superpowers/specs/2026-12-04-op-stdin-design.md))。
- **Windows PowerShell 5.1 の BOM。** `powershell.exe` は、端末の入力のコードページが UTF-8 のとき、program へパイプで流す
  ものの頭に UTF-8 の BOM (EF BB BF) を付けます。`$OutputEncoding` によりません (`[Console]::InputEncoding` で決まります。
  PowerShell 7 は `$OutputEncoding` が `[Text.Encoding]::UTF8` でなければ付けません)。op は BOM 付きのテンプレートを
  `invalid JSON in piped input` で断ります。op-reason は `op item create`・`op item edit` のテンプレートの頭の BOM を落とし
  (Windows・WSL・PowerShell の入口のどれでも)、BOM だけのテンプレートは空と同じ (`NUL`) にします。ほかの呼び出しの stdin は
  そのままです。0.12.1 までは op に BOM が渡りました。その版では、テンプレートを BOM 無しの UTF-8 のファイルに書き、
  stdin を `NUL` にして `--template <ファイル>` で渡してください。`op-reason.cmd` を通すときは、op の最後の `-` を書かないで
  ください (Windows PowerShell の `-File` は素の `-` を入口に渡せません。op は `-` が無くてもパイプのテンプレートを読みます)。
- **長く動く `op run`。** lock とウィンドウは `op` が終わるまで残ります。server を `op run` で起こさず、値を解いたら `op` を終わらせて
  ください。
- **呼び出しを止める道具。** 承認の画面が出ている間に道具が `op-reason` を止めると (コマンドの時間切れなど)、ウィンドウが消えて
  画面だけが残ることがあります。拒否してください。許可してしまったら 1Password をロックしてください (承認は、終わった
  プロセスに付いたまま 1Password の 10 分の期限まで残ります)。`op-reason.exe` そのものが止められたときは、`op.exe` と
  その画面も一緒に終わります (Job Object)。WSL から止めたときにそれが `op-reason.exe` へどう届くかは、まだ手で確かめていま
  せん ([docs/manual-verification.ja.md](docs/manual-verification.ja.md))。
- **共有の承認。** op-reason は各呼び出しの前と後に、WSL から直に `op.exe whoami` を打ちます。通れば、同じ WSL セッションの
  後続の呼び出し (や親を共有するペイン) からそのまま使える承認がある (ウィンドウの出ていない画面を許可したか、道具が `op.exe` を
  直に打った) ので、sign out して記録し、通知を出します。
- **Windows の Ctrl+C**: `op-reason.exe` は `op` を止め、sign out し、`中断` と記録して 130 で終わります。PowerShell の入口
  では、Ctrl+C で止めた呼び出しは、PowerShell が入口の後始末を走らせれば `中断` (終了コード 130) として記録します。
  PowerShell のプロセス自身の終了コードは PowerShell が決めます。
- **Windows のパイプ**: Windows では op-reason どうしのパイプ (`op-reason … | op-reason …`) を見分けません。2 つ目の呼び出しは
  `OPREASON_LOCK_WAIT` が尽きるまで lock を待つことがあります。1 つ目の出力は変数に入れてください。
- WSL の見張りは Windows の lock の外で `op.exe signout --all` を打つので、共有の承認を見つけたときに、その時動いている
  Windows の呼び出しの session を閉じることがあります (まれ)。
- まだ確かめていないこと: `--all` の無い `op signout` が、1 つのプロセスの session だけを閉じるか。
- **承認の画面が出ている間のリンク**は、1Password のアプリで項目を開き、アプリが前に出ます。承認の画面もアプリのものです。
  アプリが 2 つをどう見せるかは、まだ手で確かめていません ([docs/manual-verification.ja.md](docs/manual-verification.ja.md))。

## 開発

```sh
nix develop path:./nix                       # Rust・pwsh・fish・jq・shellcheck・shfmt
cargo test --workspace                       # 単体テストと呼び出しの表
cargo build && bash tests/run-all.sh         # 偽の op-reason.exe・powershell.exe・op.exe での黒箱のテスト
go tool make-readme-svgs                     # README の動く図 (docs/images/*.svg、Go は mise.toml で版を固定)
go tool release-notes                        # CHANGELOG.md からのリリースノート生成と各ファイル間の版一致チェック
go test ./...                                # Go ツール群の単体テスト (README SVG・リリースノート・Windows zip)
# op-reason.exe は別の Cargo workspace: crates/op-reason-win で、Windows なら `cargo build -p fake-op -p fake-ssh` のあと
# `cargo test --workspace` (Linux では Windows に依らない部分だけ)
```

- README の動く図は `go tool make-readme-svgs` (`cmd/make-readme-svgs`、標準ライブラリだけの純 Go) で作ります。文言や配置を
  直すときは SVG ではなく Go のツールを直し、`go tool make-readme-svgs` を流して作り直してください。図の文は op-reason の文
  (ウィンドウ・断り・記録の表・中継のウィンドウとトースト) の写しです。CI が流す `--check` は、SVG がツールの出力と違うときと、
  写した文や時間が Rust のソースか中継のトーストの HTML 版 (`docs/html/relay-screens.html`) から消えたときに落ちます。
  図の中の 1Password の承認の画面は、1Password の文書に載っている画像に合わせて描いた再現で、実機の画面そのものではありません。
- 本物の 1Password で確かめる手順: [docs/manual-verification.ja.md](docs/manual-verification.ja.md)
- 設計: [docs/superpowers/specs/2026-11-15-op-reason-design.md](docs/superpowers/specs/2026-11-15-op-reason-design.md) (英語)。
  `op-reason.exe` は [docs/superpowers/specs/2026-11-15-windows-exe-design.md](docs/superpowers/specs/2026-11-15-windows-exe-design.md) (英語)、
  WSL からの呼び出しを exe に通す形は [docs/superpowers/specs/2026-11-15-wsl-through-exe-design.md](docs/superpowers/specs/2026-11-15-wsl-through-exe-design.md) (英語)、
  ウィンドウの表示の言語は [docs/superpowers/specs/2026-11-15-language-toggle-design.md](docs/superpowers/specs/2026-11-15-language-toggle-design.md) (英語)、
  SSH の中継は [docs/superpowers/specs/2026-11-17-ssh-relay-design.md](docs/superpowers/specs/2026-11-17-ssh-relay-design.md) (英語)、
  中継のトースト・ウィンドウの出る画面・通知は [docs/superpowers/specs/2026-11-18-pass-toasts-design.md](docs/superpowers/specs/2026-11-18-pass-toasts-design.md) (英語)、
  許可の後に前面に出る中継のウィンドウと、伏せた画面の待つ所は [docs/superpowers/specs/2026-11-22-front-after-allow-design.md](docs/superpowers/specs/2026-11-22-front-after-allow-design.md) (英語)、
  設定は [docs/superpowers/specs/2026-11-23-settings-design.md](docs/superpowers/specs/2026-11-23-settings-design.md) (英語)、
  文字を隠す字・コマンド行の中の値・ssh の呼び出しの事実の渡し方は
  [docs/superpowers/specs/2026-12-06-shown-text-and-ssh-facts-design.md](docs/superpowers/specs/2026-12-06-shown-text-and-ssh-facts-design.md) (英語)、
  Claude Code の hook は [docs/superpowers/specs/2026-12-06-ssh-reason-hook-design.md](docs/superpowers/specs/2026-12-06-ssh-reason-hook-design.md) (英語)、
  まとめて 1 回で承認する呼び出しは [docs/superpowers/specs/2026-12-06-batch-approval-design.md](docs/superpowers/specs/2026-12-06-batch-approval-design.md) (英語)、
  Windows MSI インストーラーは
  [docs/superpowers/specs/2026-12-07-windows-installer-design.md](docs/superpowers/specs/2026-12-07-windows-installer-design.md) (英語)、
  設定から一覧し忘れる中継の答えは
  [docs/superpowers/specs/2026-12-10-forget-answers-design.md](docs/superpowers/specs/2026-12-10-forget-answers-design.md) (英語)、
  対象の項目のリンクと 2 段階のメタデータ解決は
  [docs/superpowers/specs/2027-01-01-item-links-design.md](docs/superpowers/specs/2027-01-01-item-links-design.md) (英語)
- 版ごとに変わったこと: [CHANGELOG.md](CHANGELOG.md) (英語)
- どこに何があるか: [docs/README.md](docs/README.md)

## ライセンス

[Apache License, Version 2.0](LICENSE-APACHE) と [MIT license](LICENSE-MIT) のどちらかを選んで使えます。

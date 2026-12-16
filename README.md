# debcli 0.1.0

**日本語** | [English](README.en.md)

WSL・仮想マシン・Linuxカーネルを必要とせず、Windowsネイティブ環境でLinux互換のCLIコマンドを利用するためのツールです。

Rust製の単一マルチコールバイナリ（`debcli.exe`）が `ip`、`ss`、`ps`、`systemctl`、`apt` などを提供します。Microsoft Coreutils、Scoopの `sed` / `gawk` / `less` / `wget` / `bind`、Windows標準の `curl` は既存ツールをそのまま利用します。

## ドキュメント

- [コマンド仕様・Linuxとの互換性](COMPATIBILITY.md)
- [アーキテクチャ](ARCHITECTURE.md)
- [品質保証・テスト](QA.md)
- [変更履歴](CHANGELOG.md)
- [ライセンス（MIT）](LICENSE) / [サードパーティ通知](THIRD_PARTY_NOTICES.md)

日本語をドキュメントの主言語とし、英語版も提供します。コマンド名、オプション、CLI出力は原則として変更しません。

## インストール

GitHub Release 公開後は、PowerShell 5.1 以降で次の1行を実行すると、最新版の取得からインストールまで完了します。

    irm https://raw.githubusercontent.com/m4rshal/debcli/main/bootstrap.ps1 | iex

Bootstrap は GitHub Releases から Setup EXE と SHA-256 を取得・検証し、現在のターミナル内でSetupを実行します。Setup本体は `%LOCALAPPDATA%\DebcliSetup` に永続配置され、debcli本体は `%LOCALAPPDATA%\Programs\debcli` に配置されます。管理者権限は不要です。

`doctor.ps1` はCLIサブコマンドではなく、リポジトリに含まれる独立した環境診断スクリプトです。リポジトリのルートで `./doctor.ps1`（PowerShellでは ` .\doctor.ps1`）を実行してください。インストール済みCLIのコマンド一覧は `debcli list` で確認できます。

バージョン固定やサイレント実行もできます。

    $env:DEBCLI_BOOTSTRAP_VERSION = '0.1.0'
    irm https://raw.githubusercontent.com/m4rshal/debcli/main/bootstrap.ps1 | iex
    Remove-Item Env:DEBCLI_BOOTSTRAP_VERSION

    $env:DEBCLI_BOOTSTRAP_SILENT = '1'
    irm https://raw.githubusercontent.com/m4rshal/debcli/main/bootstrap.ps1 | iex
    Remove-Item Env:DEBCLI_BOOTSTRAP_SILENT

**WinGetによるdebcli本体の配布は技術上の課題により凍結中です。** 現時点では `winget install --id m4rshal.Debcli` は利用できません。通常の導入にはGitHub ReleasesのSetupまたはBootstrapを使用してください。

なお、`apt` コマンド内部のWinGetバックエンドは別機能であり、引き続き利用できます。SetupはMicrosoft CoreutilsやScoopの外部依存を自動導入・更新・削除しません。既存のScoopパッケージも変更しません。

## 利用方法

| 項目 | インストール版 | ポータブル版 |
|---|---|---|
| 配置先 | `%LOCALAPPDATA%\Programs\debcli\` | 任意のフォルダー |
| PowerShellプロファイル | 管理ブロックを追加（復元可能） | 変更なし |
| PATH | ユーザーPATHの末尾にbinを追加 | 変更なし（任意で `-AddToUserPath`） |
| エイリアス | 新しいシェルで ls、cat、pwd、wget、curl、ps、kill を置換 | 変更なし |
| アンインストール | Windows 設定 / Setup CLI / `uninstall.ps1` | フォルダーを削除 |

両方式とも同じ実行ファイルを使用し、インストール自体に管理者権限は不要です。

## リポジトリ構成

| パス | 役割 |
|---|---|
| `build.ps1` | リリースビルドとユニットテスト |
| `install.ps1` | コマンド、プロファイル、PATH、設定のインストール（冪等） |
| `update.ps1` | 再ビルド・再インストール・P0 Scoopパッケージ更新 |
| `uninstall.ps1` | 管理ブロック、PATH、プログラム削除（backupを保持） |
| `doctor.ps1` | 環境診断（FAIL時は終了コード1） |
| `package.ps1` | ポータブルZIP・Setup EXE・SHA-256生成 |
| `build-setup.ps1` | Rust製Setup EXEのビルド・テスト |
| `bootstrap.ps1` | GitHub ReleaseからSetup取得・SHA-256検証・実行 |
| `installer/main.rs` | Setup CLI・永続化・アプリ登録 |
| `winget/generate.ps1` | WinGet配布検討用（凍結中・未サポート） |
| `portable.ps1` | ポータブル版のセットアップ |
| `lib/common.ps1` | プロファイル・PATH・文字コード処理（PowerShell 5.1） |
| `share/debcli-compat.ps1` | プロファイルローダー（aliasOverridesのみ適用） |
| `config/debcli.default.json` | 既定設定 |
| `rs/` | Rustクレート（edition 2024、windows-sys 0.101、regex） |
| `qa/run-qa.ps1` | 自動QA |
| `qa/measure.ps1` | サイズ・起動時間・DLL・占有容量測定 |
| `qa/mock/` | apt検証用winget/Scoopモック |

## ビルド・インストール・検証

```powershell
powershell -NoProfile -ExecutionPolicy RemoteSigned -File build.ps1
powershell -NoProfile -ExecutionPolicy RemoteSigned -File install.ps1
powershell -NoProfile -ExecutionPolicy RemoteSigned -File doctor.ps1
powershell -NoProfile -ExecutionPolicy RemoteSigned -File qa\run-qa.ps1
```

インストール後は新しいターミナルを開いてください。PATHとプロファイルは起動時に読み込まれます。ネットワーク経由のapt searchを検証する場合はQAに `-IncludeNetworkApt` を指定します。

### ポータブル版

```powershell
powershell -NoProfile -ExecutionPolicy RemoteSigned -File package.ps1
# dist\debcli-0.1.0-portable.zip を展開し、そのフォルダーで実行
powershell -NoProfile -ExecutionPolicy RemoteSigned -File portable.ps1
```

### アンインストール

```powershell
powershell -NoProfile -ExecutionPolicy RemoteSigned -File uninstall.ps1
```

`-RestoreBackup` を指定すると直近の完全なプロファイルバックアップを復元します。

## コマンドの実行方式

実行ファイル名（`ip.exe` → `ip`）または `debcli.exe ip ...` の第一引数でコマンドを選択します。インストーラーは `debcli.exe list` に基づいてハードリンクを作成し、`share/commands.txt` に記録します。廃止されたコマンドは次回インストール時に削除します。

## aptの利用

`apt` はwingetとScoopを通じてWindowsパッケージを管理します。Debianパッケージをインストールする機能ではありません。

```text
apt search git
apt install winget:Git.Git
apt upgrade --dry-run
apt upgrade --backend scoop
apt remove scoop:git -y
```

検索結果は `winget:<Id>` と `scoop:<name>` を区別します。変更操作では実行計画と確認が必要です。dry-runでは変更を行いません。

## テスト

- ユニットテスト: `rs` 内で `cargo test`（16件）
- 静的検査: `cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`
- 自動QA: `qa/run-qa.ps1`（110項目、ネットワーク検索込み111項目）
- プロセス操作はテスト自身が起動したプロセスのみを対象とします。apt upgradeはモックを使用し、実際の更新は行いません。

管理者権限でのサービス操作、プロセス所有者、実パッケージ変更、ライブイベントログ、リモートtraceroute、PowerShell 7、新規ターミナルの確認は [QA.md](QA.md) の手動QAを参照してください。

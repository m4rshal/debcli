# debcli Setup

## 概要

Setup は Rust 製の Windows x64 CLI です。Waymark と同じく、ユーザー単位の永続 Setup と HKCU のアンインストール登録を作成します。インストール処理はSetup自身が実行し、PowerShellスクリプトを子プロセスとして起動しません。コマンドの進捗・結果・エラーは呼び出し元のターミナルへ直接表示します。

## コマンド

- install --silent: 新規導入または既存ファイルの更新
- update --silent: 現在のリリースペイロードで再配置
- repair --silent: 同じペイロードで修復
- uninstall --silent: Profile管理ブロック、User PATH、debcliプログラムファイルを削除
- status: Setup登録と導入状態を表示

通常実行では続行確認を表示します。`--silent` は確認プロンプトだけを抑制し、進捗出力は維持します。

Setup は %LOCALAPPDATA%\DebcliSetup に永続配置されます。Windows の「インストールされているアプリ」からの削除は永続 Setup を使用します。アンインストール後も Setup、ユーザー設定、Profileバックアップは保持されます。

## インストール後の確認

- `debcli --version`: インストール済みバージョン
- `debcli list`: 利用可能なCLIコマンド
- `doctor.ps1`: リポジトリに含まれる独立した環境診断スクリプト（`debcli doctor` ではありません）。リポジトリルートから `./doctor.ps1` を実行します。

## インライン実行

Setupは次の操作をRustで直接実行します。

- debcli.exe とコマンド別ハードリンクの配置
- 既存のユーザー設定を保持し、初回のみデフォルト設定を作成
- PowerShell 5.1 / PowerShell 7 のProfile管理ブロック更新
- User PATHのHKCU Environment登録
- HKCUアンインストール情報の登録・削除
- Profileの文字コード（UTF-8 BOM / UTF-8 / ANSI）を考慮した編集とバックアップ

PowerShell.exe、pwsh.exe、install.ps1、uninstall.ps1をインストール処理のために起動しません。Profileはファイルとして直接更新します。Windowsのレジストリ操作にはreg.exeを使用しますが、出力はSetup内で処理し、別ウィンドウは開きません。

SetupはScoop/Coreutilsの外部依存を導入・更新・削除しません。既存のScoopパッケージも変更しません。手動の install.ps1 は従来どおり利用できます。WinGetによるdebcli本体の配布は技術上の課題により凍結中です。

## ビルド

Windows x64、Rust stable、MSVC toolchain、PowerShell 5.1 が必要です。

    .\build-setup.ps1

Setupのユニットテスト、EXEビルド、起動確認、SHA-256生成を実行します。生成物は dist/Debcli-Setup-<version>-windows-x64.exe と .sha256 です。

    .\build-setup.ps1 -SkipBuild

は既存の rs/target/release/debcli.exe を使用します。

## 実機QA

初回のインストール試験は、既存のdebcli環境を壊さないようWindows 11 x64の使い捨てVMまたはテストユーザーで実施します。管理者権限は不要です。

1. ブランチを取得し、リポジトリルートで次を実行します。

       git fetch origin
       git switch main
       .\package.ps1

2. 新規導入と状態確認を実行します。

       .\dist\Debcli-Setup-0.1.0-windows-x64.exe install
       .\dist\Debcli-Setup-0.1.0-windows-x64.exe status
       .\doctor.ps1

3. 更新・修復を実行し、同じバージョンで再実行してもProfile管理ブロックやPATHが重複しないことを確認します。

       .\dist\Debcli-Setup-0.1.0-windows-x64.exe update
       .\dist\Debcli-Setup-0.1.0-windows-x64.exe repair

4. Windowsの「インストールされているアプリ」にdebcliが表示され、アンインストールが起動することを確認します。

       .\dist\Debcli-Setup-0.1.0-windows-x64.exe uninstall

5. 新しいPowerShellでdebcliコマンドとPATHの登録が消え、既存Profileの管理ブロック外の内容が保持されていることを確認します。HKCUのアンインストール登録が消え、ユーザー設定・Profileバックアップ・%LOCALAPPDATA%\DebcliSetupは保持されます。

確認項目: 新規導入、手動導入済み環境からの移行、同一バージョン再導入、更新、修復、アンインストール、既存Profile内容の保持、Scoopパッケージに変更がないこと。WinGetによる配布は凍結中のため、Setup EXEを直接実行します。


## Bootstrap（ダウンロードからインストールまで）

GitHub Release 公開後、PowerShell 5.1 以降の Windows x64 では次の1行で導入できます。

    irm https://raw.githubusercontent.com/m4rshal/debcli/main/bootstrap.ps1 | iex

Bootstrap は次の処理を現在のPowerShellセッションから実行します。

1. Windows x64 / PowerShell 5.1 以降を確認
2. GitHub Releases の最新版（または指定バージョン）を取得
3. Setup EXE と SHA-256 sidecar の存在・URLを確認
4. 一時ディレクトリへダウンロードしてSHA-256を照合
5. 同じターミナル内で Setup の install を実行
6. 一時ファイルを削除

Setup は自身を `%LOCALAPPDATA%\DebcliSetup` に永続配置し、debcli本体を `%LOCALAPPDATA%\Programs\debcli` に配置します。BootstrapはPowerShellの別プロセスを起動しません。Setupの標準出力・標準エラーは現在のターミナルに表示されます。

バージョン固定：

    $env:DEBCLI_BOOTSTRAP_VERSION = '0.1.0'
    irm https://raw.githubusercontent.com/m4rshal/debcli/main/bootstrap.ps1 | iex
    Remove-Item Env:DEBCLI_BOOTSTRAP_VERSION

確認プロンプトを省略（進捗出力は維持）：

    $env:DEBCLI_BOOTSTRAP_SILENT = '1'
    irm https://raw.githubusercontent.com/m4rshal/debcli/main/bootstrap.ps1 | iex
    Remove-Item Env:DEBCLI_BOOTSTRAP_SILENT

BootstrapはGitHub Releasesの最新公開版、または `DEBCLI_BOOTSTRAP_VERSION` で指定した版を取得します。

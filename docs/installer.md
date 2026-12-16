# debcli Setup

## 概要

Setup は Rust 製の Windows x64 EXE です。Waymark と同じく、ユーザー単位の永続 Setup と HKCU のアンインストール登録を作成します。インストール処理は既存の PowerShell スクリプトを同梱して呼び出し、手動導入との処理差分を避けます。

## コマンド

- install --silent: 新規導入または既存ファイルの更新
- update --silent: 現在のリリースペイロードで再配置
- repair --silent: 同じペイロードで修復
- uninstall --silent: プロファイル管理ブロック、User PATH、debcli プログラムファイルを削除
- status: Setup 登録と導入状態を表示

Setup は %LOCALAPPDATA%\DebcliSetup に永続配置されます。Windows の「インストールされているアプリ」からの削除は永続 Setup を使用します。アンインストール後も Setup とプロファイルバックアップは保持されます。

## インストール動作

Setup は一時ディレクトリに次のペイロードを展開し、Windows PowerShell 5.1 で既存の install.ps1 または uninstall.ps1 を実行します。

- debcli.exe
- install.ps1 / uninstall.ps1
- lib/common.ps1
- share/debcli-compat.ps1
- config/debcli.default.json

インストール時は -SkipScoop を指定します。Microsoft Coreutils と Scoop の P0 コマンドは外部依存として扱い、Setup は導入・更新・削除しません。既存の Scoop パッケージも変更しません。手動の install.ps1 は従来どおりの動作です。

PowerShell は -NoProfile -ExecutionPolicy RemoteSigned で起動します。これは子プロセスの実行ポリシーに限られ、ユーザーやマシンの永続設定は変更しません。グループポリシーで AllSigned が強制されている環境では、未署名スクリプトの実行が拒否される場合があります。ExecutionPolicy Bypass は使用しません。

## ビルド

Windows x64、Rust stable、MSVC toolchain、PowerShell 5.1 が必要です。

    .\build-setup.ps1

Setup のユニットテスト、EXE ビルド、起動確認、SHA-256 生成を実行します。生成物は dist/Debcli-Setup-<version>-windows-x64.exe と .sha256 です。

    .\build-setup.ps1 -SkipBuild

は既存の rs/target/release/debcli.exe を使用します。

## 実機QA

初回のインストール試験は、既存のdebcli環境を壊さないようWindows 11 x64の使い捨てVMまたはテストユーザーで実施します。管理者権限は不要です。

1. ブランチを取得し、リポジトリルートで次を実行します。

       git fetch origin
       git switch feat/winget-installer
       .\package.ps1

2. 新規導入と状態確認を実行します。

       .\dist\Debcli-Setup-0.1.0-windows-x64.exe install
       .\dist\Debcli-Setup-0.1.0-windows-x64.exe status
       .\doctor.ps1

3. 更新・修復を実行し、同じバージョンで再実行してもプロファイル管理ブロックやPATHが重複しないことを確認します。

       .\dist\Debcli-Setup-0.1.0-windows-x64.exe update
       .\dist\Debcli-Setup-0.1.0-windows-x64.exe repair

4. Windowsの「インストールされているアプリ」に debcli が表示され、変更・修復ではなくアンインストールが起動することを確認します。続けて次を実行します。

       .\dist\Debcli-Setup-0.1.0-windows-x64.exe uninstall

5. 新しいPowerShellで、debcliコマンドとPATHの登録が消え、既存プロファイルの管理ブロック外の内容が保持されていることを確認します。HKCUのアンインストール登録が消え、プロファイルバックアップと %LOCALAPPDATA%\DebcliSetup は保持されます。

確認項目: 新規導入、手動導入済み環境からの移行、同一バージョン再導入、更新、修復、アンインストール、既存プロファイル内容の保持、Scoopパッケージに変更がないこと。WinGet公式登録前のため、ここではSetup EXEを直接実行します。公式登録後は別途 winget install / upgrade / uninstall を検証します。

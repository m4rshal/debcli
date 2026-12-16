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

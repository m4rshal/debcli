# WinGet 配布

パッケージ ID は m4rshal.Debcli です。公式 WinGet リポジトリへの提出前に、GitHub Release の Setup EXE と SHA-256 を確定してください。タグ v* を push すると release.yml が Setup EXE・ポータブル ZIP・各 SHA-256 を GitHub Release に公開します。

## ビルドとマニフェスト生成

    .\build-setup.ps1
    .\winget\generate.ps1 -Installer .\dist\Debcli-Setup-0.1.0-windows-x64.exe -Validate

生成先は dist\winget\m\m4rshal\Debcli\<version> です。version / installer / ja-JP locale / en-US locale の4ファイルを生成します。winget validate は Windows App Installer の WinGet CLI を使用します。

マニフェストの InstallerUrl は次の GitHub Release アセットを参照します。

    https://github.com/m4rshal/debcli/releases/download/v<version>/Debcli-Setup-<version>-windows-x64.exe

## インストール仕様

- InstallerType: exe
- Scope: user
- Architecture: x64
- Silent switch: install --silent
- UpgradeBehavior: install

Setup は HKCU のアンインストール情報を登録し、WinGet が Windows のアプリ登録から削除コマンドを取得できるようにします。Microsoft Coreutils と Scoop の P0 コマンドは外部依存で、WinGet からは導入・更新・削除しません。必要なコマンドは別途導入してください。

## 公式提出

1. Setup EXE を GitHub Release に添付する。
2. 生成マニフェストの URL と SHA-256 が Release アセットと一致することを確認する。
3. winget validate を実行する。
4. wingetcreate submit または winget-pkgs への Pull Request で提出する。
5. 審査完了後、README の WinGet コマンドを正式な導入手順として案内する。

公式登録が完了するまでは winget install --id m4rshal.Debcli -e は利用できません。

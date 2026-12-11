# 品質保証（QA）

**日本語** | [English](QA.en.md)

この資料はQAの日本語概要です。全検査条件、実行手順、過去の測定記録は[英語版](QA.en.md)を参照してください。以下の結果は既存資料の記録であり、日本語化作業で再測定したものではありません。

## 検査ゲート

Rustクレート（rs）で cargo fmt --check、cargo clippy --all-targets -- -D warnings、cargo test を実行します。リリースビルド、インストール、doctor.ps1、自動QA、測定、アンインストール・再インストールを確認します。

## 自動QA

| グループ | 検査 |
|---|---|
| Meta / help | バージョン、コマンド一覧、不明コマンド、全コマンドのhelp |
| P0 | 既存Coreutils/Scoop/Windowsツール、PowerShellエイリアス |
| P1 | ip、ss、ifconfig、traceroute、非対応オプション |
| P2 | uname、free、lscpu、lsblk |
| P3 | ps、pgrep、pkill、kill、top |
| P4 | systemctlの照会、journalctl、非対応操作 |
| P5 | aptの用法、確認拒否、検索、一覧 |
| F10 | apt upgradeのモック検査、バックエンド選択、失敗・重複・確認 |
| P6 | Unicodeファイル名のchmod、非対応コマンド |

プロセス操作はスクリプト自身が起動したテストプロセスだけを対象とし、実サービスの変更や実パッケージ更新は行いません。

## 回帰検査 F01〜F09

- F01/F07: ssの列区切り、IPv6スコープ、リダイレクト、キューの - 表示。
- F02/F03/F06: ipのアドレスファミリー、Get-NetRouteとの実効メトリック比較（20経路以上）、列整列。
- F04/F05: lsblkの物理ディスクツリー、仮想ボリューム、-b/-f/-n。
- F08: freeとCIMのページファイル量比較（使用量差40 MiB以内）、欠損値、-w、topとの一致（5%または40 MiB以内）。
- F09: duのジャンクションループが20秒以内に終了。

## 手動QA

管理者権限でのサービス操作、プロセス所有者、実際のパッケージ変更、ライブイベントログ、リモートtraceroute、PowerShell 7、新規ターミナルの挙動を確認します。

## 初期0.1.0 RCの記録

| 項目 | 結果 |
|---|---|
| fmt / Clippy | PASS（警告0） |
| ユニットテスト | 14 PASS、0 FAIL |
| 実行ファイル | 2,234,880 bytes |
| 占有容量 | 22ハードリンク、2.13 MiB |
| --version 起動時間 | 平均12.1 ms（50回） |
| ip -br a | 平均21.6 ms（50回） |
| DLL | WindowsシステムDLL 9個 |
| インストール・doctor | PASS |
| 自動QA（ネットワーク検索あり） | 94 PASS、0 FAIL |
| 自動QA（検索なし） | 93 PASS、0 FAIL |
| 削除・再インストール | PASS |
| Windows PowerShell 5.1 | PASS |
| PowerShell 7 | 未検証（pwsh未導入） |
| cmd.exe | 基本コマンドPASS |
| ポータブルZIP | PASS |
| apt upgradeモック | 13項目PASS |

初期RCの結果と追加修正後の件数を混同しないでください。現在のREADMEにはユニットテスト16件、自動QA110件（ネットワーク込み111件）と記載されています。

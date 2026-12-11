# コマンド仕様・互換性

**日本語** | [English](COMPATIBILITY.en.md)

Windowsネイティブの実装であり、LinuxカーネルやPOSIX環境を提供するものではありません。以下は主要仕様の日本語リファレンスです。個別オプション・出力例・制約の完全な一覧は[英語版](COMPATIBILITY.en.md)を参照してください。

## 終了コード

| コード | 意味 |
|---:|---|
| 0 | 成功 |
| 1 | 失敗、またはpgrep/pkillの該当なし |
| 2 | 用法エラー |
| 3 | Windowsで非対応 |
| 4 | 管理者権限が必要、またはsystemctlの対象なし |

## 既存ツール

| コマンド | 提供元 |
|---|---|
| ls、cat、pwd、df、grep、du | Microsoft Coreutils |
| sed、awk、less、wget、dig | Scoop（sed、gawk、less、wget、bind） |
| curl | Windows System32 |

grep・duは再実装していません。dfはWindowsの出力を許容します。duの実行時間はファイル数に依存します。

## ネットワーク（P1）

| コマンド | 対応範囲・制約 |
|---|---|
| ip a / addr | アドレス表示、dev指定、-4/-6、-br |
| ip link | リンク表示。qdisc/qlen/groupなし |
| ip r / route | 既定IPv4、-6でIPv6。実効メトリック、Windowsのproto番号 |
| ip neigh | 近隣テーブルと状態 |
| ip add/del/set等 | 非対応。Set-NetIPAddress、New-NetRoute、netsh等を使用 |
| ip -o/-j/-s/-d | 非対応 |
| ss | TCP/UDP、所有プロセス、-t -u -l -a -n -p -4 -6 -H。キューは - |
| ifconfig | インターフェース表示 |
| traceroute | IPv4 ICMP TTLプローブ |

## システム（P2）

- uname: Windows NTのバージョン等を表示。
- free: totalは搭載RAM、usedはtotal−available、free/sharedは未取得のため -、buff/cacheはシステムキャッシュ、availableはWindowsのAvailable。swapはページファイル実測。-wでコミット量と個別ページファイル。
- lscpu: WindowsのCPUトポロジー。
- lsblk: 物理ディスク・パーティション・ボリュームをツリー表示。パーティション情報には管理者権限が必要。非物理ボリュームはvfs/net/removable/rom/ram/other等として別表示。-pでパーティション種別、-bでバイト、-fでファイルシステム、-nでヘッダーなし。

## プロセス（P3）

psは既定、aux、-ef、-p、-C、-oに対応。pgrep/pkillはパターン照合に対応。kill/pkillのTERMとKILLはいずれも強制終了であり、Linuxの正常終了要求とは異なります。kill -0は存在確認。topは-bによるバッチモードのみです。

## サービス・ログ（P4）

| systemctl | 対応 |
|---|---|
| list-units [--all] | 既定は実行中・起動中、--allは全サービス |
| list-unit-files | enabled/manual/disabled |
| status | 状態・Loaded・Active・Main PID |
| is-active / is-enabled | 状態の照会 |
| start/stop/restart | 管理者権限が必要。restartは最大30秒待機 |
| enable/disable | 起動種別を自動/無効に設定。管理者権限が必要 |
| daemon-reload | 何もしない |

journalctlはWindows Event Logを参照し、-n、-r、-f、-u、-p、--channelに対応します。--sinceやブート単位の表示は非対応です。

## パッケージ管理（P5）

aptはDebianパッケージ管理ではなく、wingetとScoopのラッパーです。

| 操作 | 挙動 |
|---|---|
| update | winget source update + scoop update |
| search | 両方を検索し、出所付きIDを表示 |
| show | 出所に応じた詳細表示 |
| list --installed | 両方のインストール済み一覧（MSIX/Store除外） |
| install | 計画表示・確認後にインストール |
| remove/purge | 計画表示・確認後にアンインストール |
| upgrade | バックエンド別に更新候補を表示、重複を報告し、確認後に更新 |
| upgrade --dry-run | 更新候補の表示のみ |
| upgrade --backend winget/scoop/all | 対象を限定 |
| download/source/build-dep | 非対応 |

変更操作は対話確認または-yを必要とします。同一出所で導入済みのパッケージはスキップし、異なる出所での重複を警告します。

## 拡張コマンド（P6）

chmodはWindowsの読み取り専用属性のみ変更します。POSIXの所有者・実行権限・マウント機構を再現しません。chown、mount、umount、locate、htopは終了コード3で拒否します。

## PowerShell統合

ls/cat/pwd/wget/curl/ps/killの既存エイリアスを置換します。PowerShellオブジェクトが必要なスクリプトではGet-ChildItem、Get-Content、Get-Location、Invoke-WebRequest、Get-Process、Stop-Process等の正式なコマンドレットを使用してください。ポータブル版はエイリアスを変更しません。

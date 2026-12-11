# 変更履歴

**日本語** | [English](CHANGELOG.en.md)

バージョン0.1.0以降はセマンティックバージョニングに従います。

## 未リリース（0.1.0 RCの追加修正）

タグ付け・公開は未実施。バージョンは0.1.0 RCのままです。

### 修正

- F01 ss: 長いIPv6アドレスやプロセス名に合わせて列幅を計算。リダイレクトでも区切りを維持し、スコープIDを表示。
- F02 ip: routeの既定はIPv4、-6でIPv6。addrの既定は両方。
- F03 ip: 実効メトリックを表示（自動メトリック時は経路＋インターフェース）。推定値だったscope/srcを削除し、protoはWindowsの数値を表示。
- F06 ip -br: 空白・全角文字を含む名前に対応した列幅。
- F07 ss: Recv-Q/Send-Qは未計測のため - を表示。
- F08 free/top: free/sharedは -、buff/cacheはシステムキャッシュ、swapはページファイルの実測値。free -wでコミット量と個別ページファイルを表示。
- F04/F05 lsblk: 物理ディスク・パーティション・ボリュームのツリー。パーティション取得には管理者権限が必要。物理ディスクに属さないボリュームに架空の番号を割り当てない。
- F09 du: Microsoft Coreutilsを利用する旨を明記。ジャンクションループの回帰テストを追加。

### 追加

- free -w、lsblk -p、lsblk -n。
- F01〜F09の回帰QA。

## 0.1.0 — 初期リリース候補

### 追加

- Rustマルチコールバイナリとargv[0]ディスパッチ。
- ip、ss、ifconfig、traceroute（IPv4 ICMP）。
- uname、free、lscpu、lsblk。
- ps、pgrep、pkill、kill（TERM/KILL/0）、top -b。
- systemctlによるWindowsサービス管理、journalctlによるWindowsイベントログ参照。
- aptによるwinget/Scoopの検索・情報・一覧・導入・削除・更新。バックエンド別upgrade、dry-run、重複検出、終了コード判定。
- chmodによる読み取り専用属性操作。chown、mount、umount、locate、htopは終了コード3で拒否。
- PowerShell 5.1/7プロファイル統合、設定に基づくエイリアス置換。
- インストーラー、更新、削除、診断、ビルド、ポータブル配布、測定スクリプト。
- aptモックを含む自動QAとユニットテスト。

### パッケージング

単一バイナリへのハードリンク（不可ならコピー）、静的CRT、LTO、単一コード生成ユニット、シンボル除去。

### 既知の制約

対話型top/htop、journalctl --since、ブート単位のログ表示は非対応。Windowsには捕捉可能なPOSIXシグナルがないためTERM/KILLはいずれも強制終了です。詳細は[互換性](COMPATIBILITY.md)を参照してください。

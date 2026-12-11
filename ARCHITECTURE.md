# アーキテクチャ

**日本語** | [English](ARCHITECTURE.en.md)

debcliは単一のWindowsネイティブ実行ファイルで複数のLinuxコマンドを提供します。PowerShell層はインストール、設定、診断を担当し、通常のコマンド実行はRust層がWin32 APIを直接呼び出します。

## レイヤーとディスパッチ

| モジュール | 役割 |
|---|---|
| install/uninstall/update.ps1 | 配置・更新・削除 |
| doctor/build/package/portable.ps1 | 診断・ビルド・配布 |
| lib/common.ps1 | プロファイル、PATH、文字コード |
| share/debcli-compat.ps1 | エイリアスの置換 |
| main.rs | argv[0] またはサブコマンドによる選択 |
| cmd/mod.rs | コマンド登録表 |
| cmd/*.rs | 各コマンドの実装 |
| net.rs / procs.rs / mem.rs / storage.rs | ネットワーク、プロセス、メモリ、ストレージ |
| util.rs | 終了コード、UTF-16、サイズ、ハンドル、表の整形 |

`ip.exe` または `debcli.exe ip ...` で同じ実装を呼び出します。`debcli.exe list` はインストーラーが利用するコマンド一覧です。登録表 `cmd::COMMANDS` の各関数は `fn(prog: &str, args: &[String]) -> i32` を持ちます。終了コードは0＝成功、1＝失敗または不一致、2＝用法エラー、3＝非対応、4＝管理者権限が必要またはユニットなし。閉じたstdoutパイプはpanic hookにより静かに終了します。

## Windows API

| 対象 | 主なAPI |
|---|---|
| アダプター・アドレス | GetAdaptersAddresses |
| 経路・近隣 | GetIpForwardTable2、GetIpNetTable2、GetIpInterfaceEntry |
| TCP/UDP | GetExtendedTcpTable、GetExtendedUdpTable |
| ICMP | IcmpCreateFile、IcmpSendEcho |
| プロセス | CreateToolhelp32Snapshot、OpenProcess、OpenProcessToken、GetProcessTimes、GetProcessMemoryInfo |
| コマンドライン | NtQueryInformationProcess、ReadProcessMemory（PEB、x64同一ビット数） |
| 強制終了 | TerminateProcess |
| メモリ・CPU | GlobalMemoryStatusEx、GetPerformanceInfo、NtQuerySystemInformation、GetLogicalProcessorInformationEx |
| NTバージョン | RtlGetVersion（GetProcAddress経由） |
| ボリューム | GetLogicalDriveStringsW、GetDiskFreeSpaceExW、GetVolumeInformationW |
| サービス | OpenSCManagerW、EnumServicesStatusExW、Start/Control/ChangeServiceConfig |
| イベントログ | EvtQuery、EvtNext、EvtRender |
| 読み取り専用属性 | GetFileAttributesW、SetFileAttributesW |
| ディスク・パーティション | CreateFileW（照会専用）、DeviceIoControl、FindFirstVolume、GetVolumePathNamesForVolumeName |

Win32ハンドルはRAIIで解放し、ポインターは所有型に変換します。表の列幅はunicode-widthで計算し、2スペース以上の区切りを維持します。出力の切り詰めは行いません。

## 出力方針

データはstdout、エラーはstderr（prog: message）。Linuxと同じ列順・見出しを目指しますが、Windowsで取得できない値は捏造せず、0・-・? 等の扱いを互換性資料に記載します。色はsystemctl statusのコンソール出力に限り、NO_COLORを尊重します。

## apt

wingetとScoopを呼び出します。パッケージの出所を識別し、変更操作には計画表示と確認が必要です。DEBCLI_WINGET_EXE / DEBCLI_SCOOP_EXEでテスト用バックエンドを指定できます。.cmd/.batはcmd.exe経由で実行します。終了コードは個別に判定し、wingetの更新対象なしも成功として扱います。

## 配置とビルド

インストール先は %LOCALAPPDATA%/Programs/debcli。binには実行ファイルとハードリンク（不可ならコピー）、shareにはローダーとcommands.txt、configにはユーザー設定、backupには変更前のバックアップを保存します。管理ブロックは追加した改行を記録し、削除時に元のバイト列を復元します。PATHは末尾に追加します。

ポータブルZIPはpackage.ps1で生成し、portable.ps1でbinを作ります。-AddToUserPathを指定しない限りプロファイル・レジストリ・PATHを変更しません。

リリースビルドはopt-level=3、fat LTO、codegen-units=1、strip=symbols、静的CRT。WindowsシステムDLLのみをインポートします。

## テスト

cargo test、Clippy（警告をエラー扱い）、rustfmt、実環境QA、リリース測定の順に確認します。[QA](QA.md) を参照してください。

APIの詳細な対応表は[英語版](ARCHITECTURE.en.md)も参照してください。

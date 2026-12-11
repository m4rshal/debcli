# サードパーティ通知

**日本語** | [English](THIRD_PARTY_NOTICES.en.md)

## debcli.exeに組み込まれるRustクレート

バージョンはrs/Cargo.lockに基づきます。各ライセンスの正式な文面はクレートのソースを参照してください。

| クレート | バージョン | ライセンス | 用途 |
|---|---|---|---|
| regex | 1.13.2 | MIT OR Apache-2.0 | パターン照合 |
| regex-automata | 0.4.19 | MIT OR Apache-2.0 | 正規表現エンジン（間接依存） |
| regex-syntax | 0.8.12 | MIT OR Apache-2.0 | 正規表現解析（間接依存） |
| aho-corasick | 1.1.5 | Unlicense OR MIT | 文字列検索（間接依存） |
| memchr | 2.8.3 | Unlicense OR MIT | バイト検索（間接依存） |
| windows-sys | 0.101.0 | MIT OR Apache-2.0 | Win32 APIバインディング |
| windows-link | 0.101.0 | MIT OR Apache-2.0 | リンク補助 |
| unicode-width | 0.2.3 | MIT OR Apache-2.0 | 端末の表示幅計算 |

MITの文面はLICENSE-MITまたはlicense-mit、Apache-2.0はLICENSE-APACHEまたはlicense-apache-2.0、aho-corasickとmemchrのUnlicenseはCOPYINGにあります。

## 実行時に利用する外部ツール

Microsoft Coreutils、Scoopのsed/gawk/wget（GNU GPL）、less、bind（MPL-2.0）、cacert（MPL-2.0）、Windows標準curl、winget、Scoopは別途インストールされ、debcliには再配布されません。正式なライセンス条件は各上流プロジェクトを参照してください。

## Windowsシステムライブラリ

kernel32、advapi32、iphlpapi、ws2_32、psapi、wevtapi、ntdll、bcryptprimitives、api-ms-win-core-*はWindowsの一部であり、再配布しません。Cランタイムは静的リンクされるためVisual C++ランタイムDLLは不要です。

本資料は説明の日本語版です。ライセンスの正式な文面は変更しません。

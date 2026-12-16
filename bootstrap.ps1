[CmdletBinding()]
param(
    [string]$TargetVersion,
    [switch]$Silent
)

& {
    param([string]$RequestedVersion, [switch]$Quiet)

    $ErrorActionPreference = 'Stop'
    $oldSecurityProtocol = [Net.ServicePointManager]::SecurityProtocol
    $workRoot = $null

    try {
        if (-not [string]::IsNullOrWhiteSpace($RequestedVersion) -and
            $RequestedVersion -notmatch '^\d+\.\d+\.\d+
            throw 'debcli Bootstrap は Windows 専用です。'
        }
        if (-not [Environment]::Is64BitOperatingSystem) {
            throw 'debcli Setup は Windows x64 のみをサポートします。'
        }
        if ([version]$PSVersionTable.PSVersion -lt [version]'5.1') {
            throw 'PowerShell 5.1 以降が必要です。'
        }

        [Net.ServicePointManager]::SecurityProtocol =
            $oldSecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

        $headers = @{
            Accept = 'application/vnd.github+json'
            'User-Agent' = 'debcli-bootstrap'
            'X-GitHub-Api-Version' = '2022-11-28'
        }

        if ([string]::IsNullOrWhiteSpace($RequestedVersion)) {
            $apiUri = 'https://api.github.com/repos/m4rshal/debcli/releases/latest'
            Write-Host '[1/4] 最新の安定版リリースを確認しています...'
        }
        else {
            $apiUri = "https://api.github.com/repos/m4rshal/debcli/releases/tags/v$RequestedVersion"
            Write-Host "[1/4] debcli v$RequestedVersion を確認しています..."
        }

        try {
            $release = Invoke-RestMethod -Uri $apiUri -Headers $headers -TimeoutSec 30
        }
        catch {
            if ($_.Exception.Response -and [int]$_.Exception.Response.StatusCode -eq 404) {
                throw '指定したバージョンのGitHub Releaseが見つかりません。Release公開後に再実行してください。'
            }
            throw "GitHub Release の取得に失敗しました: $($_.Exception.Message)"
        }

        if ($release.draft) {
            throw 'Draft Release はインストールできません。'
        }
        if (-not $release.tag_name -or $release.tag_name -notmatch '^v(?<version>\d+\.\d+\.\d+)$') {
            throw "Release tag が不正です: $($release.tag_name)"
        }

        $resolvedVersion = $Matches.version
        if (-not [string]::IsNullOrWhiteSpace($RequestedVersion) -and $resolvedVersion -ne $RequestedVersion) {
            throw "要求したバージョンとReleaseが一致しません: $resolvedVersion"
        }

        $setupName = "Debcli-Setup-$resolvedVersion-windows-x64.exe"
        $checksumName = "$setupName.sha256"
        $setupAsset = @($release.assets | Where-Object { $_.name -ceq $setupName })
        $checksumAsset = @($release.assets | Where-Object { $_.name -ceq $checksumName })

        if ($setupAsset.Count -ne 1 -or $checksumAsset.Count -ne 1) {
            throw "Release に Setup EXE と SHA-256 ファイルが揃っていません: $setupName"
        }

        foreach ($asset in @($setupAsset[0], $checksumAsset[0])) {
            $uri = [Uri]$asset.browser_download_url
            if ($uri.Scheme -ne 'https' -or $uri.Host -ne 'github.com' -or
                $uri.AbsolutePath -notlike '/m4rshal/debcli/releases/download/*') {
                throw "Release asset URL が許可されたGitHub URLではありません: $($asset.name)"
            }
        }

        $tempBase = [IO.Path]::GetTempPath()
        $workRoot = Join-Path $tempBase ("debcli-bootstrap-" + [Guid]::NewGuid().ToString('N'))
        [void][IO.Directory]::CreateDirectory($workRoot)

        $setupPath = Join-Path $workRoot $setupName
        $checksumPath = Join-Path $workRoot $checksumName

        Write-Host "[2/4] Setup v$resolvedVersion をダウンロードしています..."
        [void](Invoke-WebRequest -Uri $setupAsset[0].browser_download_url -OutFile $setupPath -UseBasicParsing -TimeoutSec 180)
        [void](Invoke-WebRequest -Uri $checksumAsset[0].browser_download_url -OutFile $checksumPath -UseBasicParsing -TimeoutSec 30)

        if (-not (Test-Path -LiteralPath $setupPath -PathType Leaf)) {
            throw 'Setup EXE のダウンロードに失敗しました。'
        }
        if ((Get-Item -LiteralPath $setupPath).Length -lt 65536) {
            throw 'Setup EXE のサイズが不正です。'
        }

        Write-Host '[3/4] SHA-256 を検証しています...'
        $checksumText = [IO.File]::ReadAllText($checksumPath).Trim()
        if ($checksumText -notmatch '^(?<hash>[A-Fa-f0-9]{64})\s+\*?(?<name>.+?)\s*$') {
            throw 'SHA-256 ファイルの形式が不正です。'
        }
        if ($Matches.name.Trim() -cne $setupName) {
            throw 'SHA-256 ファイルの対象名が一致しません。'
        }

        $expectedHash = $Matches.hash.ToUpperInvariant()
        $actualHash = (Get-FileHash -LiteralPath $setupPath -Algorithm SHA256).Hash.ToUpperInvariant()
        if ($actualHash -cne $expectedHash) {
            throw ("SHA-256 が一致しません。" + [Environment]::NewLine +
                "Expected: $expectedHash" + [Environment]::NewLine + "Actual:   $actualHash")
        }
        Write-Host "  [ok] SHA-256: $actualHash"

        Write-Host '[4/4] debcli Setup を現在のターミナル内で実行しています...'
        $setupArgs = @('install')
        if ($Quiet) { $setupArgs += '--silent' }

        & $setupPath @setupArgs
        $setupExitCode = $LASTEXITCODE
        if ($setupExitCode -ne 0) {
            throw "Setup が失敗しました (exit code: $setupExitCode)。"
        }

        Write-Host ''
        Write-Host "debcli v$resolvedVersion のインストールが完了しました。" -ForegroundColor Green
        Write-Host '新しいPowerShellターミナルを開いて debcli / doctor を確認してください。'
    }
    catch {
        Write-Error -ErrorRecord $_
        throw
    }
    finally {
        if ($workRoot -and (Test-Path -LiteralPath $workRoot)) {
            Remove-Item -LiteralPath $workRoot -Recurse -Force -ErrorAction SilentlyContinue
        }
        [Net.ServicePointManager]::SecurityProtocol = $oldSecurityProtocol
    }
} $TargetVersion $Silent
) {
            throw "指定バージョンの形式が不正です: $RequestedVersion (例: 0.1.0)"
        }
        if ($env:OS -ne 'Windows_NT') {
            throw 'debcli Bootstrap は Windows 専用です。'
        }
        if (-not [Environment]::Is64BitOperatingSystem) {
            throw 'debcli Setup は Windows x64 のみをサポートします。'
        }
        if ([version]$PSVersionTable.PSVersion -lt [version]'5.1') {
            throw 'PowerShell 5.1 以降が必要です。'
        }

        [Net.ServicePointManager]::SecurityProtocol =
            $oldSecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

        $headers = @{
            Accept = 'application/vnd.github+json'
            'User-Agent' = 'debcli-bootstrap'
            'X-GitHub-Api-Version' = '2022-11-28'
        }

        if ([string]::IsNullOrWhiteSpace($RequestedVersion)) {
            $apiUri = 'https://api.github.com/repos/m4rshal/debcli/releases/latest'
            Write-Host '[1/4] 最新の安定版リリースを確認しています...'
        }
        else {
            $apiUri = "https://api.github.com/repos/m4rshal/debcli/releases/tags/v$RequestedVersion"
            Write-Host "[1/4] debcli v$RequestedVersion を確認しています..."
        }

        try {
            $release = Invoke-RestMethod -Uri $apiUri -Headers $headers -TimeoutSec 30
        }
        catch {
            if ($_.Exception.Response -and [int]$_.Exception.Response.StatusCode -eq 404) {
                throw '指定したバージョンのGitHub Releaseが見つかりません。Release公開後に再実行してください。'
            }
            throw "GitHub Release の取得に失敗しました: $($_.Exception.Message)"
        }

        if ($release.draft) {
            throw 'Draft Release はインストールできません。'
        }
        if (-not $release.tag_name -or $release.tag_name -notmatch '^v(?<version>\d+\.\d+\.\d+)$') {
            throw "Release tag が不正です: $($release.tag_name)"
        }

        $resolvedVersion = $Matches.version
        if (-not [string]::IsNullOrWhiteSpace($RequestedVersion) -and $resolvedVersion -ne $RequestedVersion) {
            throw "要求したバージョンとReleaseが一致しません: $resolvedVersion"
        }

        $setupName = "Debcli-Setup-$resolvedVersion-windows-x64.exe"
        $checksumName = "$setupName.sha256"
        $setupAsset = @($release.assets | Where-Object { $_.name -ceq $setupName })
        $checksumAsset = @($release.assets | Where-Object { $_.name -ceq $checksumName })

        if ($setupAsset.Count -ne 1 -or $checksumAsset.Count -ne 1) {
            throw "Release に Setup EXE と SHA-256 ファイルが揃っていません: $setupName"
        }

        foreach ($asset in @($setupAsset[0], $checksumAsset[0])) {
            $uri = [Uri]$asset.browser_download_url
            if ($uri.Scheme -ne 'https' -or $uri.Host -ne 'github.com' -or
                $uri.AbsolutePath -notlike '/m4rshal/debcli/releases/download/*') {
                throw "Release asset URL が許可されたGitHub URLではありません: $($asset.name)"
            }
        }

        $tempBase = [IO.Path]::GetTempPath()
        $workRoot = Join-Path $tempBase ("debcli-bootstrap-" + [Guid]::NewGuid().ToString('N'))
        [void][IO.Directory]::CreateDirectory($workRoot)

        $setupPath = Join-Path $workRoot $setupName
        $checksumPath = Join-Path $workRoot $checksumName

        Write-Host "[2/4] Setup v$resolvedVersion をダウンロードしています..."
        [void](Invoke-WebRequest -Uri $setupAsset[0].browser_download_url -OutFile $setupPath -UseBasicParsing -TimeoutSec 180)
        [void](Invoke-WebRequest -Uri $checksumAsset[0].browser_download_url -OutFile $checksumPath -UseBasicParsing -TimeoutSec 30)

        if (-not (Test-Path -LiteralPath $setupPath -PathType Leaf)) {
            throw 'Setup EXE のダウンロードに失敗しました。'
        }
        if ((Get-Item -LiteralPath $setupPath).Length -lt 65536) {
            throw 'Setup EXE のサイズが不正です。'
        }

        Write-Host '[3/4] SHA-256 を検証しています...'
        $checksumText = [IO.File]::ReadAllText($checksumPath).Trim()
        if ($checksumText -notmatch '^(?<hash>[A-Fa-f0-9]{64})\s+\*?(?<name>.+?)\s*$') {
            throw 'SHA-256 ファイルの形式が不正です。'
        }
        if ($Matches.name.Trim() -cne $setupName) {
            throw 'SHA-256 ファイルの対象名が一致しません。'
        }

        $expectedHash = $Matches.hash.ToUpperInvariant()
        $actualHash = (Get-FileHash -LiteralPath $setupPath -Algorithm SHA256).Hash.ToUpperInvariant()
        if ($actualHash -cne $expectedHash) {
            throw ("SHA-256 が一致しません。" + [Environment]::NewLine +
                "Expected: $expectedHash" + [Environment]::NewLine + "Actual:   $actualHash")
        }
        Write-Host "  [ok] SHA-256: $actualHash"

        Write-Host '[4/4] debcli Setup を現在のターミナル内で実行しています...'
        $setupArgs = @('install')
        if ($Quiet) { $setupArgs += '--silent' }

        & $setupPath @setupArgs
        $setupExitCode = $LASTEXITCODE
        if ($setupExitCode -ne 0) {
            throw "Setup が失敗しました (exit code: $setupExitCode)。"
        }

        Write-Host ''
        Write-Host "debcli v$resolvedVersion のインストールが完了しました。" -ForegroundColor Green
        Write-Host '新しいPowerShellターミナルを開いて debcli / doctor を確認してください。'
    }
    catch {
        Write-Error -ErrorRecord $_
        throw
    }
    finally {
        if ($workRoot -and (Test-Path -LiteralPath $workRoot)) {
            Remove-Item -LiteralPath $workRoot -Recurse -Force -ErrorAction SilentlyContinue
        }
        [Net.ServicePointManager]::SecurityProtocol = $oldSecurityProtocol
    }
} $TargetVersion $Silent

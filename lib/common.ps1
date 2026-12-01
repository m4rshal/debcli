# Shared helpers for debcli scripts. Windows PowerShell 5.1 compatible. ASCII only.

$script:DebcliBegin = '# >>> debcli managed block >>>'
$script:DebcliEnd   = '# <<< debcli managed block <<<'

function Get-DebcliHome {
    # User-scoped install location; no admin rights needed.
    return (Join-Path $env:LOCALAPPDATA 'Programs\debcli')
}

function Read-TextFileAuto {
    # Reads a file and reports its encoding so it can be written back unchanged in style.
    # Keeps Japanese/ANSI profiles intact (PS 5.1 misreads BOM-less UTF-8 and vice versa).
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) {
        return @{ Text = ''; Encoding = 'utf8bom' }
    }
    $bytes = [System.IO.File]::ReadAllBytes($Path)
    if ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF) {
        return @{ Text = [System.Text.Encoding]::UTF8.GetString($bytes, 3, $bytes.Length - 3); Encoding = 'utf8bom' }
    }
    try {
        $strict = New-Object System.Text.UTF8Encoding($false, $true)
        return @{ Text = $strict.GetString($bytes); Encoding = 'utf8bom' }
    } catch {
        return @{ Text = [System.Text.Encoding]::Default.GetString($bytes); Encoding = 'ansi' }
    }
}

function Write-TextFileAuto {
    param([string]$Path, [string]$Text, [string]$Encoding)
    $dir = Split-Path -Parent $Path
    if ($dir -and -not (Test-Path -LiteralPath $dir)) {
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
    }
    if ($Encoding -eq 'ansi') {
        $enc = [System.Text.Encoding]::Default
    } else {
        # UTF-8 with BOM so Windows PowerShell 5.1 reads non-ASCII text correctly.
        $enc = New-Object System.Text.UTF8Encoding($true)
    }
    [System.IO.File]::WriteAllText($Path, $Text, $enc)
}

function Backup-DebcliFile {
    # Copies a file into <install>\backup with a timestamp. Returns the backup path or $null.
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) { return $null }
    $dir = Join-Path (Get-DebcliHome) 'backup'
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss-fff'
    $name = (Split-Path -Leaf $Path) + '.' + $stamp + '.bak'
    $dest = Join-Path $dir $name
    Copy-Item -LiteralPath $Path -Destination $dest -Force
    return $dest
}

function Get-DebcliProfileTargets {
    # Windows PowerShell 5.1 profile (Documents honours OneDrive redirection),
    # plus PowerShell 7 profile when pwsh is installed.
    $targets = @()
    $docs = [Environment]::GetFolderPath('MyDocuments')
    $targets += (Join-Path $docs 'WindowsPowerShell\Microsoft.PowerShell_profile.ps1')
    $pwsh = Get-Command pwsh -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($pwsh) {
        $p7 = (& $pwsh.Source -NoLogo -NoProfile -Command '$PROFILE.CurrentUserCurrentHost' 2>$null)
        if ($p7) { $targets += [string]$p7.Trim() }
    }
    return $targets
}

function Get-DebcliBlock {
    param([string]$LoaderPath, [bool]$Separator = $false)
    $nl = "`r`n"
    $q = $LoaderPath.Replace("'", "''")
    $begin = $script:DebcliBegin + $(if ($Separator) { " sep" } else { "" })
    return ($begin + $nl +
        "if (Test-Path -LiteralPath '$q') { . '$q' }" + $nl +
        $script:DebcliEnd)
}

function Set-DebcliProfileBlock {
    # Inserts or refreshes the managed block. Never touches text outside the markers.
    # Returns: installed | updated | unchanged
    param([string]$ProfilePath, [string]$LoaderPath)
    $info = Read-TextFileAuto $ProfilePath
    $text = $info.Text
    $start = $text.IndexOf($script:DebcliBegin)
    if ($start -ge 0) {
        $endIdx = $text.IndexOf($script:DebcliEnd, $start)
        if ($endIdx -lt 0) { throw "Broken debcli block in $ProfilePath (begin marker without end marker). Fix it manually." }
        $end = $endIdx + $script:DebcliEnd.Length
        # keep the existing separator mode so an update does not change what uninstall removes
        $sep = $text.Substring($start).StartsWith($script:DebcliBegin + " sep")
        $block = Get-DebcliBlock $LoaderPath $sep
        $new = $text.Substring(0, $start) + $block + $text.Substring($end)
        $state = 'updated'
    } else {
        $sep = ($text.Length -gt 0 -and -not $text.EndsWith("`n"))
        $block = Get-DebcliBlock $LoaderPath $sep
        $new = $text
        if ($sep) { $new += "`r`n" }
        $new += $block + "`r`n"
        $state = 'installed'
    }
    if ($new -eq $text) { return 'unchanged' }
    Backup-DebcliFile $ProfilePath | Out-Null
    Write-TextFileAuto -Path $ProfilePath -Text $new -Encoding $info.Encoding
    return $state
}

function Remove-DebcliProfileBlock {
    # Removes only the managed block. Returns: removed | absent | broken
    param([string]$ProfilePath)
    if (-not (Test-Path -LiteralPath $ProfilePath)) { return 'absent' }
    $info = Read-TextFileAuto $ProfilePath
    $text = $info.Text
    $start = $text.IndexOf($script:DebcliBegin)
    if ($start -lt 0) { return 'absent' }
    $endIdx = $text.IndexOf($script:DebcliEnd, $start)
    if ($endIdx -lt 0) { return 'broken' }
    $end = $endIdx + $script:DebcliEnd.Length
    if ($text.Substring($end).StartsWith("`r`n")) { $end += 2 }
    # a block installed after text without a trailing newline also consumed one separator line break
    if ($text.Substring($start).StartsWith($script:DebcliBegin + " sep") -and $start -ge 2 -and $text.Substring($start - 2, 2) -eq "`r`n") { $start -= 2 }
    $new = $text.Substring(0, $start) + $text.Substring($end)
    Backup-DebcliFile $ProfilePath | Out-Null
    Write-TextFileAuto -Path $ProfilePath -Text $new -Encoding $info.Encoding
    return 'removed'
}

function Test-DebcliProfileBlock {
    param([string]$ProfilePath)
    if (-not (Test-Path -LiteralPath $ProfilePath)) { return $false }
    $text = (Read-TextFileAuto $ProfilePath).Text
    return ($text.IndexOf($script:DebcliBegin) -ge 0)
}

function Add-DebcliUserPath {
    param([string]$Dir)
    $current = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (-not $current) { $current = '' }
    $parts = @($current -split ';' | Where-Object { $_ -ne '' })
    if ($parts -contains $Dir) { return 'unchanged' }
    $new = (@($parts) + $Dir) -join ';'
    [Environment]::SetEnvironmentVariable('Path', $new, 'User')
    return 'added'
}

function Remove-DebcliUserPath {
    param([string]$Dir)
    $current = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (-not $current) { return 'absent' }
    $parts = @($current -split ';' | Where-Object { $_ -ne '' })
    if (-not ($parts -contains $Dir)) { return 'absent' }
    $new = ($parts | Where-Object { $_ -ne $Dir }) -join ';'
    [Environment]::SetEnvironmentVariable('Path', $new, 'User')
    return 'removed'
}

# P0 binary -> Scoop package that provides it (only used when the binary is missing).
$script:DebcliP0Packages = [ordered]@{
    'sed'  = 'sed'
    'awk'  = 'gawk'
    'less' = 'less'
    'wget' = 'wget'
    'dig'  = 'bind'
}

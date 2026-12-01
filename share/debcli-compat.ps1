# debcli compatibility layer. Loaded from the PowerShell profile via a managed block.
# Only the commands listed in config\debcli.json (aliasOverrides) are changed.
# Every other PowerShell alias is left untouched.

$debcliConfigPath = Join-Path $env:LOCALAPPDATA 'Programs\debcli\config\debcli.json'

$debcliCfg = $null
if (Test-Path -LiteralPath $debcliConfigPath) {
    try {
        $debcliCfg = Get-Content -LiteralPath $debcliConfigPath -Raw -Encoding UTF8 | ConvertFrom-Json
    } catch {
        Write-Warning "debcli: cannot parse $debcliConfigPath; compatibility layer skipped."
    }
}

if ($debcliCfg -and $debcliCfg.enabled -and $debcliCfg.aliasOverrides) {
    foreach ($prop in $debcliCfg.aliasOverrides.PSObject.Properties) {
        $name = [string]$prop.Name
        $exe  = [string]$prop.Value
        $native = Get-Command $exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if (-not $native) { continue }   # binary missing: keep PowerShell's behaviour
        # Aliases take precedence over functions in PowerShell, so the alias must go first.
        if (Get-Alias -Name $name -ErrorAction SilentlyContinue) {
            Remove-Item -LiteralPath ("Alias:" + $name) -Force -ErrorAction SilentlyContinue
        }
        $quoted = $native.Source.Replace("'", "''")
        $body = [scriptblock]::Create("& '$quoted' @args")
        Set-Item -LiteralPath ("Function:global:" + $name) -Value $body
    }
}

Remove-Variable -Name debcliCfg, debcliConfigPath -ErrorAction SilentlyContinue

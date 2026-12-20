[CmdletBinding()]
param(
    [switch]$NoBrowser
)

$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
$apiPort = 8082
$webPort = 5174
$apiExe = Join-Path $root "target\debug\tax-api.exe"
$dxExe = Join-Path $root ".tools\dioxus-cli\bin\dx.exe"
$apiPidFile = Join-Path $root "target\vera-demo-api.pid"
$webPidFile = Join-Path $root "target\vera-demo-web.pid"

function Assert-PortAvailable([int]$port) {
    $listener = Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue
    if ($listener) {
        throw "Port $port is already in use. Run .\Stop-TechDemo.ps1 for an existing demo, or stop the other application first."
    }
}

function Wait-Endpoint([string]$uri, [string]$name) {
    for ($attempt = 0; $attempt -lt 90; $attempt++) {
        try {
            $response = Invoke-WebRequest -Uri $uri -UseBasicParsing -TimeoutSec 2
            if ($response.StatusCode -eq 200) {
                return
            }
        } catch {
        }
        Start-Sleep -Seconds 2
    }
    throw "$name did not become ready at $uri"
}

Assert-PortAvailable $apiPort
Assert-PortAvailable $webPort

& cargo build -p tax-api
if ($LASTEXITCODE -ne 0) {
    throw "cargo build -p tax-api failed with exit code $LASTEXITCODE"
}
if (-not (Test-Path $apiExe)) {
    throw "Missing API executable: $apiExe"
}
if (-not (Test-Path $dxExe)) {
    throw "Missing Dioxus CLI: $dxExe"
}

$env:AUTH_MODE = "local-development"
$env:TAX_API_PORT = "$apiPort"
$env:TAX_DEMO_MODE = "true"
$env:TAX_API_BASE_URL = "http://127.0.0.1:$apiPort/api"

$api = Start-Process -FilePath $apiExe `
    -WorkingDirectory $root `
    -RedirectStandardOutput (Join-Path $root "target\vera-demo-api.out.log") `
    -RedirectStandardError (Join-Path $root "target\vera-demo-api.err.log") `
    -WindowStyle Hidden `
    -PassThru
$api.Id | Set-Content -Path $apiPidFile -NoNewline

try {
    Wait-Endpoint "http://127.0.0.1:$apiPort/api/health" "Tax API"

    $web = Start-Process -FilePath $dxExe `
        -ArgumentList @("serve", "--package", "tax-web", "--platform", "web", "--port", "$webPort", "--addr", "127.0.0.1", "--open", "false", "--interactive", "false", "--watch", "false") `
        -WorkingDirectory $root `
        -RedirectStandardOutput (Join-Path $root "target\vera-demo-web.out.log") `
        -RedirectStandardError (Join-Path $root "target\vera-demo-web.err.log") `
        -WindowStyle Hidden `
        -PassThru
    $web.Id | Set-Content -Path $webPidFile -NoNewline

    Wait-Endpoint "http://127.0.0.1:$webPort" "Dioxus web server"
} catch {
    Stop-Process -Id $api.Id -ErrorAction SilentlyContinue
    if ($web) {
        Stop-Process -Id $web.Id -ErrorAction SilentlyContinue
    }
    throw
}

$url = "http://127.0.0.1:$webPort"
Write-Host ""
Write-Host "Vera & Valenta tech demo is ready: $url"
Write-Host "The guided case loads automatically. Use Reset tech demo to restart the presentation."
Write-Host "Run .\Stop-TechDemo.ps1 when finished."
if (-not $NoBrowser) {
    Start-Process $url
}

$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
$targets = @(
    @{
        PidFile = Join-Path $root "target\vera-demo-api.pid"
        Executable = Join-Path $root "target\debug\tax-api.exe"
    },
    @{
        PidFile = Join-Path $root "target\vera-demo-web.pid"
        Executable = Join-Path $root ".tools\dioxus-cli\bin\dx.exe"
    }
)

foreach ($target in $targets) {
    if (-not (Test-Path $target.PidFile)) {
        continue
    }

    $processId = [int](Get-Content $target.PidFile -Raw).Trim()
    $process = Get-Process -Id $processId -ErrorAction SilentlyContinue
    if ($process) {
        if ($process.Path -ne $target.Executable) {
            throw "PID $processId no longer belongs to the expected demo process; it was not stopped."
        }
        Stop-Process -Id $processId
    }
    Remove-Item $target.PidFile
}

Write-Host "Tech demo processes stopped."

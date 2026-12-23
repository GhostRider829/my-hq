# Installs My HQ (https://github.com/GhostRider829/my-hq) for the current user. No admin needed.
# 1. Installs Claude Code with Anthropic's own installer if it is missing.
# 2. Downloads the newest My HQ installer for this computer from GitHub.
# 3. Checks the file against the SHA-256 GitHub lists for it, and stops if they differ.
# 4. Installs it quietly and opens it.
& {
  $ErrorActionPreference = 'Stop'
  $ProgressPreference = 'SilentlyContinue'
  [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
  $dir = $null
  try {
    if ($env:OS -ne 'Windows_NT') { throw 'My HQ only has a Windows installer right now.' }
    if (Get-Process -Name 'my-hq' -ErrorAction SilentlyContinue) { throw 'My HQ is open. Close it (also from the tray, next to the clock) and run this again.' }

    $claude = (Get-Command claude -ErrorAction SilentlyContinue) -or (Test-Path (Join-Path $HOME '.local\bin\claude.exe'))
    if (-not $claude) {
      Write-Host 'Claude Code is not on this computer. Installing it with Anthropic''s installer...'
      Invoke-RestMethod 'https://claude.ai/install.ps1' | Invoke-Expression
    }

    $arch = if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64') { 'arm64' } else { 'x64' }
    $release = Invoke-RestMethod 'https://api.github.com/repos/GhostRider829/my-hq/releases/latest' -Headers @{ 'User-Agent' = 'my-hq-installer' }
    $asset = $release.assets | Where-Object { $_.name -like "*_$arch-setup.exe" } | Select-Object -First 1
    if (-not $asset) { throw "The newest release has no $arch installer." }
    if ("$($asset.digest)" -notlike 'sha256:*') { throw 'GitHub lists no SHA-256 for this file, so it cannot be checked.' }

    $dir = Join-Path ([IO.Path]::GetTempPath()) ('my-hq-' + [guid]::NewGuid().ToString('N'))
    [void](New-Item -ItemType Directory -Path $dir)
    $exe = Join-Path $dir $asset.name
    Write-Host "Downloading $($asset.name)..."
    Invoke-WebRequest $asset.browser_download_url -OutFile $exe -UseBasicParsing
    if ((Get-FileHash $exe -Algorithm SHA256).Hash -ne $asset.digest.Substring(7)) { throw 'The download does not match its SHA-256. Nothing was installed.' }

    Write-Host 'Installing...'
    $run = Start-Process $exe -ArgumentList '/S' -PassThru -Wait
    if ($run.ExitCode -ne 0) { throw "The installer stopped with code $($run.ExitCode)." }
    $app = Join-Path $env:LOCALAPPDATA 'My HQ\my-hq.exe'
    if (-not (Test-Path $app)) { throw 'The installer finished, but My HQ is not where it should be.' }
    Start-Process $app
    Write-Host "My HQ $($release.tag_name) is installed and open." -ForegroundColor Green
    if (-not $claude) { Write-Host 'Last thing: open a new PowerShell window, run  claude  once, and sign in.' }
  } catch {
    Write-Host "My HQ was not installed. $($_.Exception.Message)" -ForegroundColor Red
  } finally {
    if ($dir -and (Test-Path $dir)) { Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue }
  }
}

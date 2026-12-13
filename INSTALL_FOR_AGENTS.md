# Installing NeatSay (Agent Instructions)

This document is written for AI coding agents (Antigravity, Claude Code, Codex, OpenCode, Cursor, Gemini CLI, etc.) to install **NeatSay** reliably on a user's Windows machine.

Follow the steps in order. Keep user interaction minimal and never ask the user to paste API keys into chat.

## 1. Pre-flight Check

NeatSay runs on **Windows 10 or Windows 11 (x64)** and requires **Microsoft Edge WebView2** (pre-installed on Windows 11 and modern Windows 10). No administrator privileges are required; NeatSay installs per-user into `%LOCALAPPDATA%\NeatSay` by default.

Run this PowerShell check first:

```powershell
# 1. Confirm Windows x64
$arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
$isWin = $env:OS -eq "Windows_NT"

# 2. Check if NeatSay is already installed
$uninstKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\NeatSay"
$existing = if (Test-Path $uninstKey) { Get-ItemProperty $uninstKey | Select-Object DisplayVersion, InstallLocation } else { $null }

# 3. Check WebView2 runtime presence
$wv2Guid = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
$wv2Paths = @(
  "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$wv2Guid",
  "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$wv2Guid",
  "HKCU:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$wv2Guid"
)
$hasWebView2 = ($wv2Paths | Where-Object { Test-Path $_ }).Count -gt 0

[PSCustomObject]@{
  IsWindows   = $isWin
  Arch        = "$arch"
  HasWebView2 = $hasWebView2
  Installed   = $existing
}
```

- If `IsWindows` is `False` or `Arch` is not `X64`, stop and inform the user that NeatSay currently supports Windows 10/11 (x64) only.
- If `Installed` is already present, tell the user the installed version and path, and ask whether they want to reinstall/upgrade (NeatSay also self-updates automatically in the background).
- If `HasWebView2` is `False`, install the Microsoft Edge WebView2 Evergreen Runtime first (e.g. `winget install --id Microsoft.EdgeWebView2Runtime -e` or from Microsoft's official download page) before proceeding.

## 2. Choose Installation Method

Default to **Method A (Official Release Installer)** unless the user explicitly asks to build from source (**Method B**).

### Method A: Official Release Installer (Recommended)

1. Download the latest signed installer (`NeatSay_x64-setup.exe`) to a temporary folder:

```powershell
$setupPath = Join-Path $env:TEMP "NeatSay_x64-setup.exe"
Invoke-WebRequest -Uri "https://dl.neatsay.app/NeatSay_x64-setup.exe" -OutFile $setupPath
Get-Item $setupPath | Select-Object FullName, Length
```

*(Mirror / versioned releases: `https://github.com/BrackRat/NeatSay/releases`. Signed release manifest: `https://dl.neatsay.app/releases.json`.)*

2. Launch the installer:

```powershell
Start-Process -FilePath $setupPath
```

> **Note for the agent:** `NeatSay_x64-setup.exe` is a lightweight per-user GUI installer (`neatsay-setup`) and does not accept a silent CLI flag. Tell the user that the NeatSay setup window has opened and ask them to click **Install** (takes ~1–2 seconds, no UAC prompt).

3. After the user confirms installation finished, verify it:

```powershell
$uninstKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\NeatSay"
$info = Get-ItemProperty $uninstKey -ErrorAction SilentlyContinue
$exe = if ($info.InstallLocation) { Join-Path $info.InstallLocation "neatsay.exe" } else { Join-Path $env:LOCALAPPDATA "NeatSay\neatsay.exe" }
[PSCustomObject]@{
  Version = $info.DisplayVersion
  ExePath = $exe
  Exists  = Test-Path $exe
}
```

4. Optionally remove the temporary installer (`Remove-Item $setupPath -ErrorAction SilentlyContinue`).

### Method B: Build from Source

Use this only if the user explicitly asks to compile locally.

Prerequisites: stable **Rust** (`cargo`), **Node.js 24** (`node`), and **pnpm**.

```powershell
git clone https://github.com/BrackRat/NeatSay.git
Set-Location NeatSay
pnpm install
pnpm build:installer
```

This produces `src-tauri\target\release\bundle\NeatSay_<version>_x64-setup.exe`. Launch it with `Start-Process` and let the user click **Install**.

## 3. Post-Install Checks & Handoff

1. **Check available local ACP agents** (optional, helpful for NeatSay's Agent Mode):

```powershell
@("claude", "codex", "opencode", "agy", "pi", "omp", "muse") | ForEach-Object {
  $cmd = Get-Command $_ -ErrorAction SilentlyContinue
  if ($cmd) { [PSCustomObject]@{ Agent = $_; Path = $cmd.Source } }
}
```

Mention any detected agents to the user so they know NeatSay can bind them directly during onboarding.

2. **First-run setup (API keys & security boundary):**
   - **Never** ask the user to paste API keys into chat, and do not write plaintext keys into config files.
   - Guide the user to complete NeatSay's first-run onboarding inside the app, where API keys are encrypted locally using Windows DPAPI (`%APPDATA%\com.neatsay.app\secrets.dat`).
   - Remind them of the default controls: press **Right Alt** to start/stop dictating, tap **Right Shift** while listening to flip between dictation and Agent mode, and press **Esc** to cancel.

## 4. Uninstalling (If Requested)

NeatSay includes a built-in uninstaller invoked via `--uninstall`:

```powershell
$uninstKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\NeatSay"
$dir = (Get-ItemProperty $uninstKey -ErrorAction SilentlyContinue).InstallLocation
if (-not $dir) { $dir = Join-Path $env:LOCALAPPDATA "NeatSay" }
Start-Process -FilePath (Join-Path $dir "neatsay.exe") -ArgumentList "--uninstall"
```

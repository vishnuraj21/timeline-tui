# Installs the latest timeline-tui on Windows, for the current user.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue' # Makes downloads much faster
    [Net.ServicePointManager]::SecurityProtocol =
        [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $url = 'https://github.com/vishnuraj21/timeline-tui/releases/latest/download'
    # Also runs on ARM computers, which Windows handles itself.
    $archive = 'timeline-tui-x86_64-pc-windows-msvc.zip'
    $binDir = Join-Path $env:LOCALAPPDATA 'Programs\timeline-tui'
    $temp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
    New-Item -ItemType Directory $temp | Out-Null

    try {
        Write-Host "Downloading $archive"
        $zip = Join-Path $temp $archive
        $sums = Join-Path $temp 'SHA256SUMS'
        Invoke-WebRequest -UseBasicParsing "$url/$archive" -OutFile $zip
        Invoke-WebRequest -UseBasicParsing "$url/SHA256SUMS" -OutFile $sums

        $actual = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLower()
        if ((Get-Content $sums) -notcontains "$actual  $archive") {
            throw "The download is damaged (its checksum doesn't match)."
        }

        New-Item -ItemType Directory -Force $binDir | Out-Null
        Expand-Archive -Force $zip $binDir
    } finally {
        Remove-Item -Recurse -Force $temp
    }
    Write-Host "Installed $(Join-Path $binDir 'timeline-tui.exe')"

    # The Start menu entry shows the icon that the program carries.
    $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut(
        (Join-Path ([Environment]::GetFolderPath('Programs')) 'Timeline.lnk'))
    $shortcut.TargetPath = Join-Path $binDir 'timeline-tui.exe'
    $shortcut.WorkingDirectory = $env:USERPROFILE
    $shortcut.Save()
    Write-Host 'Added Timeline to the Start menu'

    # Read unexpanded, so entries like %USERPROFILE%\bin stay as they are.
    $key = 'HKCU:\Environment'
    $path = (Get-Item $key).GetValue('Path', '', 'DoNotExpandEnvironmentNames')
    if (($path -split ';') -notcontains $binDir) {
        $newPath = (@($path.TrimEnd(';'), $binDir) | Where-Object { $_ }) -join ';'
        Set-ItemProperty $key Path $newPath -Type ExpandString
        # Setting any variable this way tells Windows that the environment changed.
        [Environment]::SetEnvironmentVariable('TIMELINE_TUI_INSTALL', $null, 'User')
        Write-Host 'Open a new terminal, then start it with: timeline-tui'
    } else {
        Write-Host 'Start it with: timeline-tui'
    }
}

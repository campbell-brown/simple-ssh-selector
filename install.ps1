# Installs the latest sss release into %LOCALAPPDATA%\Programs\sss and adds that folder to your PATH.
# Run it again to update.

# `irm | iex` runs this inside your own PowerShell window.
# `& { }` runs it separately, so its settings and variables are not left behind in that window.
& {
    $ErrorActionPreference = 'Stop'
    # Windows PowerShell downloads many times slower while it draws a progress bar.
    $ProgressPreference = 'SilentlyContinue'

    $latest = 'https://github.com/campbell-brown/simple-ssh-selector/releases/latest/download'
    $installFolder = Join-Path $env:LOCALAPPDATA 'Programs\sss'

    $downloadFolder = Join-Path ([IO.Path]::GetTempPath()) ([IO.Path]::GetRandomFileName())
    New-Item -ItemType Directory $downloadFolder | Out-Null
    try {
        # The checksum file lists the latest release's archives, so it also names the one to download.
        $checksums = Join-Path $downloadFolder 'SHA256SUMS'
        Invoke-WebRequest "$latest/SHA256SUMS" -OutFile $checksums -UseBasicParsing
        $line = Get-Content $checksums | Where-Object { $_ -like '*-x86_64-pc-windows-msvc.zip' }
        if (-not $line) {
            throw 'The latest release has no Windows download.'
        }
        $expected, $archive = $line -split '  '
        $archivePath = Join-Path $downloadFolder $archive
        Invoke-WebRequest "$latest/$archive" -OutFile $archivePath -UseBasicParsing

        # Stops if the download is damaged.
        if ((Get-FileHash $archivePath -Algorithm SHA256).Hash -ne $expected) {
            throw "The download of $archive does not match its checksum."
        }

        Expand-Archive $archivePath -DestinationPath $downloadFolder
        New-Item -ItemType Directory -Force $installFolder | Out-Null
        Copy-Item (Join-Path $downloadFolder 'sss.exe') $installFolder -Force
    } finally {
        Remove-Item -Recurse -Force $downloadFolder
    }
    Write-Output "Installed $archive into $installFolder."

    # The PATH is read from the registry as written, so entries such as %USERPROFILE%\bin are kept as they are.
    # [Environment]::GetEnvironmentVariable would expand them and save them back as fixed paths.
    $environment = Get-Item 'HKCU:\Environment'
    $userPath = $environment.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
    if (($userPath -split ';') -notcontains $installFolder) {
        $newPath = (@($userPath -split ';' | Where-Object { $_ }) + $installFolder) -join ';'
        Set-ItemProperty -Path 'HKCU:\Environment' -Name 'Path' -Value $newPath -Type ExpandString
        # Writing to the registry directly does not tell open programs that PATH changed.
        # This call removes a variable that does not exist, so it changes nothing, but it does tell them,
        # so terminals opened afterwards from the Start menu or taskbar see the new PATH.
        [Environment]::SetEnvironmentVariable('SSS_INSTALL', $null, 'User')
        # Lets sss run in this window too, without opening a new one.
        $env:Path += ";$installFolder"
        Write-Output "Added $installFolder to your PATH."
    }
}

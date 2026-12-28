# Puts em.exe, all that Emulsion is, into %LOCALAPPDATA%\Programs\emulsion and
# that folder on your PATH (Windows):
#
#   irm https://raw.githubusercontent.com/derekblair/emulsion/main/install.ps1 | iex
#
# $env:EM_DIR puts it into another folder, $env:EM_VERSION = 'v0.1.0' takes that
# release and not the newest.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    $repo = 'https://github.com/derekblair/emulsion'
    $dir = if ($env:EM_DIR) { $env:EM_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\emulsion' }
    $from = if ($env:EM_VERSION) { "$repo/releases/download/$env:EM_VERSION" } else { "$repo/releases/latest/download" }
    # Windows on arm64 runs programs for x86-64 as well.
    $file = 'em-windows-x86_64.exe'

    New-Item -ItemType Directory -Force $dir | Out-Null
    $new = Join-Path $dir 'em.new.exe'
    try {
        Invoke-WebRequest "$from/$file" -OutFile $new -UseBasicParsing
        Invoke-WebRequest "$from/$file.sha256" -OutFile "$new.sha256" -UseBasicParsing
        $sum = ((Get-Content "$new.sha256" -Raw).Trim() -split '\s+')[0]
        if ((Get-FileHash $new -Algorithm SHA256).Hash -ne $sum) { throw "$file did not arrive whole: its checksum is another one" }
        $said = & $new --version
        if ($LASTEXITCODE -ne 0) { throw "$file does not run here" }
        Move-Item -Force $new (Join-Path $dir 'em.exe')
    } finally {
        Remove-Item -Force -ErrorAction SilentlyContinue $new, "$new.sha256"
    }

    $own = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (($own -split ';') -notcontains $dir) {
        [Environment]::SetEnvironmentVariable('Path', (@($own, $dir) | Where-Object { $_ }) -join ';', 'User')
    }
    if (($env:Path -split ';') -notcontains $dir) { $env:Path = "$env:Path;$dir" }
    Write-Output "$said, in $dir\em.exe"
    if (-not (Get-Command ffmpeg -ErrorAction SilentlyContinue)) {
        Write-Output 'Films need ffmpeg, which is not here yet: winget install ffmpeg. Pictures do without.'
    }
    Write-Output 'The language on one page: em card'
}

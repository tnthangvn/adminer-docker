param(
    [string]$Version,
    [switch]$Uninstall,
    [switch]$Purge
)

function Invoke-AdminerInstrumentSetup {
    param([string]$Version, [bool]$Uninstall, [bool]$Purge)

    function Remove-OldFiles {
        for ($attempt = 1; $attempt -le 10; $attempt++) {
            Get-ChildItem -LiteralPath $dir -Filter '*.old' | Remove-Item -Force -ErrorAction SilentlyContinue
            if (-not (Get-ChildItem -LiteralPath $dir -Filter '*.old')) { return }
            Start-Sleep -Milliseconds 200
        }
    }

    function Switch-RunningApp {
        $ErrorActionPreference = 'Continue'
        & $app restart --help *> $null
        if ($LASTEXITCODE -ne 0) {
            Write-Host "If the app is running, stop it with 'adminer-instrument quit' or close its window, then start it again to use this version."
            return
        }
        $result = @(& $app restart 2>&1 | ForEach-Object { "$_" })
        $isSwitched = $LASTEXITCODE -eq 0
        if ($isSwitched -and "$result" -eq 'Adminer Instrument is not running.') { return }
        $result | ForEach-Object { Write-Host $_ }
        if ($isSwitched) { Remove-OldFiles }
        else { Write-Host "Could not switch the running app to this version. Stop it with 'adminer-instrument quit' or close its window, then start it again." }
    }

    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $releases = $env:ADMINER_INSTRUMENT_RELEASES
    if (-not $releases) { $releases = 'https://github.com/tnthangvn/adminer-instrument/releases' }
    $file = 'adminer-instrument-windows-x86_64.exe'
    $dir = Join-Path $env:LOCALAPPDATA 'Programs\adminer-instrument'
    $app = Join-Path $dir 'adminer-instrument.exe'
    $menu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
    $shortcut = Join-Path $menu 'Adminer Instrument.lnk'

    if ($Purge -and -not $Uninstall) { throw '-Purge only works together with -Uninstall.' }
    if ($Version -and $Uninstall) { throw '-Version does not work together with -Uninstall.' }
    $Version = $Version -replace '^v', ''
    if ($Version -notmatch '^[0-9A-Za-z.-]*$') { throw "$Version is not a version." }

    if ($Uninstall) {
        if (Test-Path -LiteralPath $app) {
            try { & $app quit *> $null } catch { }
            for ($attempt = 1; Test-Path -LiteralPath $app; $attempt++) {
                try { Remove-Item -LiteralPath $app -Force }
                catch {
                    if ($attempt -ge 10) { throw "Could not remove $app. If the app is running, stop it and try again." }
                    Start-Sleep -Milliseconds 200
                }
            }
            Get-ChildItem -LiteralPath $dir -Filter '*.old' | Remove-Item -Force -ErrorAction SilentlyContinue
            if (-not (Get-ChildItem -LiteralPath $dir -Force)) { Remove-Item -LiteralPath $dir }
            Write-Host "Removed $app"
        }
        else { Write-Host "$app is not installed." }
        if (Test-Path -LiteralPath $shortcut) { Remove-Item -LiteralPath $shortcut -Force }

        $config = $env:ADMINER_INSTRUMENT_HOME
        if (-not $config) { $config = Join-Path $env:APPDATA 'adminer-instrument' }
        if (-not (Test-Path -LiteralPath $config)) { return }
        if (-not $Purge) {
            Write-Host "Your saved profiles are still in $config"
            return
        }
        $answer = Read-Host "Delete the saved profiles, their key and the settings of the window in ${config}? This cannot be undone. [y/N]"
        if ($answer -notmatch '^\s*y(es)?\s*$') {
            Write-Host "The profiles in $config were kept."
            return
        }
        Get-ChildItem -LiteralPath $config -File -Force |
            Where-Object { $_.Name -in 'master.key', 'master.key.tmp', 'store.lock', 'running.lock', 'running' -or $_.Name -like 'profiles.enc*' } |
            Remove-Item -Force
        $window = Join-Path $config 'window'
        $found = Get-Item -LiteralPath $window -Force -ErrorAction SilentlyContinue
        if ($found -and $found.PSIsContainer -and -not ($found.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            try { Remove-Item -LiteralPath $window -Recurse -Force }
            catch { Write-Warning "Could not delete all of $window. Close the window of the app and delete that folder." }
        }
        if (Get-ChildItem -LiteralPath $config -Force) {
            Write-Host "Deleted the profiles and the key. Other files are left in $config"
        }
        else {
            Remove-Item -LiteralPath $config
            Write-Host "Deleted $config"
        }
        return
    }

    $machine = $env:PROCESSOR_ARCHITEW6432
    if (-not $machine) { $machine = $env:PROCESSOR_ARCHITECTURE }
    if ($env:OS -ne 'Windows_NT' -or $machine -ne 'AMD64') {
        throw 'This script installs the Windows x64 build, and this machine is not Windows x64.'
    }

    $from = if ($Version) { "$releases/download/v$Version" } else { "$releases/latest/download" }
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    $id = [guid]::NewGuid().ToString('N')
    $new = Join-Path $dir "$id.new.exe"
    $sums = Join-Path $dir "$id.sums"
    try {
        Write-Host "Downloading $from/$file"
        Invoke-WebRequest -UseBasicParsing -Uri "$from/SHA256SUMS.txt" -OutFile $sums
        Invoke-WebRequest -UseBasicParsing -Uri "$from/$file" -OutFile $new
        $expected = Get-Content -LiteralPath $sums |
            Where-Object { $_ -match ('^([0-9a-fA-F]{64}) [ *]' + [regex]::Escape($file) + '$') } |
            ForEach-Object { $_.Substring(0, 64) } | Select-Object -First 1
        if (-not $expected) { throw "SHA256SUMS.txt does not list $file, nothing was installed." }
        if ((Get-FileHash -LiteralPath $new -Algorithm SHA256).Hash -ne $expected) {
            throw 'The checksum of the download is wrong, nothing was installed.'
        }
        $installed = & $new --version
        if ($LASTEXITCODE -ne 0) { throw 'The downloaded app does not run here, nothing was installed.' }

        $old = Join-Path $dir "$id.old"
        $isUpgrade = Test-Path -LiteralPath $app
        if ($isUpgrade) { Move-Item -LiteralPath $app -Destination $old }
        try { Move-Item -LiteralPath $new -Destination $app }
        catch {
            if ($isUpgrade) { Move-Item -LiteralPath $old -Destination $app }
            throw
        }
    }
    finally { Remove-Item -LiteralPath $new, $sums -Force -ErrorAction SilentlyContinue }
    Get-ChildItem -LiteralPath $dir -Filter '*.old' | Remove-Item -Force -ErrorAction SilentlyContinue

    Write-Host "Installed $installed in $app"
    try {
        New-Item -ItemType Directory -Force -Path $menu | Out-Null
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
        $link.TargetPath = $app
        $link.WorkingDirectory = $HOME
        $link.Description = 'Browse and edit databases'
        $link.Save()
        Write-Host 'Adminer Instrument is now in your Start menu.'
    }
    catch { Write-Warning "Could not add the app to your Start menu, the app itself is installed. $_" }
    try { Switch-RunningApp }
    catch { Write-Warning "Could not switch the running app to this version. Stop it and start it again. $_" }
    if (($env:Path -split ';') -contains $dir) { Write-Host 'Start it with: adminer-instrument' }
    else {
        Write-Host "$dir is not in your PATH. Start the app with its full path:"
        Write-Host "  & `"$app`""
    }
}

Invoke-AdminerInstrumentSetup -Version $Version -Uninstall $Uninstall -Purge $Purge

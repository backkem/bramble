# Installs brambled, the native host of a Bramble box, from the releases of
# https://github.com/backkem/bramble, on Windows (x86_64), in Windows PowerShell 5.1 or
# PowerShell 7 (decision 0066):
#
#   irm https://raw.githubusercontent.com/backkem/bramble/main/install.ps1 | iex
#
# It downloads this machine's build and its SHA-256 from the release, refuses it unless the two
# agree, checks that it starts here, and only then puts it in ~\.bramble\bin. It asks for no
# elevation, changes no profile, PATH or setting, and sends nothing but the requests for the
# release's files. Run again, it replaces ~\.bramble\bin with the newest release and leaves
# everything else in ~\.bramble alone. To remove everything, delete ~\.bramble.
#
#   $env:BRAMBLE_VERSION = 'v0.1.0-preview.1'   that release instead of the newest
#   $env:BRAMBLE_HOME = '<dir>'                  instead of ~\.bramble
#   $env:BRAMBLE_RELEASES, $env:BRAMBLE_API      where the releases' files are, and where to ask
#                                                for the newest (for mirrors and tests)
#
# The whole script is one function, called on its last line: a download cut short runs nothing.
# A refusal is said in words and returns; it never closes the window it runs in.

function Install-Brambled {
    $ErrorActionPreference = 'Stop'
    # Invoke-WebRequest's progress bar makes downloads slow in Windows PowerShell 5.1.
    $ProgressPreference = 'SilentlyContinue'
    # Windows PowerShell 5.1 may not offer TLS 1.2 by default, which GitHub requires. This adds
    # it for this PowerShell process only.
    [Net.ServicePointManager]::SecurityProtocol =
        [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $repo = 'backkem/bramble'
    $releases = if ($env:BRAMBLE_RELEASES) { $env:BRAMBLE_RELEASES } else { "https://github.com/$repo/releases" }
    $api = if ($env:BRAMBLE_API) { $env:BRAMBLE_API } else { "https://api.github.com/repos/$repo" }
    $home_ = if ($env:BRAMBLE_HOME) { $env:BRAMBLE_HOME } else { Join-Path $HOME '.bramble' }

    $arch = $env:PROCESSOR_ARCHITEW6432
    if (-not $arch) { $arch = $env:PROCESSOR_ARCHITECTURE }
    if ($arch -ne 'AMD64') {
        throw "there is no brambled release for Windows on $arch yet (there is for Windows on x86_64, and Linux and macOS on x86_64 and arm64). It can be built from the sources: https://github.com/$repo#build-and-check"
    }
    $target = 'x86_64-pc-windows-msvc'

    New-Item -ItemType Directory -Force -Path $home_ | Out-Null
    $tmp = Join-Path $home_ (".install." + [Guid]::NewGuid().ToString('N').Substring(0, 8))
    New-Item -ItemType Directory -Path $tmp | Out-Null
    try {
        $tag = $env:BRAMBLE_VERSION
        if (-not $tag) {
            # The newest release, pre-releases included (GitHub's "latest" skips them).
            try {
                $answer = Invoke-RestMethod -UseBasicParsing -Uri "$api/releases?per_page=1"
            } catch {
                throw "GitHub's API did not say which release is the newest: it limits requests without a login per address, and a shared network may have used them up. Name a release instead, from https://github.com/$repo/releases: `$env:BRAMBLE_VERSION = '<tag>'"
            }
            $tag = @($answer)[0].tag_name
            if (-not $tag) {
                throw "could not read the newest release from GitHub's answer. Name one instead, from https://github.com/$repo/releases: `$env:BRAMBLE_VERSION = '<tag>'"
            }
        }
        if ($tag -notmatch '^v[0-9][A-Za-z0-9.-]*$') {
            throw "not a release tag: $tag (a tag is like v0.1.0-preview.1)"
        }

        $name = "brambled-$tag-$target"
        $url = "$releases/download/$tag/$name.zip"
        $zip = Join-Path $tmp "$name.zip"
        Write-Host "bramble: downloading $url"
        try {
            Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $zip
            Invoke-WebRequest -UseBasicParsing -Uri "$url.sha256" -OutFile "$zip.sha256"
        } catch {
            throw "could not download $url (or its .sha256): $($_.Exception.Message)"
        }
        $want = ((Get-Content -Raw "$zip.sha256").Trim() -split '\s+')[0].TrimStart('*').ToLowerInvariant()
        $got = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLowerInvariant()
        if ($got -ne $want) {
            throw "refused: the download's SHA-256 is $got, and $name.zip.sha256 says $want. It was damaged or changed on the way; nothing was installed. Try again."
        }

        $unpacked = Join-Path $tmp 'unpacked'
        Expand-Archive -Path $zip -DestinationPath $unpacked
        $new = Join-Path $unpacked $name
        $exe = Join-Path $new 'brambled.exe'
        if (-not (Test-Path -PathType Leaf $exe) -or -not (Test-Path -PathType Leaf (Join-Path $new 'components\SHA256SUMS'))) {
            throw "refused: $name.zip does not hold $name\brambled.exe and $name\components\SHA256SUMS, as this installer expects; nothing was installed. The archive can be unpacked by hand: $url"
        }
        try {
            $version = (& $exe --version | Out-String).Trim()
        } catch {
            $version = $_.Exception.Message
        }
        if ($LASTEXITCODE -ne 0 -or -not $version) {
            throw "the new brambled does not start on this machine: $version"
        }
        if (-not $version.StartsWith("brambled $tag ")) {
            throw "refused: the new brambled says `"$version`", not $tag; nothing was installed"
        }

        $bin = Join-Path $home_ 'bin'
        $old = $null
        if (Test-Path $bin) {
            try {
                $old = (& (Join-Path $bin 'brambled.exe') --version | Out-String).Trim()
            } catch {
                $old = $null
            }
            if (-not $old) { $old = 'an older brambled' }
            try {
                Move-Item -Path $bin -Destination (Join-Path $tmp 'old')
            } catch {
                throw "could not replace $bin, perhaps because a box is running from it: stop each box (host quit) and run this again. Nothing was changed."
            }
        }
        Move-Item -Path $new -Destination $bin

        if ($old) { Write-Host "bramble: replaced: $old" }
        Write-Host "bramble: installed: $version"
        Write-Host "bramble: in ${bin}: brambled.exe, and the components it checks in components\"
        Write-Host "bramble: to use it in this PowerShell window, run:"
        Write-Host ""
        Write-Host "    `$env:Path = `"$bin;`$env:Path`""
        Write-Host ""
        Write-Host "bramble: (to keep it, add $bin to your user Path in the system's settings). To remove everything, delete $home_"
        Write-Host "bramble: the first five minutes: https://github.com/$repo/blob/main/docs/running-bramble.md#three-boxes-one-mesh"
    } finally {
        Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $tmp
    }
}

try {
    Install-Brambled
} catch {
    Write-Host "bramble: $($_.Exception.Message)" -ForegroundColor Red
}

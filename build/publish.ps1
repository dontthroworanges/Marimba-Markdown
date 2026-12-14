<#
.SYNOPSIS
    Builds the release folder (and, with -Zip, its .zip), as SharePoint Term Store Manager does.

.DESCRIPTION
    Produces:

        publish\win-x64\SharePointKBArticleManager\
            SharePointArticleManager.exe     the launcher (launcher\): run this
            LICENSE, README.md
            app\                             the app, with the Windows App SDK runtime beside it
                SharePointArticleManager.exe

    and, with -Zip, publish\SharePointKBArticleManager-<version>-win-x64.zip holding that folder.
    The .zip is what a GitHub release carries and what the app's update check downloads: keep its
    name (the check takes the asset whose name starts with SharePointKBArticleManager and ends in
    -win-x64.zip).

.EXAMPLE
    ./build/publish.ps1 -Zip
#>
[CmdletBinding()]
param(
    # Also write publish\SharePointKBArticleManager-<version>-win-x64.zip.
    [switch] $Zip
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$name = 'SharePointKBArticleManager'
$exe = 'SharePointArticleManager.exe'
$publish = Join-Path $root 'publish'
$folder = Join-Path $publish "win-x64\$name"

function Invoke-Cargo {
    & cargo @args
    if ($LASTEXITCODE -ne 0) { throw "cargo $($args[0]) failed (exit code $LASTEXITCODE)." }
}

Push-Location $root
try {
    $metadata = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
    $version = ($metadata.packages | Where-Object name -eq 'kb-editor').version
    # CARGO_TARGET_DIR, if it is set, moves this.
    $release = Join-Path $metadata.target_directory 'release'

    Write-Host "Building the app and the launcher (version $version)"
    Invoke-Cargo build --release --locked -p kb-editor -p kb-launcher

    # Start clean, so files from an older build never end up in the release.
    if (Test-Path $folder) { Remove-Item $folder -Recurse -Force }
    $app = Join-Path $folder 'app'
    New-Item -ItemType Directory $app | Out-Null

    Write-Host "Copying the app to $app"
    # The exe, the Windows App SDK runtime and the icon font beside it; not cargo's own folders
    # and files, nor other exes built there (the launcher goes above app\).
    $skip = 'build', 'deps', 'examples', 'incremental'
    Get-ChildItem $release | Where-Object {
        $_.Name -notin $skip -and
        -not $_.Name.StartsWith('.') -and
        $_.Extension -notin '.d', '.pdb', '.exp', '.lib', '.rlib' -and
        ($_.Extension -ne '.exe' -or $_.Name -eq $exe)
    } | Copy-Item -Destination $app -Recurse

    Write-Host "Copying the launcher to $folder"
    Copy-Item (Join-Path $release 'ArticleManagerLauncher.exe') (Join-Path $folder $exe)
    Copy-Item (Join-Path $root 'LICENSE'), (Join-Path $root 'README.md') $folder

    if ($Zip) {
        $zipFile = Join-Path $publish "$name-$version-win-x64.zip"
        if (Test-Path $zipFile) { Remove-Item $zipFile -Force }
        Write-Host "Zipping to $zipFile"
        # The folder itself goes in, so unzipping the release makes one folder.
        Compress-Archive -Path $folder -DestinationPath $zipFile -CompressionLevel Optimal
        if ($env:GITHUB_ENV) { "ASSET=$zipFile" | Out-File -Append $env:GITHUB_ENV }
    }
}
finally {
    Pop-Location
}

Write-Host ''
Write-Host "Done. Run $folder\$exe"

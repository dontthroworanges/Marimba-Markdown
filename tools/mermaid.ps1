# Updates web/vendor/mermaid.js, the diagram renderer the page loads when it has a Mermaid diagram:
#   pwsh tools/mermaid.ps1
# Downloads mermaid's npm package at a fixed version, checks it against the registry's hash, and
# copies its standalone build (dist/mermaid.min.js, which sets `window.mermaid`). No Node needed.
# To move to another version, set $version and $integrity from
# https://registry.npmjs.org/mermaid/<version> (dist.integrity).
$ErrorActionPreference = 'Stop'
$version = '13.0.0'
$integrity = 'sha512-0Uk8PJOpT+swi1Pl+tuja0rpeBFNpC8KXNQwFqyBvggxR3ywmM6fA4JJDSJCTjFvPHSjlly7dsuedjHZR4GGIQ=='

$root = Split-Path $PSScriptRoot -Parent
$work = Join-Path ([IO.Path]::GetTempPath()) "mermaid-$version-$([guid]::NewGuid())"
New-Item -ItemType Directory $work | Out-Null
try {
  $tarball = Join-Path $work 'mermaid.tgz'
  Invoke-WebRequest "https://registry.npmjs.org/mermaid/-/mermaid-$version.tgz" -OutFile $tarball -UseBasicParsing
  $sha = [Security.Cryptography.SHA512]::Create()
  $stream = [IO.File]::OpenRead($tarball)
  try { $hash = 'sha512-' + [Convert]::ToBase64String($sha.ComputeHash($stream)) } finally { $stream.Dispose() }
  if ($hash -ne $integrity) { throw "mermaid-$version.tgz does not match its hash: $hash" }
  tar -xzf $tarball -C $work package/dist/mermaid.min.js package/LICENSE
  if ($LASTEXITCODE) { throw 'tar could not unpack the package' }
  $vendor = Join-Path $root 'web/vendor'
  Copy-Item (Join-Path $work 'package/dist/mermaid.min.js') (Join-Path $vendor 'mermaid.js')
  Copy-Item (Join-Path $work 'package/LICENSE') (Join-Path $vendor 'LICENSE-mermaid')
  Write-Host "web/vendor/mermaid.js is mermaid $version"
} finally {
  Remove-Item $work -Recurse -Force
}

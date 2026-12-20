# Validate the exact file that will be run. Do not import certificates or change policy.
[CmdletBinding(DefaultParameterSetName='Publisher')]
param(
    [Parameter(Mandatory)][string]$Path,
    [Parameter(Mandatory, ParameterSetName='Publisher')][ValidateNotNullOrEmpty()][string]$ExpectedPublisher,
    [Parameter(Mandatory, ParameterSetName='Thumbprint')][ValidatePattern('^[0-9a-fA-F]{40}$')][string]$ExpectedThumbprint
)
$ErrorActionPreference = 'Stop'
$file = Get-Item -LiteralPath $Path
$sig = Get-AuthenticodeSignature -LiteralPath $file.FullName
if ($sig.Status -ne 'Valid' -or -not $sig.SignerCertificate) {
    throw "$($file.Name) has no valid Windows signature ($($sig.Status))."
}
if (-not $sig.TimeStamperCertificate) { throw "$($file.Name) has no timestamp." }
if ($PSCmdlet.ParameterSetName -eq 'Publisher') {
    if ($sig.SignerCertificate.Subject -ne $ExpectedPublisher.Trim()) {
        throw "$($file.Name) has an unexpected publisher."
    }
} elseif ($sig.SignerCertificate.Thumbprint -ne $ExpectedThumbprint) {
    throw "$($file.Name) has an unexpected signing certificate."
}
[pscustomobject]@{
    file = $file.Name
    status = $sig.Status.ToString()
    signer = $sig.SignerCertificate.Subject
    thumbprint = $sig.SignerCertificate.Thumbprint
    timestamped = $true
    sha256 = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
}

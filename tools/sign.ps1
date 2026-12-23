# Signature Authenticode facultative des .exe avec un certificat de votre magasin.
# Usage : powershell -File tools\sign.ps1 -Subject "CN=..." fichier.exe [...]
param([Parameter(Mandatory)][string]$Subject, [Parameter(ValueFromRemainingArguments)][string[]]$Files)
$cert = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert | Where-Object Subject -eq $Subject | Sort-Object NotAfter -Descending | Select-Object -First 1
if (-not $cert) { throw "Certificat introuvable : $Subject" }
foreach ($f in $Files) { Set-AuthenticodeSignature -FilePath $f -Certificate $cert -HashAlgorithm SHA256 -TimestampServer http://timestamp.digicert.com | Format-List Status, Path }

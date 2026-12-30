# Apex HTTP/HTTPS: flora-s.net Www shell. Requires: A @ -> VPS, NO AAAA on apex.
param(
    [string] $Server = "",
    [string] $User = "deploy",
    [string] $Domain = "flora-s.net",
    [string] $PublicSubdomain = "social",
    [string] $IdentityFile = "",
    [string] $CertbotEmail = ""
)

$ErrorActionPreference = "Stop"
if ([string]::IsNullOrWhiteSpace($Server)) {
    $Server = $env:FLORA_DEPLOY_HOST
}
if ([string]::IsNullOrWhiteSpace($Server)) {
    throw "Server host required: pass -Server <host> or set FLORA_DEPLOY_HOST."
}
if ([string]::IsNullOrWhiteSpace($IdentityFile)) {
    $IdentityFile = Join-Path $env:USERPROFILE ".ssh\flora_cursor_temp"
}

Write-Host "Checking DNS for $Domain ..."
$aaaa = Resolve-DnsName $Domain -Type AAAA -Server 8.8.8.8 -ErrorAction SilentlyContinue
if ($aaaa) {
    Write-Host ""
    Write-Host "BLOCKER: apex still has AAAA -> $($aaaa[0].IPAddress)" -ForegroundColor Red
    Write-Host "Delete the AAAA record for $Domain in DNS, wait 5-15 min, then re-run:"
    Write-Host "  .\scripts\fix_apex_redirect.ps1 -CertbotEmail you@mail.com"
    exit 1
}

$scriptDir = Split-Path $PSScriptRoot -Parent
$remoteSh = Join-Path $PSScriptRoot "fix_apex_nginx_ssl.sh"
if (-not (Test-Path $remoteSh)) { throw "Missing $remoteSh" }

$sshTarget = "${User}@${Server}"
scp -i $IdentityFile -o StrictHostKeyChecking=accept-new $remoteSh "${sshTarget}:/tmp/fix_apex_nginx_ssl.sh"
$emailArg = if ([string]::IsNullOrWhiteSpace($CertbotEmail)) { "" } else { "CERTBOT_EMAIL=$CertbotEmail" }
ssh -i $IdentityFile -o StrictHostKeyChecking=accept-new $sshTarget "sudo DOMAIN=$Domain PUBLIC_SUBDOMAIN=$PublicSubdomain $emailArg bash /tmp/fix_apex_nginx_ssl.sh"

# HTTP: apex ACME + 301 to HTTPS; www → https://apex.
ssh -i $IdentityFile -o StrictHostKeyChecking=accept-new $sshTarget @"
sudo tee /etc/nginx/sites-available/flora-apex.conf >/dev/null <<'EOF'
server {
    listen 80;
    server_name $Domain;

    location /.well-known/acme-challenge/ {
        root /var/www/certbot;
    }

    location / {
        return 301 https://$Domain`$request_uri;
    }
}

server {
    listen 80;
    server_name www.$Domain;
    return 301 https://$Domain`$request_uri;
}
EOF
sudo ln -sf /etc/nginx/sites-available/flora-apex.conf /etc/nginx/sites-enabled/00-flora-apex.conf
sudo rm -f /etc/nginx/conf.d/flora-web.conf /etc/nginx/sites-enabled/00-flora-apex-site.conf /etc/nginx/sites-enabled/00-flora-apex-redirect.conf /etc/nginx/sites-enabled/02-flora-apex-https-redirect.conf
sudo nginx -t && sudo systemctl reload nginx
"@

Write-Host ""
Write-Host "Verify:"
Write-Host "  curl.exe -4 -sI http://$Domain"
Write-Host "  curl.exe -4 -s https://$Domain/health"

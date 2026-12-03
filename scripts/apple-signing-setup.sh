#!/usr/bin/env bash
# Stores the Apple signing secrets for the Mac build in GitHub.
#
# Usage, after creating the Developer ID Application certificate at Apple from
# the request ~/.secrets/apple/developer-id.csr:
#
#   bash scripts/apple-signing-setup.sh ~/Downloads/developerID_application.cer
#
# Then asks (hidden) for the app-specific password of the Apple ID
# (account.apple.com -> Sign-In and Security -> App-Specific Passwords).
# None of the secrets end up in your shell history.
set -euo pipefail

CER="${1:?pass the path of the .cer file}"
REPO="iam-studios/1plek-desktop"
DIR="$HOME/.secrets/apple"
KEY="$DIR/developer-id.key"
APPLE_ID_EMAIL="contact@iam-studios.com"

[ -f "$KEY" ] || { echo "Key $KEY is missing"; exit 1; }

# Apple delivers DER; convert to PEM.
openssl x509 -inform DER -in "$CER" -out "$DIR/developer-id.pem" 2>/dev/null \
  || cp "$CER" "$DIR/developer-id.pem"

SUBJECT=$(openssl x509 -in "$DIR/developer-id.pem" -noout -subject -nameopt multiline)
IDENTITY=$(printf '%s\n' "$SUBJECT" | sed -n 's/^ *commonName *= *//p')
TEAM_ID=$(printf '%s\n' "$SUBJECT" | sed -n 's/^ *organizationalUnitName *= *//p')
case "$IDENTITY" in
  "Developer ID Application:"*) ;;
  *) echo "Not a Developer ID Application certificate: $IDENTITY"; exit 1 ;;
esac
echo "Certificate: $IDENTITY (team $TEAM_ID)"

P12_PASS=$(openssl rand -hex 16)
openssl pkcs12 -export -legacy -inkey "$KEY" -in "$DIR/developer-id.pem" \
  -name "$IDENTITY" -out "$DIR/developer-id.p12" -passout "pass:$P12_PASS" 2>/dev/null \
  || openssl pkcs12 -export -inkey "$KEY" -in "$DIR/developer-id.pem" \
       -name "$IDENTITY" -out "$DIR/developer-id.p12" -passout "pass:$P12_PASS"
chmod 600 "$DIR"/developer-id.*

read -rs -p "App-specific password for $APPLE_ID_EMAIL: " APP_PASS; echo

base64 -i "$DIR/developer-id.p12" | gh secret set APPLE_CERTIFICATE -R "$REPO"
printf '%s' "$P12_PASS"   | gh secret set APPLE_CERTIFICATE_PASSWORD -R "$REPO"
printf '%s' "$IDENTITY"   | gh secret set APPLE_SIGNING_IDENTITY -R "$REPO"
printf '%s' "$APPLE_ID_EMAIL" | gh secret set APPLE_ID -R "$REPO"
printf '%s' "$APP_PASS"   | gh secret set APPLE_PASSWORD -R "$REPO"
printf '%s' "$TEAM_ID"    | gh secret set APPLE_TEAM_ID -R "$REPO"
unset APP_PASS P12_PASS

echo "Done. The next release (tag v*) will be signed and notarized."

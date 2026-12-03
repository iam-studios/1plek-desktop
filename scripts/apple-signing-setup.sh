#!/usr/bin/env bash
# Zet de Apple-handtekening klaar voor de Mac-build (GitHub-geheimen).
#
# Gebruik, nadat het Developer ID Application-certificaat bij Apple is gemaakt
# met de aanvraag ~/.secrets/apple/developer-id.csr:
#
#   bash scripts/apple-signing-setup.sh ~/Downloads/developerID_application.cer
#
# Vraagt daarna (zonder dat je het ziet) om het app-specifieke wachtwoord van
# het Apple ID (appleid.apple.com -> Inloggen en beveiliging -> App-specifieke
# wachtwoorden). Niets van de geheimen komt in je terminalgeschiedenis.
set -euo pipefail

CER="${1:?geef het pad van het .cer-bestand}"
REPO="iam-studios/1plek-desktop"
DIR="$HOME/.secrets/apple"
KEY="$DIR/developer-id.key"
APPLE_ID_EMAIL="contact@iam-studios.com"

[ -f "$KEY" ] || { echo "Sleutel $KEY ontbreekt"; exit 1; }

# Apple levert DER; omzetten naar PEM.
openssl x509 -inform DER -in "$CER" -out "$DIR/developer-id.pem" 2>/dev/null \
  || cp "$CER" "$DIR/developer-id.pem"

SUBJECT=$(openssl x509 -in "$DIR/developer-id.pem" -noout -subject -nameopt multiline)
IDENTITY=$(printf '%s\n' "$SUBJECT" | sed -n 's/^ *commonName *= *//p')
TEAM_ID=$(printf '%s\n' "$SUBJECT" | sed -n 's/^ *organizationalUnitName *= *//p')
case "$IDENTITY" in
  "Developer ID Application:"*) ;;
  *) echo "Dit is geen Developer ID Application-certificaat: $IDENTITY"; exit 1 ;;
esac
echo "Certificaat: $IDENTITY (team $TEAM_ID)"

P12_PASS=$(openssl rand -hex 16)
openssl pkcs12 -export -legacy -inkey "$KEY" -in "$DIR/developer-id.pem" \
  -name "$IDENTITY" -out "$DIR/developer-id.p12" -passout "pass:$P12_PASS" 2>/dev/null \
  || openssl pkcs12 -export -inkey "$KEY" -in "$DIR/developer-id.pem" \
       -name "$IDENTITY" -out "$DIR/developer-id.p12" -passout "pass:$P12_PASS"
chmod 600 "$DIR"/developer-id.*

read -rs -p "App-specifiek wachtwoord van $APPLE_ID_EMAIL: " APP_PASS; echo

base64 -i "$DIR/developer-id.p12" | gh secret set APPLE_CERTIFICATE -R "$REPO"
printf '%s' "$P12_PASS"   | gh secret set APPLE_CERTIFICATE_PASSWORD -R "$REPO"
printf '%s' "$IDENTITY"   | gh secret set APPLE_SIGNING_IDENTITY -R "$REPO"
printf '%s' "$APPLE_ID_EMAIL" | gh secret set APPLE_ID -R "$REPO"
printf '%s' "$APP_PASS"   | gh secret set APPLE_PASSWORD -R "$REPO"
printf '%s' "$TEAM_ID"    | gh secret set APPLE_TEAM_ID -R "$REPO"
unset APP_PASS P12_PASS

echo "Klaar. De volgende release (tag v*) wordt ondertekend en genotariseerd."

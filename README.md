# 1plek voor Mac, Windows en Linux

De desktop-app van [1plek](https://1plek.com). Hij opent je werkruimte (dezelfde
1plek als in de browser) in een eigen venster, en voegt toe wat een browser niet
kan: een icoon in de systeembalk met wat op je wacht, meldingen van het systeem,
`oneplek://`-links, starten bij inloggen en automatische updates.

Deze repo is alleen het omhulsel. 1plek zelf draait op de server; hier staat
geen code van de app en geen geheim.

**Downloaden:** [1plek.com/download](https://1plek.com/download)

## Ontwikkelen

```bash
pnpm install
pnpm dev        # start de app
cargo test --manifest-path src-tauri/Cargo.toml
```

Een nieuwe versie: `git tag v0.2.0 && git push origin v0.2.0`. GitHub bouwt dan
voor alle drie de systemen en zet een release klaar waar de apps hun update
uit halen.

## Wat een pagina van 1plek in de app mag

Alleen wat in `src-tauri/capabilities/workspace.json` staat: zeggen dat hij in
de app draait (`desktop_info`), het aantal dat op je wacht doorgeven
(`set_unread`), een melding tonen (`notify`) en starten bij inloggen aan- of
uitzetten (`set_autostart`). Links buiten 1plek openen in je gewone browser.

© IAM Studios B.V. · MIT-licentie

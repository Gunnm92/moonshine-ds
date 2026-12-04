# moonshine-ds — reste à faire

Repris du TODO de SteamBox le 05/12. Détails, mesures et pièges Docker :
`docs/plan.md`.

- [ ] **`v0.21.0-ds5.4` à valider dans SteamBox** (04/12) : fusion de Moonshine
  v0.21.0 (pyrowave dans le navigateur, ferriscope v0.4.0, scanner Epic).
  Tests unitaires OK, pas encore essayé en direct : après le prochain
  `make push` de SteamBox, vérifier stream Moonlight, son et DualSense.
  Binaire ds5.3 gardé dans `target-out/` pour revenir en arrière.
- [ ] **Monitoring de la DualSense dans le panneau web** (idée du 05/12, reprise
  de la page « DualSense » de sunshine-ds) : état en direct de chaque manette
  USB/IP (emplacement vhci, carte son, flux haptique/haut-parleur actif,
  débit, derniers retours), pour voir d'un coup d'œil si tout passe.
  Nommer l'emplacement « Emplacement USB (vhci) » et non « port » (pris pour
  un port réseau).
- [ ] Haut-parleur de la DualSense dans Longshot : non géré sous Linux
  (`hos_sdl_pad_audio_endpoint` renvoie -1), ticket envoyé avec correctif.
- [ ] Micro de la DualSense en jeu (idée du 02/12, plus tard) : aujourd'hui le
  micro de Moonshine ne vient que du flux navigateur (`session/browser.rs`) ; le
  protocole Moonlight n'a pas de canal pour le micro. Piste :
  - moonshine-ds : une source Pulse par manette, imitée de la carte USB
    (`alsa_input.usb-Sony_…DualSense…`, comme la sortie déjà imitée dans
    `pulse_server`), mise en source par défaut tant que la manette est là ;
    paquets Opus reçus du client sur le canal ENet 8 (nouveau type, p. ex.
    `0x5603`, décodage repris de `audio/microphone.rs`) ; signal « une appli
    enregistre » renvoyé au client ;
  - moonlight-qt : capter l'entrée audio USB du DS5Dongle, encoder en Opus,
    envoyer, annoncer un `featureFlag` ;
  - d'abord vérifier que le dongle expose bien une entrée (`arecord -l` sur le
    client). Limite : les jeux qui cherchent le micro rattaché à la manette
    (et non le micro par défaut) ne le trouveront pas, comme pour le
    haut-parleur de Longshot.
- [ ] Mineur : l'avertissement « Sleep inhibit » (`ServiceUnknown` sur
  `org.freedesktop.login1`, avec le conseil « groupe moonshine ») revient à
  chaque démarrage. `check_inhibit` (`src/healthcheck.rs`) interroge logind
  sans regarder `inhibit_sleep = false`. Or il n'y a pas de logind dans
  l'image SteamBox, exprès. Sans effet sur le streaming. Correctif : ne lancer
  ce contrôle que si `inhibit_sleep` vaut `true`, à mettre dans la prochaine
  release.
- [ ] Validation en jeu : F1 25, God of War, RIDE 6, un jeu Steam Input, HDR,
  latence (`ds5-usbip/tests/latency/measure.py`), petits bips en jeu comparés à
  sunshine-ds.
- [ ] Client moonlight-qt ds5.7 (maintien du flux du dongle) : vaut aussi pour
  sunshine-ds, à vérifier en jeu sous SteamBox actuel.

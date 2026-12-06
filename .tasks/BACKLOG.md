# Backlog

## TASK-006: Monitoring de la DualSense dans le panneau web
**Priority:** P2 | **Tags:** dualsense, web
**Updated:** 2026-12-06 04:45

Idée du 05/12, reprise de la page « DualSense » de sunshine-ds : état en direct de chaque manette USB/IP (emplacement vhci, carte son, flux haptique/haut-parleur actif, débit, derniers retours), pour voir d'un coup d'œil si tout passe.

Nommer l'emplacement « Emplacement USB (vhci) » et non « port » (pris pour un port réseau).

---
## TASK-005: Haut-parleur de la DualSense dans Longshot
**Priority:** P3 | **Tags:** dualsense, audio, amont
**Updated:** 2026-12-06 04:45

Non géré sous Linux (`hos_sdl_pad_audio_endpoint` renvoie -1), ticket envoyé avec correctif. En attente de l'amont.

---
## TASK-004: Micro de la DualSense en jeu
**Priority:** P4 | **Tags:** dualsense, audio
**Updated:** 2026-12-06 04:45

Idée du 02/12, pour plus tard. Aujourd'hui le micro de Moonshine ne vient que du flux navigateur (`session/browser.rs`) ; le protocole Moonlight n'a pas de canal pour le micro.

**Piste :**
- moonshine-ds : une source Pulse par manette, imitée de la carte USB (`alsa_input.usb-Sony_…DualSense…`, comme la sortie déjà imitée dans `pulse_server`), mise en source par défaut tant que la manette est là ; paquets Opus reçus du client sur le canal ENet 8 (nouveau type, p. ex. `0x5603`, décodage repris de `audio/microphone.rs`) ; signal « une appli enregistre » renvoyé au client ;
- moonlight-qt : capter l'entrée audio USB du DS5Dongle, encoder en Opus, envoyer, annoncer un `featureFlag` ;
- d'abord vérifier que le dongle expose bien une entrée (`arecord -l` sur le client).

**Limite :** les jeux qui cherchent le micro rattaché à la manette (et non le micro par défaut) ne le trouveront pas, comme pour le haut-parleur de Longshot.

---
## TASK-003: Avertissement « Sleep inhibit » à chaque démarrage
**Priority:** P4 | **Tags:** bug
**Updated:** 2026-12-06 04:45

Mineur. L'avertissement « Sleep inhibit » (`ServiceUnknown` sur `org.freedesktop.login1`, avec le conseil « groupe moonshine ») revient à chaque démarrage. `check_inhibit` (`src/healthcheck.rs`) interroge logind sans regarder `inhibit_sleep = false`. Or il n'y a pas de logind dans l'image SteamBox, exprès. Sans effet sur le streaming.

**Correctif :** ne lancer ce contrôle que si `inhibit_sleep` vaut `true`, à mettre dans la prochaine release.

---
## TASK-002: Validation en jeu
**Priority:** P2 | **Tags:** validation
**Updated:** 2026-12-06 04:45

F1 25, God of War, RIDE 6, un jeu Steam Input, HDR, latence (`ds5-usbip/tests/latency/measure.py`), petits bips en jeu comparés à sunshine-ds.

---
## TASK-001: Client moonlight-qt ds5.7 à vérifier en jeu
**Priority:** P2 | **Tags:** validation, dualsense
**Updated:** 2026-12-06 04:45

Maintien du flux du dongle : vaut aussi pour sunshine-ds, à vérifier en jeu sous SteamBox actuel.

---
